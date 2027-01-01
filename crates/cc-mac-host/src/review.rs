//! The column of checks and references and the citation box at the words: what they are told, and what their buttons do.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};

use cc_core::mlr::citations::{claims_table, find_marks, format_reference, page_words, renumber, shown, Anchor, Reference, Style};
use cc_core::mlr::lint::{check_slide, Change, Finding, Severity};
use cc_office_com::{HostError, RectPt};
use serde::{Deserialize, Serialize};

use crate::com::{ComDispatch, ComVariant};
use crate::deck::TAG_FIELD;
use crate::dialog::{Answer, Dialog};
use crate::elements::{bounds, dispatch};
use crate::export::write_copy;
use crate::host::{MacPowerPointHost, PP_SELECTION_TEXT};
use crate::layout::MSO_GROUP;
use crate::parts::Part;
use crate::references_slide::{Pages, TAG_REFPAGE, TAG_REFSLIDE};
use crate::{hint, note, overlay_bridge, reason, tell, zotero};

/// On the deck: the references and how they are written. On a shape: what it cites. On a source line: the list we wrote.
const TAG_REFS: &str = "CC_REFS";
pub(crate) const TAG_CITE: &str = "CC_CITE";
pub(crate) const TAG_LIST: &str = "CC_REFLIST";
/// What a new source line of ours still says.
pub(crate) const UNFILLED_SOURCE: &str = "Where the numbers come from";
const UNFILLED_NOTE: &str = "What the reader must know";

/// `number` of a reference is what the slides show for it now.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Refs {
    #[serde(default)]
    pub(crate) style: Option<Style>,
    #[serde(default)]
    pub(crate) refs: Vec<Reference>,
}

impl Refs {
    fn style(&self) -> Style {
        self.style.unwrap_or(Style::Ama)
    }
}

/// What a click in the column asks for.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Act {
    Show,
    Check,
    Go { slide_id: u32, shape_id: Option<u32> },
    Fix { key: String, slide_id: Option<u32> },
    Ignore { key: String, slide_id: Option<u32> },
    FixAll { items: Vec<One> },
    Style { style: Style },
    Renumber,
    /// What is typed, and then what the small program wrote about it.
    Search { text: String, said: Option<String> },
    CiteOpen,
    CitePut { refs: Vec<Chip> },
    PutOnSlide,
    ReferenceSlide,
    /// What Zotero answered about the references of the deck.
    Refresh { said: String },
    Unlink,
    ExportTable,
}

#[derive(Debug, PartialEq, Deserialize)]
pub(crate) struct One {
    key: String,
    slide_id: u32,
}

/// One reference in the box, with the page this claim rests on.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Chip {
    id: String,
    #[serde(default)]
    page: String,
}

/// What the box is told about the place it was opened at.
#[derive(Debug, Default, Clone, Serialize)]
struct Boxed {
    at: Option<RectPt>,
    refs: Vec<Chip>,
    note: Option<&'static str>,
}

/// Where the box writes, kept from when it was opened.
#[derive(Debug, Clone)]
struct Spot {
    deck: String,
    slide_id: u32,
    /// The text box that takes a number. Without one the references go into the slide's source line.
    words: Option<Words>,
}

#[derive(Debug, Clone)]
struct Words {
    shape_id: u32,
    /// The text as it was, so that a number never lands in words that were changed since.
    text: String,
    /// Where a new number goes, counting from 1 as PowerPoint does.
    at: u32,
    /// Where the citation of ours at the cursor was written.
    cited: Option<u32>,
    claim: String,
}

#[derive(Debug, Default, Clone, Serialize)]
struct Payload {
    ok: bool,
    slides: usize,
    ignored: usize,
    unread: usize,
    findings: Vec<Row>,
    style: &'static str,
    moved: Option<String>,
    references: Vec<Item>,
    found: Option<Vec<Item>>,
    found_note: Option<String>,
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cite: Option<Boxed>,
    /// Ask once more in a moment: what is said here may be from before an Undo.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    again: bool,
}

#[derive(Debug, Clone, Serialize)]
struct Row {
    key: String,
    severity: &'static str,
    text: String,
    detail: Option<String>,
    action: Option<&'static str>,
    safe: bool,
    slide: Option<usize>,
    slide_id: Option<u32>,
    shape_id: Option<u32>,
    r#box: Option<RectPt>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Item {
    id: String,
    number: Option<u32>,
    short: String,
    text: String,
    slides: Vec<usize>,
}

/// "4.0" as "4", "7.5" as it is.
fn number(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

pub(crate) fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The rule's long sentence as the column says it.
fn short(finding: &Finding) -> String {
    let seen = finding.evidence.as_deref().unwrap_or_default();
    let message = finding.message.as_str();
    let is_superlative = message.starts_with("High-risk");
    let is_unqualified = message.starts_with("Efficacy claim");
    let needs_proof = |place: &str| format!("“{}”{place} needs proof or must go.", capitalized(seen));
    match finding.rule {
        "CONS-FONT-001" => "This font is not in the theme.".into(),
        "CONS-FONT-002" => match finding.change {
            Some(Change::MinSize(min)) => format!("Text is {seen}. The smallest here is {} pt.", number(min)),
            _ => "Text is too small to read.".into(),
        },
        "CONS-COLOR-001" => "This color is not in the theme.".into(),
        "CONS-ALIGN-001" => {
            let gap = message.split("have a ").nth(1).and_then(|rest| rest.split(" pt").next()).and_then(|gap| gap.parse().ok());
            gap.map_or_else(|| "Two boxes miss each other.".into(), |gap| format!("Two boxes miss each other by {} pt.", number(gap)))
        }
        "CONS-DEC-001" => {
            let column = message.split(" column ").nth(1).and_then(|rest| rest.split(' ').next()).unwrap_or_default();
            let kinds: Vec<&str> = message.split(['(', ')']).rev().nth(1).unwrap_or_default().trim_end_matches(" decimals").split(" vs ").collect();
            let list = match kinds.split_last() {
                Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
                _ => "different numbers of".into(),
            };
            format!("Column {column} mixes {list} decimals.")
        }
        "CONS-DASH-001" => format!("“{seen}” has a hyphen. Use a dash."),
        "CONS-TITLE-001" => "This slide has no title.".into(),
        "CONS-FOOTER-001" => "No source line on this slide.".into(),
        "CONS-STICKY-001" if finding.change.is_some() => "A draft note is still on the slide.".into(),
        "CONS-STICKY-001" => "A draft mark is still in a text.".into(),
        "CONS-UNIT-001" => "Units are written in more than one way.".into(),
        "MLR-SUP-001" => needs_proof(""),
        "MLR-NOTES-001" if is_superlative => needs_proof(" in the notes"),
        "MLR-CHART-001" if is_superlative => needs_proof(" in the chart"),
        "MLR-QUAL-001" | "MLR-NOTES-001" | "MLR-CHART-001" if is_unqualified => "A result without patient group or n=.".into(),
        "MLR-NOTES-001" => "The notes have a claim without a citation.".into(),
        "MLR-CHART-001" => "The chart writes units in more than one way.".into(),
        "MLR-PVAL-001" if message.starts_with("Inconsistent") => "p-values are written in more than one way.".into(),
        "MLR-PVAL-001" => match &finding.change {
            Some(Change::Words { now, .. }) => format!("“{seen}” cannot be. Write {now}."),
            _ => format!("“{seen}” cannot be. A p-value is between 0 and 1."),
        },
        "MLR-REF-001" => "A reference in the list is never cited.".into(),
        "MLR-REF-002" => "A citation points to no reference.".into(),
        "MLR-META-001" if message.contains("expired") => "The job code has expired.".into(),
        "MLR-META-001" => "The job code runs out soon.".into(),
        "MLR-ISI-001" => "No safety information on this slide.".into(),
        _ => message.into(),
    }
}

/// All that the rule says. The one about colors names the theme as the code calls it.
fn long(finding: Finding) -> String {
    match (finding.rule, finding.evidence) {
        ("CONS-COLOR-001", Some(color)) => {
            let what = if finding.message.contains(" text color ") { "text" } else { "fill" };
            format!("The {what} color {color} is not one of the theme’s colors.")
        }
        ("MLR-REF-002", _) => "The reference of this citation is not in this presentation. Cite it here again, or take the number out.".into(),
        _ => finding.message,
    }
}

/// The id of the reference that a finding calls unused.
fn unused(finding: &Finding) -> Option<&str> {
    finding.message.split('"').nth(1).filter(|_| finding.rule == "MLR-REF-001")
}

/// The word on a finding's button, and whether Fix All may press it: what only changes, never adds or takes away.
fn button(finding: &Finding) -> Option<(&'static str, bool)> {
    if finding.rule == "MLR-REF-001" {
        return Some(("Remove", false));
    }
    Some(match finding.change.as_ref()? {
        Change::Edge { .. } => ("Align", true),
        Change::SourceLine => ("Add Line", false),
        Change::Remove => ("Remove", false),
        _ => ("Fix", true),
    })
}

/// One line for each thing to put right: a rule that sees the same thing twice on a slide says it once.
fn rows(found: Vec<(Option<u32>, Finding)>, refs: &Refs) -> Vec<Row> {
    let mut seen = HashSet::new();
    let new = found.into_iter().filter(|(slide_id, finding)| seen.insert((*slide_id, finding.key())));
    new.map(|(slide_id, finding)| {
        let (action, safe) = button(&finding).map_or((None, false), |(word, safe)| (Some(word), safe));
        // Named, so that several of them can be told apart.
        let named = unused(&finding).and_then(|id| refs.refs.iter().find(|reference| reference.id == id));
        Row {
            key: finding.key(),
            severity: match finding.severity {
                Severity::Error => "must",
                Severity::Warning => "check",
                Severity::Info => "tidy",
            },
            text: named.map_or_else(|| short(&finding), |reference| format!("“{}” is in the list but never cited.", short_name(reference))),
            action,
            safe,
            slide: finding.slide.map(|i| i as usize + 1),
            slide_id,
            shape_id: finding.shape_id,
            r#box: None,
            detail: Some(named.map(|reference| format!("No slide cites this reference: {}", written(reference, refs.style()))).unwrap_or_else(|| long(finding))),
        }
    })
    .collect()
}

/// The references in the order of the numbers the slides show, and what to say when that order is wrong.
fn listed(refs: &Refs, anchors: &[Anchor]) -> (Vec<Item>, Option<String>) {
    let in_order = renumber(&refs.refs, anchors, refs.style()).number_of;
    let mut items: Vec<Item> = refs
        .refs
        .iter()
        .map(|reference| {
            let cites = |anchor: &&Anchor| anchor.ref_ids.contains(&reference.id);
            let mut slides: Vec<usize> = anchors.iter().filter(cites).map(|anchor| anchor.slide_index as usize + 1).collect();
            slides.sort_unstable();
            slides.dedup();
            let text = written(reference, refs.style());
            Item { id: reference.id.clone(), number: reference.number.filter(|_| !slides.is_empty()), short: short_name(reference), text, slides }
        })
        .collect();
    items.sort_by_key(|item| item.number.unwrap_or(u32::MAX));
    let wrong = items.iter().filter(|item| !item.slides.is_empty() && item.number != in_order.get(&item.id).copied()).count();
    let moved = match wrong {
        0 => None,
        1 => Some("1 number is out of order.".into()),
        n => Some(format!("{n} numbers are out of order.")),
    };
    (items, moved)
}

/// The entry as the column and the slide show it, without its number.
fn written(reference: &Reference, style: Style) -> String {
    let entry = format_reference(reference, 0, style);
    entry.strip_prefix("0. ").map_or_else(|| entry.clone(), str::to_string)
}

/// "Doe 2026", as a chip in the box names a reference.
fn short_name(reference: &Reference) -> String {
    let first = reference.authors.split([',', ';']).next().unwrap_or_default();
    let mut words: Vec<&str> = first.split_whitespace().collect();
    // The initials behind the family name.
    if words.len() > 1 && words.last().is_some_and(|word| word.chars().all(char::is_uppercase)) {
        words.pop();
    }
    let name = if words.is_empty() { reference.title.chars().take(24).collect() } else { words.join(" ") };
    match reference.year {
        0 => name,
        year => format!("{name} {year}"),
    }
}

/// What Zotero has for the words that the deck has not already, or why there is nothing. `said` is nothing while the
/// small program is still asking.
fn look(words: &str, said: Option<&str>, have: &[Item], style: Style) -> (Option<Vec<Item>>, Option<String>) {
    if words.trim().is_empty() {
        return (None, None);
    }
    let Some(said) = said else { return (None, Some("Searching…".into())) };
    match zotero::said(said) {
        Ok(found) => {
            let new = found.iter().filter(|reference| have.iter().all(|item| item.id != reference.id));
            let new: Vec<Item> = new.map(|r| Item { id: r.id.clone(), number: None, short: short_name(r), text: written(r, style), slides: Vec::new() }).collect();
            let nothing = if found.is_empty() { "Nothing in Zotero for this." } else { "Nothing more in Zotero for this." };
            // What an earlier search found may be picked already.
            FOUND.with_borrow_mut(|all| {
                all.retain(|old| found.iter().all(|new| new.id != old.id));
                all.extend(found);
            });
            let note = new.is_empty().then(|| nothing.into());
            (Some(new), note)
        }
        Err(why) => (Some(Vec::new()), Some(why)),
    }
}

/// The lines of a reference list for one slide.
fn lines(items: &[Item], anchors: &[Anchor], slide: usize) -> String {
    // A source line has no raised number to carry a page, so its entry does.
    let page = |id: &str| {
        let of_the_slide = anchors.iter().filter(|anchor| anchor.shape_id == 0 && anchor.slide_index as usize + 1 == slide);
        of_the_slide.filter_map(|anchor| anchor.pages.get(id)).map(|page| format!(" ({})", page_words(page))).next().unwrap_or_default()
    };
    let here = items.iter().filter(|item| item.slides.contains(&slide));
    here.filter_map(|item| Some(format!("{}. {}{}", item.number?, item.text, page(&item.id)))).collect::<Vec<_>>().join("\r")
}

/// Every cited reference, as the References slide lists them.
fn all_lines(items: &[Item]) -> Vec<String> {
    items.iter().filter_map(|item| Some(format!("{}. {}", item.number?, item.text))).collect()
}

/// `old` places at `at` became `new` places: the citations behind them moved along.
fn shift(anchors: &mut [Anchor], at: u32, old: u32, new: u32) {
    for start in anchors.iter_mut().filter_map(|anchor| anchor.char_start.as_mut()).filter(|start| **start >= at) {
        *start = (*start + new).saturating_sub(old);
    }
}

/// The place behind the marked words, before the space or line end that a selection takes along.
fn behind(text: &str, start: u32, length: u32) -> u32 {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut end = ((start + length).max(1) as usize - 1).min(units.len());
    while length > 0 && end > 0 && matches!(units[end - 1], 0x09..=0x0D | 0x20 | 0xA0) {
        end -= 1;
    }
    end as u32 + 1
}

/// Whether a cursor or selection touches a citation: inside it, or right before or behind it.
fn touches(start: u32, length: u32, at: u32, its_length: u32) -> bool {
    start <= at + its_length && start + length >= at
}

/// The number a new citation of `id` shows. It never changes what other slides show: that is asked first.
fn number_for(refs: &mut Refs, anchors: &[Anchor], id: &str) -> u32 {
    let is_cited = |id: &str| anchors.iter().any(|anchor| anchor.ref_ids.iter().any(|there| there == id));
    let next = refs.refs.iter().filter(|r| is_cited(&r.id)).filter_map(|r| r.number).max().unwrap_or(0) + 1;
    let Some(reference) = refs.refs.iter_mut().find(|r| r.id == id) else { return next };
    let number = reference.number.filter(|_| is_cited(id)).unwrap_or(next);
    reference.number = Some(number);
    number
}

fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// Where a citation of ours stands, and how long it is. None when that is not certain: nothing may be written there.
fn place(anchor: &Anchor) -> Option<(u32, u32)> {
    anchor.char_start.zip(anchor.char_length)
}

/// Whether a slide cites a reference that is not in this deck, as one from another deck does. The list on it stays then:
/// ours would leave that one out.
fn has_unknown(refs: &Refs, anchors: &[Anchor], slide_index: u32) -> bool {
    let mut cited = anchors.iter().filter(|anchor| anchor.slide_index == slide_index).flat_map(|anchor| &anchor.ref_ids);
    cited.any(|id| refs.refs.iter().all(|reference| reference.id != *id))
}

/// Not on a slide with one that our list would leave out.
fn may_list(refs: &Refs, anchors: &[Anchor], slide_index: u32) -> Result<(), HostError> {
    if has_unknown(refs, anchors, slide_index) {
        return Err(hint("This slide cites a reference that is not in this presentation. Cite that one here again first."));
    }
    Ok(())
}

/// Where our list is in a source line. "1. Doe" is not in "11. Doe".
fn list_at(text: &str, list: &str) -> Option<usize> {
    text.match_indices(list).map(|(at, _)| at).find(|at| !text[..*at].ends_with(|c: char| c.is_ascii_digit()))
}

/// Whether a line still says `sample`, behind nothing or a word such as "Source:".
fn is_sample(line: &str, sample: &str) -> bool {
    line.trim().strip_suffix(sample).is_some_and(|label| label.trim_end().trim_end_matches(':').chars().all(char::is_alphabetic))
}

/// What to write into a source line so that it has the list `new`: the place, how much goes there, and the words. It is
/// written over the list that is there or over the sample text, else after everything (then nothing goes). An empty one
/// takes ours out.
fn list_edit(text: &str, old: Option<&str>, new: &str) -> (u32, u32, String) {
    let edit = |from: usize, to: usize, words: &str| (units(&text[..from]) + 1, units(&text[from..to]), words.to_string());
    if let Some((at, old)) = old.and_then(|old| Some((list_at(text, old)?, old))) {
        let end = at + old.len();
        let [starts, ends] = [at == 0 || text[..at].ends_with('\r'), end == text.len() || text[end..].starts_with('\r')];
        // Its line goes with it, unless something else was typed there.
        return match new.is_empty() && starts && ends {
            true if at > 0 => edit(at - 1, end, ""),
            true if end < text.len() => edit(at, end + 1, ""),
            _ => edit(at, end, new),
        };
    }
    if text.trim().is_empty() {
        return edit(0, text.len(), new);
    }
    let (mut at, mut note) = (0, None);
    for line in text.split('\r') {
        if is_sample(line, UNFILLED_SOURCE) {
            return edit(note.unwrap_or(at), at + line.len(), new);
        }
        note = is_sample(line, UNFILLED_NOTE).then_some(at);
        at += line.len() + 1;
    }
    let line_end = if text.ends_with('\r') { "" } else { "\r" };
    edit(text.len(), text.len(), &format!("{line_end}{new}"))
}

/// A list that this version cannot read would be lost with the next thing that is written.
fn unreadable<E>(_: E) -> HostError {
    HostError::Unsupported("The citations of this presentation cannot be read. They may come from a newer version of ConsultingCraft. Update ConsultingCraft to change them.".into())
}

fn to_json<T: Serialize>(value: &T) -> Result<String, HostError> {
    serde_json::to_string(value).map_err(|err| HostError::Internal(err.to_string()))
}

thread_local! {
    /// What the column was told last. A click that only shows something is answered with it, without reading the deck.
    static LAST: Cell<Option<Payload>> = const { Cell::new(None) };
    /// Where the box was opened, and what it was told then.
    static BOX: RefCell<Option<(Spot, Payload)>> = const { RefCell::new(None) };
    /// What Zotero found since the box was opened, for those that get cited.
    static FOUND: RefCell<Vec<Reference>> = const { RefCell::new(Vec::new()) };
    /// A step was taken back since the column last asked.
    static UNDONE: Cell<bool> = const { Cell::new(false) };
    /// The file the column shows.
    static DECK: RefCell<String> = const { RefCell::new(String::new()) };
}

/// After an answer to a dialog or an Undo the deck may be another one than the column was told about.
pub(crate) fn forget(is_undo: bool) {
    LAST.set(None);
    crate::deck_checks::clear_slide_cache();
    // PowerPoint does its Undo after this call is over, so what is read now is still the deck from before it.
    if is_undo {
        UNDONE.set(true);
    }
}

impl MacPowerPointHost {
    /// Does what a click in the column asks for, and says how the deck stands after it.
    pub(crate) fn review(&self, json: &str) -> String {
        let act = serde_json::from_str::<Act>(json).map_err(|err| HostError::Internal(err.to_string()));
        if let Ok(act @ (Act::CiteOpen | Act::CitePut { .. } | Act::Search { .. })) = act {
            return self.tell_the_box(act);
        }
        let done = act.and_then(|act| {
            let is_look = matches!(act, Act::Check | Act::Show);
            // Ids of slides and shapes are the same in many files, so a click must not land in another one.
            let is_other = !is_look && DECK.with_borrow(|deck| *deck != self.deck_path().unwrap_or_default());
            if is_other || matches!(act, Act::Check) {
                crate::deck_checks::clear_slide_cache();
            }
            if is_other || !matches!(act, Act::Show | Act::Go { .. }) {
                LAST.set(None);
            }
            if is_other {
                return Err(hint("Another presentation is in front now. Its findings are listed here."));
            }
            self.act(act)
        });
        if let Err(err) = done {
            tell("review", &err);
        }
        let unread = |err: HostError| Payload { style: "AMA", error: Some(reason(&err)), ..Default::default() };
        let mut payload = LAST.take().unwrap_or_else(|| self.read_review().unwrap_or_else(unread));
        payload.again = UNDONE.take();
        let json = to_json(&payload).unwrap_or_default();
        LAST.set(Some(payload));
        json
    }

    /// The box is told only what it needs: a check of the whole deck takes much longer.
    fn tell_the_box(&self, act: Act) -> String {
        let cached = || BOX.with_borrow(|open| open.as_ref().map(|(_, payload)| payload.clone()));
        let blank = || Payload { ok: true, style: "AMA", ..Default::default() };
        let said = match act {
            Act::CiteOpen => self.open_box(),
            Act::CitePut { refs } => {
                LAST.set(None);
                crate::deck_checks::clear_slide_cache();
                self.put(&refs).map(|()| blank())
            }
            Act::Search { text, said } => {
                let mut payload = cached().unwrap_or_else(blank);
                let style = if payload.style == "Vancouver" { Style::Vancouver } else { Style::Ama };
                (payload.found, payload.found_note) = look(&text, said.as_deref(), &payload.references, style);
                Ok(payload)
            }
            _ => Ok(blank()),
        };
        let payload = said.unwrap_or_else(|err| {
            tell("review", &err);
            Payload { ok: false, error: Some(reason(&err)), ..cached().unwrap_or_else(blank) }
        });
        to_json(&payload).unwrap_or_default()
    }

    fn open_box(&self) -> Result<Payload, HostError> {
        BOX.set(None);
        FOUND.take();
        let (spot, boxed) = self.cite_spot()?;
        let (refs, anchors) = self.references()?;
        let style = if refs.style() == Style::Ama { "AMA" } else { "Vancouver" };
        let payload = Payload { ok: true, style, references: listed(&refs, &anchors).0, cite: Some(boxed), ..Default::default() };
        BOX.set(Some((spot, payload.clone())));
        Ok(payload)
    }

    /// Where the box was opened, while its file is the one in front.
    fn spot(&self) -> Result<Spot, HostError> {
        let spot = BOX.with_borrow(|open| open.as_ref().map(|(spot, _)| spot.clone()));
        let spot = spot.ok_or_else(|| hint("Open the citation box again."))?;
        if spot.deck != self.deck_path().unwrap_or_default() {
            return Err(hint("Another presentation is in front now. Open the citation box again."));
        }
        Ok(spot)
    }

    fn act(&self, act: Act) -> Result<(), HostError> {
        match act {
            // The box's own are answered before this.
            Act::Show | Act::Check | Act::Search { .. } | Act::CiteOpen | Act::CitePut { .. } => Ok(()),
            Act::Go { slide_id, shape_id } => self.show_on_slide(slide_id, shape_id),
            Act::Fix { key, slide_id: Some(id) } => self.fix_finding(id, &key),
            Act::Fix { key, slide_id: None } => self.remove_uncited(&key),
            Act::Ignore { key, slide_id } => self.ignore_finding(slide_id, &key),
            Act::FixAll { items } => self.fix_all(&items),
            Act::Style { style } => {
                crate::deck_checks::clear_slide_cache();
                self.set_reference_style(style)
            }
            Act::Renumber => {
                crate::deck_checks::clear_slide_cache();
                self.put_numbers_in_order()
            }
            Act::PutOnSlide => {
                crate::deck_checks::clear_slide_cache();
                self.put_references_on_slide()
            }
            Act::ReferenceSlide => {
                crate::deck_checks::clear_slide_cache();
                self.make_reference_slide()
            }
            Act::Refresh { said } => {
                crate::deck_checks::clear_slide_cache();
                self.refresh(&said)
            }
            Act::Unlink => {
                crate::deck_checks::clear_slide_cache();
                self.unlink()
            }
            Act::ExportTable => self.ask_where_to_export(),
        }
    }

    fn read_review(&self) -> Result<Payload, HostError> {
        DECK.set(self.deck_path().unwrap_or_default());
        let checked = self.check_the_deck()?;
        let mut findings = rows(checked.found, &checked.refs);
        let slides: BTreeMap<u32, ComDispatch> = self.slides()?.into_iter().collect();
        for row in &mut findings {
            let shape = row.slide_id.zip(row.shape_id).and_then(|(slide, shape)| self.shape_on(slides.get(&slide)?, shape).ok());
            row.r#box = shape.and_then(|shape| bounds(&shape).ok());
        }
        let (references, moved) = listed(&checked.refs, &checked.anchors);
        Ok(Payload {
            ok: true,
            slides: checked.slides,
            ignored: checked.ignored,
            unread: checked.unread,
            findings,
            style: if checked.refs.style() == Style::Ama { "AMA" } else { "Vancouver" },
            moved,
            references,
            ..Default::default()
        })
    }

    /// The shapes of a slide, and in place of a group those in it: a cited box can be grouped later.
    fn single_shapes(&self, slide: &ComDispatch) -> Result<Vec<ComDispatch>, HostError> {
        let mut all = Vec::new();
        for shape in self.items(&slide.get_dispatch("Shapes")?)? {
            if shape.get_i32("Type") == Ok(MSO_GROUP) {
                all.extend(self.leaves(&shape)?);
            } else {
                all.push(shape);
            }
        }
        Ok(all)
    }

    /// A shape by its id, also in a group.
    fn shape_on(&self, slide: &ComDispatch, id: u32) -> Result<ComDispatch, HostError> {
        self.find_shape_by_id(slide, id).or_else(|err| {
            self.single_shapes(slide)?.into_iter().find(|shape| shape.get_u32("Id") == Ok(id)).ok_or(err)
        })
    }

    fn show_on_slide(&self, slide_id: u32, shape_id: Option<u32>) -> Result<(), HostError> {
        self.go_to_slide(slide_id)?;
        let Some(id) = shape_id else { return Ok(()) };
        self.show_slide_pane()?;
        self.shape_on(&self.find_slide_by_id(slide_id)?, id)?.call_method("Select", &[]).map(drop)
    }

    fn ask_dialog(&self, dialog: Dialog) -> Result<(), HostError> {
        self.no_more_pictures();
        self.asked.borrow_mut().deck = self.deck_path().unwrap_or_default();
        overlay_bridge::show_dialog(&dialog);
        Ok(())
    }

    pub(crate) fn fix_all(&self, items: &[One]) -> Result<(), HostError> {
        let mut by_slide: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
        for item in items {
            by_slide.entry(item.slide_id).or_default().push(&item.key);
        }
        let settings = self.check_settings()?;
        let done = self.with_undo_transaction("ConsultingCraft Element", || {
            let mut fixed = 0;
            for (slide_id, keys) in by_slide {
                let Ok(slide) = self.find_slide_by_id(slide_id) else { continue };
                let Ok(raw_index) = slide.get_i32("SlideIndex") else { continue };
                let index = raw_index.max(1) as u32 - 1;
                let Ok(read) = self.slide_for_check(&slide) else { continue };
                let now = check_slide(&settings, &read, index);
                for key in keys {
                    if self.fix_one_in(&slide, slide_id, &now, key).is_ok() {
                        fixed += 1;
                    }
                }
            }
            fixed
        });
        if done == 0 {
            return Err(hint("This has changed since the check. Check again."));
        }
        let of = if done < items.len() { format!(" of {}", items.len()) } else { String::new() };
        self.offer_undo(&format!("Fixed {done}{of}."));
        Ok(())
    }

    fn remove_uncited(&self, key: &str) -> Result<(), HostError> {
        let checked = self.check_the_deck()?;
        let mut of_the_deck = checked.found.iter().filter(|(slide, _)| slide.is_none());
        let id = of_the_deck.find(|(_, finding)| finding.key() == key).and_then(|(_, finding)| unused(finding));
        let Some(id) = id else { return Err(hint("This has changed since the check. Check again.")) };
        let mut refs = checked.refs.clone();
        refs.refs.retain(|reference| reference.id != id);
        self.edit_step(|| self.write_refs(&refs))?;
        self.offer_undo("Removed.");
        Ok(())
    }

    /// The references of the deck, and what on which slide cites them. A marker that was deleted no longer counts.
    pub(crate) fn references(&self) -> Result<(Refs, Vec<Anchor>), HostError> {
        let json = self.tag_on(&self.active_presentation()?, TAG_REFS);
        let refs: Refs = json.map_or_else(|| Ok(Refs::default()), |json| serde_json::from_str(&json)).map_err(unreadable)?;
        let mut anchors = Vec::new();
        // Without a reference nothing can cite one, and reading every shape takes time.
        if !refs.refs.is_empty() {
            for (index, (_, slide)) in self.slides()?.iter().enumerate() {
                for shape in self.single_shapes(slide)? {
                    anchors.extend(self.cited_by(&shape, index as u32)?);
                }
                anchors.extend(self.slide_cites(slide, index as u32)?);
            }
        }
        Ok((refs, anchors))
    }

    fn cites_on(&self, owner: &ComDispatch) -> Result<Vec<Anchor>, HostError> {
        self.tag_on(owner, TAG_CITE).map_or_else(|| Ok(Vec::new()), |json| serde_json::from_str(&json)).map_err(unreadable)
    }

    /// What a text cites, in order, each with where its number stands now.
    fn cited_by(&self, shape: &ComDispatch, slide_index: u32) -> Result<Vec<Anchor>, HostError> {
        let list = self.cites_on(shape)?;
        if list.is_empty() {
            return Ok(list);
        }
        let range = text_range(shape)?;
        let shape_id = shape.get_i32("Id")?.max(0) as u32;
        let shape_name = shape.get_string("Name").unwrap_or_default();
        let there = find_marks(&range.get_string("Text")?, &self.raised(&range)?, list);
        Ok(there.into_iter().map(|anchor| Anchor { slide_index, shape_id, shape_name: shape_name.clone(), ..anchor }).collect())
    }

    /// The raised pieces of a text, each with its place.
    fn raised(&self, range: &ComDispatch) -> Result<Vec<(u32, String)>, HostError> {
        let mut pieces: Vec<(u32, String)> = Vec::new();
        for run in self.runs(range)? {
            if run.get_dispatch("Font")?.get_i32("Superscript")? == 0 {
                continue;
            }
            let (at, text) = (run.get_i32("Start")?.max(1) as u32, run.get_string("Text")?);
            // Two runs can differ in something else, such as their color.
            match pieces.last_mut().filter(|(start, piece)| *start + units(piece) == at) {
                Some((_, piece)) => piece.push_str(&text),
                None => pieces.push((at, text)),
            }
        }
        Ok(pieces)
    }

    fn write_refs(&self, refs: &Refs) -> Result<(), HostError> {
        self.set_tag(&self.active_presentation()?, TAG_REFS, &to_json(refs)?)
    }

    fn characters(&self, range: &ComDispatch, at: u32, length: u32) -> Result<ComDispatch, HostError> {
        let args = [at, length].map(|v| ComVariant::from_i32(v as i32, self.app.ops()));
        dispatch(range.call_get_with_args("Characters", &args)?, "Characters")
    }

    fn raise(&self, range: &ComDispatch, on: bool) -> Result<(), HostError> {
        range.get_dispatch("Font")?.put_prop("Superscript", ComVariant::from_i32(-i32::from(on), self.app.ops()))
    }

    /// What a table, a picture or a drawing cites is kept on its slide: it takes no number.
    fn slide_cites(&self, slide: &ComDispatch, slide_index: u32) -> Result<Vec<Anchor>, HostError> {
        let list = self.cites_on(slide)?.into_iter();
        Ok(list.map(|anchor| Anchor { slide_index, shape_id: 0, shape_name: "Source line".into(), ..anchor }).collect())
    }

    fn write_cites(&self, owner: &ComDispatch, cites: &[Anchor]) -> Result<(), HostError> {
        if cites.is_empty() {
            return self.delete_tag(owner, TAG_CITE);
        }
        self.set_tag(owner, TAG_CITE, &to_json(&cites)?)
    }

    /// What the cursor is at, and what is cited there already.
    fn cite_spot(&self) -> Result<(Spot, Boxed), HostError> {
        let pick = || hint("Select the words or the box to cite, then add the citation.");
        if self.is_in_notes() {
            return Err(pick());
        }
        let selection = self.active_window()?.get_dispatch("Selection")?;
        let first = [ComVariant::from_i32(1, self.app.ops())];
        let shape = selection
            .get_dispatch("ShapeRange")
            .and_then(|range| dispatch(range.call_get_with_args("Item", &first)?, "ShapeRange.Item"))
            .map_err(|_| pick())?;
        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID")?;
        let slide_index = slide.get_i32("SlideIndex")?.max(1) as u32 - 1;
        let shape_id = shape.get_i32("Id")?.max(0) as u32;
        let deck = self.deck_path().unwrap_or_default();
        let bounds = |of: &ComDispatch, names: [&str; 4]| {
            let at = |name| of.get_f64(name).ok();
            Some(RectPt { left: at(names[0])?, top: at(names[1])?, width: at(names[2])?, height: at(names[3])? })
        };
        let chips = |anchor: Option<&Anchor>| {
            let page = |anchor: &Anchor, id: &String| anchor.pages.get(id).cloned().unwrap_or_default();
            anchor.map_or_else(Vec::new, |anchor| anchor.ref_ids.iter().map(|id| Chip { id: id.clone(), page: page(anchor, id) }).collect())
        };
        // lean: tables, groups and drawn pieces keep their text in parts that a number would be lost in when they are
        // built again. Give them numbers of their own once the source line is not enough.
        let takes_words = !shape.get_i32("HasTextFrame").is_ok_and(|v| v == 0)
            // The words of a text field are the name of a section across the deck, or are written anew.
            && !["CC_ELEMENT_ID", "CC_FIGURE", "CC_INDICATOR", TAG_FIELD].iter().any(|tag| self.tag_on(&shape, tag).is_some())
            && self.find_shape_by_id(&slide, shape_id).is_ok();
        if !takes_words {
            let cites = self.slide_cites(&slide, slide_index)?;
            let boxed = Boxed {
                at: bounds(&shape, ["Left", "Top", "Width", "Height"]),
                refs: chips(cites.first()),
                note: Some("Goes into the slide’s source line."),
            };
            return Ok((Spot { deck, slide_id, words: None }, boxed));
        }
        let range = text_range(&shape)?;
        let text = range.get_string("Text")?;
        // A box that is selected as a whole is cited at its end.
        let typing = selection.get_i32("Type").is_ok_and(|v| v == PP_SELECTION_TEXT);
        let (marked, start, length) = if typing {
            let marked = selection.get_dispatch("TextRange")?;
            let (start, length) = (marked.get_i32("Start")?.max(1) as u32, marked.get_i32("Length")?.max(0) as u32);
            (marked, start, length)
        } else {
            (range.clone(), units(&text) + 1, 0)
        };
        let here = self.cited_by(&shape, slide_index)?;
        let found = here.iter().find(|anchor| place(anchor).is_some_and(|(at, its_length)| touches(start, length, at, its_length)));
        let claim = match found {
            _ if typing => marked.get_string("Text").unwrap_or_default(),
            // It keeps the words it has.
            Some(_) => String::new(),
            None => text.clone(),
        };
        let words = Words {
            shape_id,
            at: behind(&text, start, length),
            cited: found.and_then(|anchor| anchor.char_start),
            claim: claim.chars().take(120).collect(),
            text,
        };
        let boxed = Boxed { at: bounds(&marked, ["BoundLeft", "BoundTop", "BoundWidth", "BoundHeight"]), refs: chips(found), note: None };
        Ok((Spot { deck, slide_id, words: Some(words) }, boxed))
    }

    /// Writes what the box holds where it was opened: a new citation, a changed one, or none.
    fn put(&self, chips: &[Chip]) -> Result<(), HostError> {
        let spot = self.spot()?;
        let had_one = spot.words.as_ref().map(|words| words.cited.is_some());
        let slide = self.find_slide_by_id(spot.slide_id)?;
        let slide_index = slide.get_i32("SlideIndex")?.max(1) as u32 - 1;
        if chips.is_empty() && !had_one.map_or_else(|| self.slide_cites(&slide, slide_index).map(|cites| !cites.is_empty()), Ok)? {
            return Ok(());
        }
        let (mut refs, mut cited) = self.references()?;
        let mut ids: Vec<String> = Vec::new();
        let mut parts = Vec::new();
        let mut pages = BTreeMap::new();
        for chip in chips {
            if ids.contains(&chip.id) {
                continue;
            }
            if !refs.refs.iter().any(|reference| reference.id == chip.id) {
                let found = FOUND.with_borrow(|found| found.iter().find(|reference| reference.id == chip.id).cloned());
                let Some(new) = found else { return Err(hint("This reference is not in the list any more.")) };
                refs.refs.push(new);
            }
            parts.push((number_for(&mut refs, &cited, &chip.id), chip.page.as_str()));
            // So that the next new one takes the number after.
            cited.push(Anchor { ref_ids: vec![chip.id.clone()], ..Default::default() });
            ids.push(chip.id.clone());
            if !chip.page.trim().is_empty() {
                pages.insert(chip.id.clone(), chip.page.trim().to_string());
            }
        }
        let new = shown(&parts);
        let anchor = Anchor { slide_index, ref_ids: ids, pages, last_rendered: new.clone(), ..Default::default() };
        let changed = || hint("The words have changed since the box was opened. Open it again.");

        let Some(words) = spot.words else {
            may_list(&refs, &cited, slide_index)?;
            let cites = if chips.is_empty() { Vec::new() } else { vec![anchor] };
            self.with_undo_transaction("ConsultingCraft Element", || {
                if self.current_slide().ok().and_then(|now| now.get_u32("SlideID").ok()) != Some(spot.slide_id) {
                    self.go_to_slide(spot.slide_id)?;
                }
                self.write_cites(&slide, &cites)?;
                self.write_refs(&refs)?;
                let (items, anchors) = (listed(&refs, &self.references()?.1).0, self.slide_cites(&slide, slide_index)?);
                self.write_source_list(&slide, &lines(&items, &anchors, slide_index as usize + 1))?;
                self.follow(&refs, None)
            })?;
            self.offer_undo(if cites.is_empty() { "Citation removed." } else { "Cited." });
            return Ok(());
        };

        let shape = self.find_shape_by_id(&slide, words.shape_id).map_err(|_| changed())?;
        let range = text_range(&shape)?;
        if range.get_string("Text")? != words.text {
            return Err(changed());
        }
        let ops = self.app.ops();
        let mut here = self.cited_by(&shape, slide_index)?;
        let old = words.cited.and_then(|start| here.iter().position(|anchor| place(anchor).is_some_and(|(at, _)| at == start)));
        if old.is_none() && words.cited.is_some() {
            return Err(changed());
        }
        self.with_undo_transaction("ConsultingCraft Element", || {
            let mut claim = words.claim.clone();
            let (at, replaced) = match old.map(|i| here.remove(i)) {
                Some(was) => {
                    let (at, replaced) = place(&was).ok_or_else(changed)?;
                    self.characters(&range, at, replaced)?.put_prop("Text", ComVariant::from_str(&new, ops))?;
                    // With only the cursor at the number no words are marked.
                    if claim.is_empty() {
                        claim = was.claim_text_snippet;
                    }
                    (at, replaced)
                }
                None => {
                    let typed = [ComVariant::from_str(&new, ops)];
                    let typed = if words.at > 1 {
                        self.characters(&range, words.at - 1, 1)?.call_method("InsertAfter", &typed)?
                    } else {
                        range.call_method("InsertBefore", &typed)?
                    };
                    dispatch(typed, "InsertAfter")?;
                    (words.at, 0)
                }
            };
            shift(&mut here, at, replaced, units(&new));
            if !chips.is_empty() {
                self.raise(&self.characters(&text_range(&shape)?, at, units(&new))?, true)?;
                here.push(Anchor {
                    shape_id: words.shape_id,
                    claim_text_snippet: claim,
                    char_start: Some(at),
                    char_length: Some(units(&new)),
                    ..anchor.clone()
                });
            }
            self.write_cites(&shape, &here)?;
            self.write_refs(&refs)?;
            self.follow(&refs, Some(slide_index))
        })?;
        self.offer_undo(if chips.is_empty() { "Citation removed." } else { "Cited." });
        Ok(())
    }

    /// Writes every number on the slides in the order the references first appear. Only on the user's click.
    fn put_numbers_in_order(&self) -> Result<(), HostError> {
        let (mut refs, anchors) = self.references()?;
        let number_of = renumber(&refs.refs, &anchors, refs.style()).number_of;
        // None for one from another deck, whose reference is not here.
        let new_number = |anchor: &Anchor| {
            let page = |id: &String| anchor.pages.get(id).map_or("", String::as_str);
            let parts: Option<Vec<_>> = anchor.ref_ids.iter().map(|id| Some((*number_of.get(id)?, page(id)))).collect();
            parts.map(|parts| shown(&parts))
        };
        let mut left = 0;
        self.with_undo_transaction("ConsultingCraft Element", || {
            for (index, (_, slide)) in self.slides()?.iter().enumerate() {
                if anchors.iter().all(|anchor| anchor.slide_index as usize != index) {
                    continue;
                }
                // A citation in a source line has no number on the slide itself; its list is rewritten below.
                let mut listed = self.slide_cites(slide, index as u32)?;
                for anchor in &mut listed {
                    match new_number(anchor) {
                        Some(new) => anchor.last_rendered = new,
                        None => left += 1,
                    }
                }
                self.write_cites(slide, &listed)?;
                for shape in self.single_shapes(slide)? {
                    let mut here = self.cited_by(&shape, index as u32)?;
                    if here.is_empty() {
                        continue;
                    }
                    let range = text_range(&shape)?;
                    // From the end, so that a longer number does not move those still to come.
                    for i in (0..here.len()).rev() {
                        let new = new_number(&here[i]);
                        if new.as_ref() == Some(&here[i].last_rendered) {
                            continue;
                        }
                        let Some((new, (at, length))) = new.zip(place(&here[i])) else {
                            left += 1;
                            continue;
                        };
                        self.characters(&range, at, length)?.put_prop("Text", ComVariant::from_str(&new, self.app.ops()))?;
                        shift(&mut here, at + 1, length, units(&new));
                        (here[i].char_length, here[i].last_rendered) = (Some(units(&new)), new);
                    }
                    self.write_cites(&shape, &here)?;
                }
            }
            refs.refs.iter_mut().for_each(|reference| reference.number = number_of.get(&reference.id).copied());
            self.write_refs(&refs)?;
            self.follow(&refs, None)
        })?;
        match left {
            0 => self.offer_undo("Numbers are in order."),
            1 => self.offer_undo("Numbers are in order, but 1 could not be changed. Look for it by hand."),
            n => self.offer_undo(&format!("Numbers are in order, but {n} could not be changed. Look for them by hand.")),
        }
        Ok(())
    }

    /// What we wrote elsewhere follows: the lists in source lines and the References slide. A list that somebody typed
    /// over stays as it is. `emptied` is a slide whose list may now have nothing left.
    fn follow(&self, refs: &Refs, emptied: Option<u32>) -> Result<(), HostError> {
        // Then a list that is here came with a slide of another deck.
        if refs.refs.is_empty() {
            return Ok(());
        }
        let anchors = self.references()?.1;
        let (items, _) = listed(refs, &anchors);
        for (index, (_, slide)) in self.slides()?.iter().enumerate() {
            if has_unknown(refs, &anchors, index as u32) {
                continue;
            }
            for (shape, tag) in self.parts_on(slide)? {
                let Some(old) = self.tag_on(&shape, TAG_LIST).filter(|_| tag.part == Part::Source) else { continue };
                let (text, new) = (text_range(&shape)?.get_string("Text")?, lines(&items, &anchors, index + 1));
                if list_at(&text, &old).is_some() && (!new.is_empty() || emptied == Some(index as u32)) {
                    self.write_list(&shape, &new)?;
                }
            }
        }
        self.write_reference_slides(&all_lines(&items), false).map(drop)
    }

    /// Writes the list into the slide's source line, which is made if there is none. `false` when it is there already.
    fn write_source_list(&self, slide: &ComDispatch, list: &str) -> Result<bool, HostError> {
        let source = || Ok::<_, HostError>(self.parts_on(slide)?.into_iter().find(|(_, tag)| tag.part == Part::Source));
        if source()?.is_none() {
            if list.is_empty() {
                return Ok(false);
            }
            self.insert_part(Part::Source)?;
        }
        let Some((shape, _)) = source()? else { return Err(hint("The source line could not be added.")) };
        self.write_list(&shape, list)
    }

    /// Writes only our own lines: all other words keep their look. An empty list takes ours out.
    fn write_list(&self, shape: &ComDispatch, list: &str) -> Result<bool, HostError> {
        let range = text_range(shape)?;
        let (text, old) = (range.get_string("Text")?, self.tag_on(shape, TAG_LIST));
        let there = old.as_deref().filter(|old| list_at(&text, old).is_some());
        if there.unwrap_or_default() == list {
            return Ok(false);
        }
        let (at, length, new) = list_edit(&text, there, list);
        let new = ComVariant::from_str(&new, self.app.ops());
        if length > 0 {
            self.characters(&range, at, length)?.put_prop("Text", new)?;
        } else {
            // Behind a raised number it would be raised too.
            self.raise(&dispatch(range.call_method("InsertAfter", &[new])?, "InsertAfter")?, false)?;
        }
        if list.is_empty() { self.delete_tag(shape, TAG_LIST)? } else { self.set_tag(shape, TAG_LIST, list)? }
        Ok(true)
    }

    fn set_reference_style(&self, style: Style) -> Result<(), HostError> {
        let (mut refs, _) = self.references()?;
        refs.style = Some(style);
        self.edit_step(|| {
            self.write_refs(&refs)?;
            self.follow(&refs, None)
        })?;
        self.offer_undo("Style changed.");
        Ok(())
    }

    /// Puts the references cited on the slide in view into its source line, which is made if there is none.
    fn put_references_on_slide(&self) -> Result<(), HostError> {
        let (refs, anchors) = self.references()?;
        let slide = self.active_slide()?;
        let index = slide.get_i32("SlideIndex")?.max(1) as usize;
        may_list(&refs, &anchors, index as u32 - 1)?;
        let list = lines(&listed(&refs, &anchors).0, &anchors, index);
        if list.is_empty() {
            return Err(hint("Nothing is cited on this slide yet."));
        }
        let is_written = self.with_undo_transaction("ConsultingCraft Element", || self.write_source_list(&slide, &list))?;
        // Undo would take back an earlier step when nothing changed.
        if is_written { self.offer_undo("Added.") } else { note("The list on this slide is up to date.") }
        Ok(())
    }

    fn make_reference_slide(&self) -> Result<(), HostError> {
        let (refs, anchors) = self.references()?;
        let all = all_lines(&listed(&refs, &anchors).0);
        if all.is_empty() {
            return Err(hint("Nothing is cited yet."));
        }
        let mut pages = Pages::default();
        self.edit_step(|| {
            pages = self.write_reference_slides(&all, true)?;
            Ok(())
        })?;
        // Undo would take back an earlier step when nothing changed.
        match (pages.is_written, pages.is_typed_over) {
            (true, false) => self.offer_undo("References slide is up to date."),
            (true, true) => self.offer_undo("References slide is up to date, except what was changed by hand."),
            (false, true) => note("The References slide was changed by hand and stays as it is."),
            (false, false) => note("The References slide is up to date already."),
        }
        Ok(())
    }

    /// Takes the titles and details from what Zotero just answered. Numbers stay.
    fn refresh(&self, said: &str) -> Result<(), HostError> {
        let found = zotero::said(said).map_err(|why| hint(&why))?;
        let (mut refs, _) = self.references()?;
        let mut changed = 0;
        for reference in &mut refs.refs {
            let Some(new) = found.iter().find(|new| new.id == reference.id) else { continue };
            let fresh = Reference { number: reference.number, ..new.clone() };
            if fresh != *reference {
                *reference = fresh;
                changed += 1;
            }
        }
        if changed == 0 {
            note("Zotero has nothing new.");
            return Ok(());
        }
        self.edit_step(|| {
            self.write_refs(&refs)?;
            self.follow(&refs, None)
        })?;
        self.offer_undo(&format!("Refreshed {changed}."));
        Ok(())
    }

    /// Takes our marks off. Numbers and lists stay as plain words, and nothing follows them any more.
    fn unlink(&self) -> Result<(), HostError> {
        let slides = self.slides()?;
        self.with_undo_transaction("ConsultingCraft Element", || {
            for (_, slide) in &slides {
                self.delete_tag(slide, TAG_CITE)?;
                self.delete_tag(slide, TAG_REFSLIDE)?;
                for shape in self.single_shapes(slide)? {
                    for tag in [TAG_CITE, TAG_LIST, TAG_REFPAGE] {
                        self.delete_tag(&shape, tag)?;
                    }
                }
            }
            // The hidden copy on every slide holds the references of the deck, also where nothing was cited.
            self.tagged.borrow_mut().extend(slides.iter().map(|(_, slide)| slide.clone()));
            self.delete_tag(&self.active_presentation()?, TAG_REFS)
        })?;
        self.offer_undo("Citations are plain text now.");
        Ok(())
    }

    fn ask_where_to_export(&self) -> Result<(), HostError> {
        let (refs, anchors) = self.references()?;
        if anchors.is_empty() {
            return Err(hint("Nothing is cited yet."));
        }
        if listed(&refs, &anchors).1.is_some() {
            return Err(hint("Put the numbers in order first, so that the table says what the slides say."));
        }
        let fields = vec![self.save_field("claims.csv".into(), &["csv"])?];
        self.ask_dialog(Dialog { id: "export_claims", title: "Export Table".into(), ok: "Save", fields, ..Default::default() })
    }

    pub(crate) fn export_claims(&self, answer: &Answer) -> Result<(), HostError> {
        let Some(path) = answer.values.get("path") else { return Ok(()) };
        let (refs, anchors) = self.references()?;
        let numbered = renumber(&refs.refs, &anchors, refs.style());
        // With the mark at its start a spreadsheet reads the accents and signs.
        let table = format!("\u{feff}{}", claims_table(&numbered.anchors, &numbered.ordered, refs.style(), ','));
        write_copy(path, table.as_bytes(), "Saved.")
    }
}

fn text_range(shape: &ComDispatch) -> Result<ComDispatch, HostError> {
    shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::host::spare::tests as ppt;
    use crate::overlay_bridge::tests::NOTES;
    use cc_core::mlr::compliance::Theme;
    use cc_core::mlr::lint::{check_slide, Run, Settings, Shape, Slide};

    impl MacPowerPointHost {
        /// Opens the box where the cursor is, and cites `id` there along with what is cited already.
        fn cite(&self, id: &str) -> Result<(), HostError> {
            let (spot, boxed) = self.cite_spot()?;
            BOX.set(Some((spot, Payload::default())));
            let chips: Vec<Chip> = boxed.refs.into_iter().chain([Chip { id: id.into(), page: String::new() }]).collect();
            self.put(&chips)
        }
    }

    fn found(text: &str) -> Vec<Finding> {
        let theme = Theme { fonts: vec!["Georgia".into()], min_font_pt: 7.0, footnote_pt: 7.5, ..Default::default() };
        let run = Run { text: text.into(), font: Some("Comic".into()), size_pt: Some(6.0), rgb: None };
        let slide = Slide { shapes: vec![Shape { id: 5, runs: vec![run], ..Default::default() }], ..Default::default() };
        check_slide(&Settings { theme, allowed: Vec::new(), compliance: None }, &slide, 0).findings
    }

    #[test]
    fn each_finding_is_said_in_a_short_sentence_with_its_button() {
        let list = rows(found("The superior drug: p = 0.000").into_iter().map(|f| (Some(7), f)).collect(), &Refs::default());
        let said: Vec<_> = list.iter().map(|row| (row.text.as_str(), row.severity, row.action, row.safe)).collect();
        for wanted in [
            ("This font is not in the theme.", "check", Some("Fix"), true),
            ("Text is 6 pt. The smallest here is 7 pt.", "check", Some("Fix"), true),
            ("“Superior” needs proof or must go.", "must", None, false),
            ("“p = 0.000” cannot be. Write p < 0.001.", "check", Some("Fix"), true),
            ("This slide has no title.", "check", None, false),
            ("No source line on this slide.", "check", Some("Add Line"), false),
        ] {
            assert!(said.contains(&wanted), "{wanted:?} not in {said:?}");
        }
        assert!(list.iter().all(|row| row.slide == Some(1) && row.slide_id == Some(7) && row.detail.is_some()));
    }

    #[test]
    fn a_color_is_told_without_the_words_of_the_code() {
        let theme = Theme { id: "house".into(), palette: vec![0x0000FF], ..Default::default() };
        let run = Run { text: "Sales".into(), font: None, size_pt: None, rgb: Some(0x00FF00) };
        let shape = Shape { id: 5, runs: vec![run], fill_rgb: Some(0xFF00FF), ..Default::default() };
        let slide = Slide { shapes: vec![shape], ..Default::default() };
        let found = check_slide(&Settings { theme, allowed: Vec::new(), compliance: None }, &slide, 0).findings;
        let said: Vec<_> = rows(found.into_iter().map(|f| (Some(7), f)).collect(), &Refs::default()).into_iter().filter_map(|row| row.detail).collect();
        for wanted in ["The fill color #FF00FF is not one of the theme’s colors.", "The text color #00FF00 is not one of the theme’s colors."] {
            assert!(said.iter().any(|one| one == wanted), "{wanted} not in {said:?}");
        }
    }

    #[test]
    fn the_same_finding_on_one_slide_is_listed_once() {
        let one = found("Sales").remove(0);
        assert_eq!(rows(vec![(Some(7), one.clone()), (Some(7), one.clone()), (Some(8), one)], &Refs::default()).len(), 2);
    }

    fn reference(id: &str, number: Option<u32>) -> Reference {
        Reference { id: id.into(), number, title: format!("Study {id}"), year: 2024, ..Default::default() }
    }

    fn anchor(slide_index: u32, id: &str, shown: &str) -> Anchor {
        Anchor { slide_index, shape_id: 5, ref_ids: vec![id.into()], last_rendered: shown.into(), ..Default::default() }
    }

    #[test]
    fn references_are_listed_by_the_number_the_slides_show_and_a_wrong_order_is_said() {
        let refs = Refs { style: None, refs: vec![reference("a", Some(1)), reference("b", Some(2)), reference("c", None)] };
        let (items, moved) = listed(&refs, &[anchor(0, "b", "2"), anchor(1, "a", "1")]);
        let seen: Vec<_> = items.iter().map(|item| (item.id.as_str(), item.number, item.slides.clone())).collect();
        assert_eq!(seen, [("a", Some(1), vec![2]), ("b", Some(2), vec![1]), ("c", None, vec![])]);
        assert_eq!(items[0].text, "Study a. 2024.");
        assert_eq!(moved.as_deref(), Some("2 numbers are out of order."));
        assert_eq!(listed(&refs, &[anchor(0, "a", "1"), anchor(1, "b", "2")]).1, None);
    }

    #[test]
    fn a_new_citation_takes_the_next_free_number_and_an_old_one_keeps_its_own() {
        let mut refs = Refs { style: None, refs: vec![reference("a", Some(1)), reference("b", Some(3)), reference("c", Some(9))] };
        let cited = [anchor(0, "a", "1"), anchor(1, "b", "3")];
        assert_eq!(number_for(&mut refs, &cited, "b"), 3);
        // Nothing cites `c` any more, so its old number says nothing.
        assert_eq!(number_for(&mut refs, &cited, "c"), 4);
        assert_eq!(refs.refs[2].number, Some(4));
    }

    #[test]
    fn what_the_column_sends_is_read() {
        let read = |json| serde_json::from_str::<Act>(json).unwrap();
        assert_eq!(read(r#"{"action":"go","shape_id":5,"slide_id":7}"#), Act::Go { slide_id: 7, shape_id: Some(5) });
        assert_eq!(read(r#"{"action":"fix_all","items":[{"key":"k","slide_id":0}]}"#), Act::FixAll { items: vec![One { key: "k".into(), slide_id: 0 }] });
        assert_eq!(read(r#"{"action":"style","style":"Vancouver"}"#), Act::Style { style: Style::Vancouver });
        assert_eq!(read(r#"{"action":"cite_put","refs":[{"id":"r1","page":"4"}]}"#), Act::CitePut { refs: vec![Chip { id: "r1".into(), page: "4".into() }] });
        assert_eq!(read(r#"{"action":"search","text":"a"}"#), Act::Search { text: "a".into(), said: None });
        assert_eq!(read(r#"{"action":"search","text":"a","said":""}"#), Act::Search { text: "a".into(), said: Some(String::new()) });
    }

    #[test]
    fn a_citation_types_a_raised_number_after_the_marked_words() {
        let (calls, done) = with_fake(None, &[], |app| {
            fake_says(
                &[("Count", 1), ("Id", 5), ("Start", 1), ("Length", 5), ("SlideIndex", 1), ("SlideID", 7)],
                &[("Text", "Sales"), ("CC_REFS", r#"{"refs":[{"id":"r1","title":"Study"}]}"#)],
            );
            fake_host(app).cite("r1")
        });
        done.unwrap();
        let names: Vec<&str> = calls.iter().map(|call| call.0.as_str()).collect();
        assert!(names.contains(&"InsertAfter") && names.contains(&"Superscript="), "{names:?}");
        // On the deck and on the shape.
        assert_eq!(names.windows(2).filter(|w| w == &["Tags", "Add"]).count(), 2, "{names:?}");
    }

    #[test]
    fn the_column_is_told_about_the_deck_and_a_click_meant_for_another_one_changes_nothing() {
        const NUMBERS: &[(&str, i32)] =
            &[("Count", 1), ("SlideID", 7), ("Id", 5), ("Left", 9), ("Top", 9), ("Width", 90), ("Height", 30), ("HasTextFrame", -1), ("HasText", -1), ("Size", 12), ("SlideIndex", 1), ("RGB", 255)];
        let (calls, told) = with_fake(None, &[], |app| {
            fake_says(NUMBERS, &[("Text", "Mean 4, p = 0.000"), ("Name", "Georgia"), ("FullName", "a.pptx")]);
            let host = fake_host(app);
            let told = host.review(r#"{"action":"check"}"#);
            fake_says(NUMBERS, &[("Text", "Mean 4, p = 0.000"), ("Name", "Georgia"), ("FullName", "b.pptx")]);
            host.review(r#"{"action":"ignore","key":"k","slide_id":7}"#);
            told
        });
        assert_eq!(times(&calls, "Add"), 0);
        for part in [r#""ok":true"#, r#""slides":1"#, r#""slide_id":7"#, r#""shape_id":5"#, r#""box":{"left":9.0"#, "cannot be. Write p < 0.001."] {
            assert!(told.contains(part), "{part} not in {told}");
        }
    }

    #[test]
    fn what_zotero_says_is_shown_without_what_the_deck_has_already() {
        let have = [Item { id: "zotero:AB12".into(), number: Some(1), short: String::new(), text: String::new(), slides: Vec::new() }];
        let said = r#"{"status":200,"body":"[{\"key\":\"AB12\",\"data\":{}},{\"key\":\"CD34\",\"data\":{}}]"}"#;
        let (found, note) = look("new", Some(said), &have, Style::Ama);
        assert_eq!((found.unwrap().into_iter().map(|item| item.id).collect::<Vec<_>>(), note), (vec!["zotero:CD34".to_string()], None));
        let (found, note) = look("old", Some(r#"{"status":200,"body":"[]"}"#), &have, Style::Ama);
        assert_eq!((found.unwrap().len(), note.as_deref()), (0, Some("Nothing in Zotero for this.")));
        let known = r#"{"status":200,"body":"[{\"key\":\"AB12\",\"data\":{}}]"}"#;
        let (found, note) = look("known", Some(known), &have, Style::Ama);
        assert_eq!((found.unwrap().len(), note.as_deref()), (0, Some("Nothing more in Zotero for this.")));
    }

    #[test]
    fn without_words_nothing_shows_and_a_search_under_way_says_so() {
        let (found, note) = look("  ", None, &[], Style::Ama);
        assert_eq!((found.is_none(), note), (true, None));
        let (found, note) = look("new", None, &[], Style::Ama);
        assert_eq!((found.is_none(), note.as_deref()), (true, Some("Searching…")));
    }

    #[test]
    fn a_reference_found_in_zotero_can_be_cited() {
        FOUND.set(vec![reference("zotero:AB12", None)]);
        let (calls, done) = with_fake(None, &[], |app| {
            fake_says(&[("Count", 1), ("Id", 5), ("Start", 1), ("Length", 5), ("SlideIndex", 1), ("SlideID", 7)], &[("Text", "Sales")]);
            fake_host(app).cite("zotero:AB12")
        });
        done.unwrap();
        assert_eq!(times(&calls, "InsertAfter"), 1);
    }

    #[test]
    fn after_undo_the_column_is_asked_to_look_once_more() {
        let (_, told) = with_fake(None, &[], |app| {
            fake_says(&[("Count", 0)], &[("FullName", "a.pptx")]);
            let host = fake_host(app);
            let mut told = vec![host.review(r#"{"action":"show"}"#)];
            forget(true);
            told.extend([0, 1].map(|_| host.review(r#"{"action":"show"}"#)));
            told
        });
        assert_eq!(told.iter().map(|said| said.contains(r#""again":true"#)).collect::<Vec<_>>(), [false, true, false], "{told:?}");
    }

    #[test]
    fn the_box_shows_the_citation_at_the_cursor_and_changes_that_one() {
        let refs = r#"{"refs":[{"id":"r1","number":1},{"id":"r2","title":"Two","authors":"van der Berg AB, Poe C","year":2025}]}"#;
        let host = open(refs, vec![vec![words(5, "Sales^1^", &[("r1", "1", 6)])]]);
        cursor(5, 7, 0);
        let told = host.review(r#"{"action":"cite_open"}"#);
        for part in [r#""refs":[{"id":"r1","page":""}]"#, r#""at":{"left":10.0"#, r#""short":"van der Berg 2025""#] {
            assert!(told.contains(part), "{part} not in {told}");
        }
        host.review(r#"{"action":"cite_put","refs":[{"id":"r1","page":"44"},{"id":"r2","page":""}]}"#);
        assert_eq!((says(0, 5), cites(0, 5)), ("Sales^1(p44),2^".into(), vec![cited("r1+r2", "1(p44),2", 6)]));
        // With nothing left in the box the number goes.
        host.review(r#"{"action":"cite_open"}"#);
        host.review(r#"{"action":"cite_put","refs":[]}"#);
        assert_eq!((says(0, 5), cites(0, 5)), ("Sales".into(), vec![]));
    }

    #[test]
    fn a_table_or_a_picture_takes_no_number_and_is_told_where_it_goes() {
        let host = open(TWO, vec![vec![words(5, "", &[])]]);
        cursor(5, 1, 0);
        let told = host.review(r#"{"action":"cite_open"}"#);
        assert!(told.contains(r#""note":"Goes into the slide’s source line.""#), "{told}");
    }

    #[test]
    fn words_that_changed_while_the_box_was_open_stay_as_they_are() {
        // Other words, and the same words with a number that is not raised any more.
        for now in ["Sales grew^1^", "Sales1"] {
            let host = open(TWO, vec![vec![words(5, "Sales^1^", &[("r1", "1", 6)])]]);
            cursor(5, 7, 0);
            host.review(r#"{"action":"cite_open"}"#);
            ppt::DECK.with_borrow_mut(|deck| deck.slides[0].shapes[0].text = ppt::styled(now));
            let before = ppt::deck();
            let told = host.review(r#"{"action":"cite_put","refs":[{"id":"r1"},{"id":"r2"}]}"#);
            assert!(told.contains("The words have changed"), "{told}");
            assert_eq!(ppt::deck(), before);
        }
    }

    #[test]
    fn citations_behind_a_change_in_the_words_move_along() {
        let at = |start| Anchor { char_start: Some(start), ..Default::default() };
        let mut anchors = [at(3), at(10)];
        shift(&mut anchors, 6, 0, 2);
        assert_eq!(anchors.map(|anchor| anchor.char_start), [Some(3), Some(12)]);
        let mut anchors = [at(9)];
        shift(&mut anchors, 6, 3, 1);
        assert_eq!(anchors[0].char_start, Some(7));
    }

    #[test]
    fn a_number_goes_before_the_space_that_a_selection_takes_along() {
        assert_eq!([(1, 6), (1, 5), (7, 0)].map(|(start, length)| behind("Sales grew ", start, length)), [6, 6, 7]);
    }

    #[test]
    fn a_citation_is_touched_by_the_cursor_on_either_side_of_it() {
        // The mark takes places 6 and 7.
        assert_eq!([(5, 0), (6, 0), (8, 0), (9, 0), (1, 5), (1, 4)].map(|(start, length)| touches(start, length, 6, 2)), [false, true, true, false, true, false]);
    }

    #[test]
    fn refresh_keeps_the_number_and_writes_only_what_changed() {
        const DECK_HAS: &[(&str, &str)] = &[("CC_REFS", r#"{"refs":[{"id":"zotero:AB12","title":"Old","number":2}]}"#)];
        let written = |title: &str| {
            let said = serde_json::json!({ "status": 200, "body": format!(r#"[{{"key":"AB12","data":{{"title":"{title}"}}}}]"#) }).to_string();
            let json = serde_json::json!({ "action": "refresh", "said": said }).to_string();
            let (calls, ()) = with_fake(None, &[], |app| {
                fake_says(&[("Count", 1), ("Id", 5), ("SlideID", 7)], DECK_HAS);
                fake_host(app).review(&json);
            });
            times(&calls, "Add")
        };
        assert_eq!((written("Old"), written("New") > 0), (0, true));
    }

    const TWO: &str = r#"{"refs":[{"id":"r1","number":1,"title":"One"},{"id":"r2","number":2,"title":"Two"}]}"#;
    const SOURCE: &str = r#"{"part":"source","look":"house"}"#;

    /// A text box that cites: which reference, the mark, and where it was written.
    fn words(key: u32, text: &str, cites: &[(&str, &str, u32)]) -> ppt::Shape {
        let anchor = |&(id, mark, at): &(&str, &str, u32)| Anchor { ref_ids: vec![id.into()], last_rendered: mark.into(), char_start: Some(at), ..Default::default() };
        let json = to_json(&cites.iter().map(anchor).collect::<Vec<_>>()).unwrap();
        let tags = if cites.is_empty() { Vec::new() } else { ppt::tags(&[(TAG_CITE, &json)]) };
        ppt::Shape { key, name: format!("Box {key}"), text: ppt::styled(text), tags, ..Default::default() }
    }

    /// A source line, and the list of ours in it.
    fn source(text: &str, list: &str) -> ppt::Shape {
        let tags = [("CC_PART", SOURCE), (TAG_LIST, list)];
        ppt::Shape { tags: ppt::tags(&tags[..if list.is_empty() { 1 } else { 2 }]), ..words(9, text, &[]) }
    }

    /// Opens a deck with these references and slides, the first one in front.
    fn open(refs: &str, slides: Vec<Vec<ppt::Shape>>) -> MacPowerPointHost {
        let slides = slides.into_iter().enumerate().map(|(i, shapes)| ppt::Slide { id: 7 + i as u32, shapes, ..Default::default() }).collect();
        ppt::DECK.set(ppt::Deck { path: "a.pptx".into(), tags: ppt::tags(&[(TAG_REFS, refs)]), slides, ..Default::default() });
        NOTES.take();
        ppt::host()
    }

    /// The text of a shape as it is now, with what is raised between ^ and what is slanted between _.
    fn says(slide: usize, key: u32) -> String {
        ppt::written(&ppt::deck().slides[slide].shape(key).unwrap().text)
    }

    fn tag_of(tags: &[(String, String)], key: &str) -> String {
        tags.iter().find(|tag| tag.0 == key).map(|tag| tag.1.clone()).unwrap_or_default()
    }

    /// What a shape cites as its tag has it: the references, the mark and its place.
    fn cites(slide: usize, key: u32) -> Vec<(String, String, u32)> {
        let json = tag_of(&ppt::deck().slides[slide].shape(key).unwrap().tags, TAG_CITE);
        let list: Vec<Anchor> = serde_json::from_str(&json).unwrap_or_default();
        list.into_iter().map(|a| (a.ref_ids.join("+"), a.last_rendered, a.char_start.unwrap_or(0))).collect()
    }

    fn numbers() -> Vec<(String, Option<u32>)> {
        let refs: Refs = serde_json::from_str(&tag_of(&ppt::deck().tags, TAG_REFS)).unwrap();
        refs.refs.into_iter().map(|r| (r.id, r.number)).collect()
    }

    fn cursor(key: u32, at: usize, length: usize) {
        ppt::DECK.with_borrow_mut(|deck| deck.cursor = (key, at, length));
    }

    fn cited(id: &str, mark: &str, at: u32) -> (String, String, u32) {
        (id.into(), mark.into(), at)
    }

    #[test]
    fn renumbering_writes_each_number_where_its_mark_stands_now() {
        // "Long heading text: " was deleted in front of the marks on the second slide.
        let host = open(TWO, vec![
            vec![words(5, "Phase 1 gain^2^", &[("r2", "2", 13)])],
            vec![words(5, "alpha^1^ beta^2^", &[("r1", "1", 25), ("r2", "2", 31)])],
        ]);
        host.act(Act::Renumber).unwrap();
        assert_eq!([says(0, 5), says(1, 5)], ["Phase 1 gain^1^", "alpha^2^ beta^1^"]);
        assert_eq!((cites(0, 5), cites(1, 5)), (vec![cited("r2", "1", 13)], vec![cited("r1", "2", 6), cited("r2", "1", 12)]));
        assert_eq!(numbers(), [("r1".to_string(), Some(2)), ("r2".to_string(), Some(1))]);
        assert_eq!(NOTES.take(), ["1 Numbers are in order. [Undo: undo]"]);
    }

    #[test]
    fn the_places_that_are_kept_follow_numbers_that_get_shorter() {
        let refs = r#"{"refs":[{"id":"x","number":10},{"id":"y","number":2},{"id":"z","number":1}]}"#;
        let host = open(refs, vec![vec![words(5, "😀^10^ b^2^ c^1^", &[("z", "1", 11), ("x", "10", 3), ("y", "2", 7)])]]);
        host.act(Act::Renumber).unwrap();
        assert_eq!((says(0, 5), cites(0, 5)), ("😀^1^ b^2^ c^3^".into(), vec![cited("x", "1", 3), cited("y", "2", 6), cited("z", "3", 9)]));
    }

    #[test]
    fn renumbering_leaves_what_a_pasted_slide_cites_from_another_deck() {
        let pasted = vec![words(5, "theirs^3^ ours^1^", &[("zz", "3", 7), ("r1", "1", 13)]), source("1. One.\r3. Theirs.", "1. One.\r3. Theirs.")];
        let host = open(TWO, vec![vec![words(5, "x^2^", &[("r2", "2", 2)])], pasted]);
        host.act(Act::Renumber).unwrap();
        assert_eq!([says(0, 5), says(1, 5), says(1, 9)], ["x^1^", "theirs^3^ ours^2^", "1. One.\r3. Theirs."]);
        assert_eq!(cites(1, 5), [cited("zz", "3", 7), cited("r1", "2", 13)]);
        assert_eq!(NOTES.take(), ["1 Numbers are in order, but 1 could not be changed. Look for it by hand. [Undo: undo]"]);
        // Nor does our list take its place.
        ppt::DECK.with_borrow_mut(|deck| deck.front = 1);
        assert!(host.act(Act::PutOnSlide).unwrap_err().to_string().contains("not in this presentation"));
        assert_eq!(says(1, 9), "1. One.\r3. Theirs.");
    }

    #[test]
    fn a_number_that_could_be_another_one_is_left_and_told() {
        // One of the raised twos is ours, and nothing says which.
        let host = open(TWO, vec![vec![words(5, "so^2^ and so^2^", &[("r2", "2", 30)])]]);
        host.act(Act::Renumber).unwrap();
        assert_eq!((says(0, 5), cites(0, 5)), ("so^2^ and so^2^".into(), vec![cited("r2", "2", 30)]));
        assert!(NOTES.take()[0].contains("1 could not be changed"));
    }

    #[test]
    fn a_cited_box_in_a_group_still_cites() {
        let group = |inside| ppt::Shape { key: 4, name: "Group".into(), group: vec![inside], ..Default::default() };
        let host = open(TWO, vec![vec![group(words(5, "alpha^2^", &[("r2", "2", 6)]))], vec![words(5, "beta^1^", &[("r1", "1", 5)])]]);
        let (refs, anchors) = host.references().unwrap();
        assert_eq!(listed(&refs, &anchors).0.iter().map(|item| item.slides.clone()).collect::<Vec<_>>(), [[2], [1]]);
        host.act(Act::Renumber).unwrap();
        assert_eq!([says(0, 5), says(1, 5)], ["alpha^1^", "beta^2^"]);
        // Unlinked, the words and numbers stay.
        host.act(Act::Unlink).unwrap();
        assert_eq!((says(0, 5), cites(0, 5), tag_of(&ppt::deck().tags, TAG_REFS)), ("alpha^1^".into(), vec![], String::new()));
    }

    #[test]
    fn a_deleted_number_no_longer_counts() {
        let host = open(TWO, vec![vec![words(5, "Phase 1 trial", &[("r1", "1", 14)])]]);
        assert_eq!(host.references().unwrap().1, []);
    }

    #[test]
    fn the_box_opens_with_the_mark_at_the_cursor_after_typing_in_front() {
        let host = open(TWO, vec![vec![words(5, "New: alpha^1^ beta^1^", &[("r1", "1", 6), ("r1", "1", 12)])]]);
        cursor(5, 18, 0);
        assert!(host.review(r#"{"action":"cite_open"}"#).contains(r#""refs":[{"id":"r1","page":""}]"#));
        let told = host.review(r#"{"action":"cite_put","refs":[{"id":"r2"}]}"#);
        assert!(told.contains(r#""ok":true"#), "{told}");
        assert_eq!((says(0, 5), cites(0, 5)), ("New: alpha^1^ beta^2^".into(), vec![cited("r1", "1", 11), cited("r2", "2", 17)]));
    }

    #[test]
    fn a_new_citation_in_front_moves_the_ones_behind_it() {
        let host = open(TWO, vec![vec![words(5, "😀 alpha beta^1^", &[("r1", "1", 14)])]]);
        cursor(5, 4, 5);
        host.cite("r2").unwrap();
        assert_eq!((says(0, 5), cites(0, 5)), ("😀 alpha^2^ beta^1^".into(), vec![cited("r1", "1", 15), cited("r2", "2", 9)]));
    }

    #[test]
    fn a_changed_citation_keeps_the_words_it_stands_for() {
        let host = open(TWO, vec![vec![words(5, "Sales grew", &[])]]);
        cursor(5, 1, 10);
        host.cite("r1").unwrap();
        cursor(5, 12, 0);
        host.cite("r2").unwrap();
        let (_, anchors) = host.references().unwrap();
        assert_eq!((says(0, 5), anchors[0].claim_text_snippet.as_str()), ("Sales grew^1–2^".into(), "Sales grew"));
    }

    #[test]
    fn the_column_reads_the_deck_again_only_after_a_change() {
        let is_kept = |id: &str| {
            let host = open(TWO, vec![vec![words(5, "Sales", &[])]]);
            host.asked.borrow_mut().deck = "a.pptx".into();
            crate::ACTIVE_HOST.set(Some(host));
            LAST.set(Some(Payload::default()));
            crate::answer_dialog(&serde_json::from_value(serde_json::json!({ "id": id, "values": { "language": "German" } })).unwrap());
            crate::ACTIVE_HOST.take();
            UNDONE.take();
            LAST.take().is_some()
        };
        assert_eq!(["stop_waiting", "language", "undo"].map(is_kept), [true, false, false]);
    }

    #[test]
    fn a_box_that_was_opened_in_another_presentation_writes_nothing() {
        for shape in [words(5, "Sales", &[]), ppt::Shape { tags: ppt::tags(&[("CC_FIGURE", "{}")]), ..words(5, "Sales", &[]) }] {
            let host = open(TWO, vec![vec![shape, source("Source: us", "")]]);
            cursor(5, 6, 0);
            host.review(r#"{"action":"cite_open"}"#);
            ppt::DECK.with_borrow_mut(|deck| deck.path = "b.pptx".into());
            let before = ppt::deck();
            let told = host.review(r#"{"action":"cite_put","refs":[{"id":"r1"}]}"#);
            assert!(told.contains("Another presentation is in front now."), "{told}");
            assert_eq!(ppt::deck(), before);
        }
    }

    #[test]
    fn a_section_title_cites_in_the_source_line() {
        // Its words are the name of the section across the deck.
        let title = ppt::Shape { tags: ppt::tags(&[("CC_FIELD", "{}")]), ..words(5, "Market growth", &[]) };
        let host = open(TWO, vec![vec![title, source("Source: us", "")]]);
        cursor(5, 1, 13);
        host.cite("r1").unwrap();
        assert_eq!([says(0, 5), says(0, 9)], ["Market growth", "Source: us\r1. One."]);
    }

    #[test]
    fn the_list_goes_into_the_source_line_without_taking_what_was_written() {
        const SAMPLE: &str = "Note: What the reader must know\rSource: Where the numbers come from";
        const NOTED: &str = "Note: ITT population, _n = 240_\rSource: Where the numbers come from";
        for (before, after) in [
            (SAMPLE, "1. One."),
            (NOTED, "Note: ITT population, _n = 240_\r1. One."),
            ("Source: Where the numbers come from\rNote: ours", "1. One.\rNote: ours"),
            ("Source: Where the numbers come from, in _euros_", "Source: Where the numbers come from, in _euros\r1. One._"),
            ("Source: _own_ work", "Source: _own_ work\r1. One."),
            ("Source: own work^2^", "Source: own work^2^\r1. One."),
            ("Source: own work\r", "Source: own work\r1. One."),
            (" ", "1. One."),
        ] {
            let host = open(TWO, vec![vec![words(5, "x^1^", &[("r1", "1", 2)]), source(before, "")]]);
            host.act(Act::PutOnSlide).unwrap();
            assert_eq!(says(0, 9), after);
            assert_eq!(NOTES.take(), ["1 Added. [Undo: undo]"]);
            // The second time there is nothing to take back.
            host.act(Act::PutOnSlide).unwrap();
            assert_eq!((says(0, 9).as_str(), NOTES.take()), (after, vec!["0 The list on this slide is up to date.".to_string()]));
        }
    }

    #[test]
    fn a_list_that_changes_leaves_the_words_around_it_as_they_were_formatted() {
        let list = "1. One. doi:1.";
        let refs = r#"{"refs":[{"id":"r1","number":1,"title":"One","doi":"1"}]}"#;
        let cited = || words(5, "x^1^", &[("r1", "1", 2)]);
        let host = open(refs, vec![
            vec![cited(), source(&format!("Source: _company report_, see^4^\r{list}\rNote: _n = 240_"), list)],
            vec![cited(), source("Source: us\r1. One. My own words.", list)],
            // A second line on the same slide has the list, and the first one was typed over.
            vec![cited(), source("typed over", list), ppt::Shape { key: 10, ..source(list, list) }],
        ]);
        host.act(Act::Style { style: Style::Vancouver }).unwrap();
        assert_eq!(says(0, 9), "Source: _company report_, see^4^\r1. One. doi: 1.\rNote: _n = 240_");
        assert_eq!(says(1, 9), "Source: us\r1. One. My own words.");
        assert_eq!([says(2, 9), says(2, 10)], ["typed over", "1. One. doi: 1."]);
    }

    #[test]
    fn a_list_is_taken_out_with_its_line() {
        assert_eq!(list_edit("Source: us\r1. A.", Some("1. A."), ""), (11, 6, String::new()));
        assert_eq!(list_edit("1. A.\rNote: x", Some("1. A."), ""), (1, 6, String::new()));
        assert_eq!(list_edit("1. A.", Some("1. A."), ""), (1, 5, String::new()));
        // An entry that somebody typed ends like ours.
        assert_eq!(list_edit("11. A.\r1. A.", Some("1. A."), "1. B."), (8, 5, "1. B.".into()));
    }

    #[test]
    fn a_picture_that_is_cited_no_more_takes_its_list_along() {
        let picture = || ppt::Shape { tags: ppt::tags(&[("CC_FIGURE", "{}")]), ..words(5, "Sales", &[]) };
        let host = open(TWO, vec![vec![picture(), source("Source: _us_", "")]]);
        cursor(5, 1, 0);
        host.cite("r1").unwrap();
        assert_eq!(says(0, 9), "Source: _us\r1. One._");
        host.review(r#"{"action":"cite_open"}"#);
        host.review(r#"{"action":"cite_put","refs":[]}"#);
        assert_eq!((says(0, 9), tag_of(&ppt::deck().slides[0].tags, TAG_CITE)), ("Source: _us_".into(), String::new()));
    }

    #[test]
    fn a_list_that_cannot_be_read_is_never_written_over() {
        let newer = r#"{"style":"Harvard","refs":[{"id":"r1","number":1}]}"#;
        let broken = |shape: ppt::Shape| ppt::Shape { tags: ppt::tags(&[(TAG_CITE, r#"[{"refIds":{}}]"#)]), ..shape };
        for (refs, shape) in [(newer, words(5, "Sales", &[])), (TWO, broken(words(5, "Sales^1^", &[]))), (r#"{"refs":[]}"#, broken(words(5, "Sales^1^", &[])))] {
            let host = open(refs, vec![vec![shape]]);
            FOUND.set(vec![reference("r1", None)]);
            cursor(5, 1, 5);
            let before = ppt::deck();
            let told = host.review(r#"{"action":"cite_open"}"#);
            assert!(told.contains("newer version of ConsultingCraft"), "{told}");
            assert!(host.cite("r1").unwrap_err().to_string().contains("newer version"));
            assert_eq!(ppt::deck(), before);
        }
    }

    #[test]
    fn references_from_two_searches_are_cited_together() {
        let host = open(r#"{"refs":[]}"#, vec![vec![words(5, "Sales", &[])]]);
        cursor(5, 6, 0);
        host.review(r#"{"action":"cite_open"}"#);
        for key in ["AB12", "CD34"] {
            let said = serde_json::json!({ "status": 200, "body": format!(r#"[{{"key":"{key}","data":{{}}}}]"#) }).to_string();
            host.review(&serde_json::json!({ "action": "search", "text": key, "said": said }).to_string());
        }
        let told = host.review(r#"{"action":"cite_put","refs":[{"id":"zotero:AB12"},{"id":"zotero:CD34"}]}"#);
        assert!(told.contains(r#""ok":true"#) && says(0, 5) == "Sales^1–2^", "{told}");
        // They are only for the box they were found in.
        host.review(r#"{"action":"cite_open"}"#);
        assert!(FOUND.take().is_empty());
    }

    #[test]
    fn an_unused_reference_is_named() {
        let refs = [Reference { authors: "Doe J, Poe C".into(), year: 2025, ..reference("zotero:AB12", None) }];
        let anchor = Anchor { ref_ids: vec!["zotero:ZZ".into()], shape_id: 5, ..Default::default() };
        let theme = Theme::default();
        let found = cc_core::mlr::lint::check_deck(&Settings { theme, allowed: Vec::new(), compliance: None }, &[], &refs, &[anchor], None);
        let refs = Refs { style: None, refs: refs.into() };
        let said: Vec<_> = rows(found.into_iter().map(|f| (None, f)).collect(), &refs).into_iter().map(|row| (row.text, row.detail.unwrap())).collect();
        let wanted = [
            ("“Doe 2025” is in the list but never cited.", "No slide cites this reference: Doe J, Poe C. Study zotero:AB12. 2025."),
            ("A citation points to no reference.", "The reference of this citation is not in this presentation. Cite it here again, or take the number out."),
        ];
        for (text, detail) in wanted {
            assert!(said.contains(&(text.to_string(), detail.to_string())), "{text} not in {said:?}");
        }
    }

    #[test]
    fn the_references_slide_offers_undo_only_when_it_wrote_something() {
        let page = |text: &str| {
            let list = ppt::Shape { tags: ppt::tags(&[(TAG_REFPAGE, "=1. Old.")]), ..words(5, text, &[]) };
            let host = open(TWO, vec![vec![words(5, "x^1^", &[("r1", "1", 2)])], vec![list]]);
            ppt::DECK.with_borrow_mut(|deck| deck.slides[1].tags = ppt::tags(&[(TAG_REFSLIDE, "1")]));
            let said = || {
                host.act(Act::ReferenceSlide).unwrap();
                NOTES.take().remove(0)
            };
            ([said(), said()], says(1, 5))
        };
        assert_eq!(page("1. Old."), (["1 References slide is up to date. [Undo: undo]".into(), "0 The References slide is up to date already.".into()], "1. One.".into()));
        let typed = "0 The References slide was changed by hand and stays as it is.";
        assert_eq!(page("1. My own"), ([typed.into(), typed.into()], "1. My own".into()));
    }

    #[test]
    fn a_deck_without_references_of_its_own_leaves_a_pasted_list() {
        let list = ppt::Shape { tags: ppt::tags(&[(TAG_REFPAGE, "=1. Theirs.")]), ..words(5, "1. Theirs.", &[]) };
        let host = open("", vec![vec![list]]);
        ppt::DECK.with_borrow_mut(|deck| deck.slides[0].tags = ppt::tags(&[(TAG_REFSLIDE, "1")]));
        host.act(Act::Style { style: Style::Vancouver }).unwrap();
        assert_eq!(says(0, 5), "1. Theirs.");
    }

    #[test]
    fn unlinking_leaves_no_citation_in_a_hidden_copy() {
        let marked = |key| ppt::Shape { tags: ppt::tags(&[("CC_CELL", "1")]), ..words(key, "Logo", &[]) };
        let host = open(TWO, vec![vec![words(5, "x^1^", &[("r1", "1", 2)]), marked(6)], vec![words(5, "y^1^", &[("r1", "1", 2)]), marked(6)], vec![marked(6)]]);
        host.act(Act::Style { style: Style::Vancouver }).unwrap();
        let copies = || ppt::deck().slides.iter().map(|slide| format!("{:?}", slide.spare().expect("a copy"))).collect::<Vec<_>>();
        assert!(copies().iter().all(|copy| copy.contains("CC_REFS")));
        host.act(Act::Unlink).unwrap();
        for copy in copies() {
            assert!(!copy.contains("CC_REFS") && !copy.contains("CC_CITE") && copy.contains("CC_CELL"), "{copy}");
        }
    }

    #[test]
    fn all_safe_fixes_are_one_step_to_undo() {
        let (calls, done) = with_fake(None, &[], |app| {
            fake_says(
                &[("Count", 2), ("SlideID", 7), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("Size", 12), ("SlideIndex", 1), ("RGB", 255)],
                &[("Text", "Mean 4, p = 0.000"), ("Name", "Georgia")],
            );
            let host = fake_host(app);
            let found = host.check_the_deck().unwrap().found;
            let items: Vec<One> = found
                .iter()
                .filter(|(_, f)| f.rule == "MLR-PVAL-001" && f.change.is_some())
                .map(|(slide, f)| One { key: f.key(), slide_id: slide.unwrap() })
                .take(1)
                .cycle()
                .take(2)
                .collect();
            assert_eq!(items.len(), 2);
            host.fix_all(&items)
        });
        done.unwrap();
        assert_eq!(times(&calls, "Run"), 1);
    }
}
