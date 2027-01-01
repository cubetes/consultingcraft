//! References and their numbers: ranges, AMA and Vancouver, numbering by first appearance, the claims table.

use super::text::{self, char_at, ws};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Reference {
    pub id: String,
    pub number: Option<u32>,
    pub authors: String,
    pub title: String,
    pub journal_or_source: String,
    pub year: u32,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub pmid: String,
    pub doi: String,
    pub nct_id: String,
    pub veeva_claim_id: String,
    pub locator: String,
    pub data_cut_date: String,
    pub notes: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCell {
    pub row: u32,
    pub col: u32,
}

/// One claim on a slide and the references it rests on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Anchor {
    pub claim_id: String,
    pub slide_index: u32,
    pub shape_id: u32,
    /// What a reviewer reads in the claims table.
    pub shape_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_cell: Option<TableCell>,
    pub claim_text_snippet: String,
    pub ref_ids: Vec<String>,
    /// The page or place in a reference that this claim rests on, by its id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pages: BTreeMap<String, String>,
    pub char_start: Option<u32>,
    /// None while it is not certain where the mark stands (see `find_marks`).
    pub char_length: Option<u32>,
    pub last_rendered: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    #[serde(rename = "AMA")]
    Ama,
    Vancouver,
}

/// `[1,2,3,5,7,8]` as `1–3,5,7–8`. Zeros and repeats are left out.
pub fn collapse(numbers: &[u32]) -> String {
    let mut sorted: Vec<u32> = numbers.iter().copied().filter(|&n| n > 0).collect();
    sorted.sort_unstable();
    sorted.dedup();
    sorted
        .chunk_by(|a, b| *b == a + 1)
        .map(|run| match run {
            [one] => one.to_string(),
            _ => format!("{}–{}", run[0], run[run.len() - 1]),
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// "44" as "p44" and "3-5" as "pp3–5"; anything else as typed.
pub fn page_words(page: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match page.split_once(['-', '–']) {
        Some((from, to)) if digits(from.trim()) && digits(to.trim()) => format!("pp{}–{}", from.trim(), to.trim()),
        None if digits(page) => format!("p{page}"),
        _ => page.into(),
    }
}

/// What a citation shows: the numbers with runs joined, and one with a page on its own, `1(p44),2–4`.
pub fn shown(parts: &[(u32, &str)]) -> String {
    let mut sorted: Vec<(u32, &str)> = parts.iter().map(|&(number, page)| (number, page.trim())).filter(|p| p.0 > 0).collect();
    // Of the same number twice, the one with a page is kept.
    sorted.sort_by_key(|&(number, page)| (number, page.is_empty()));
    sorted.dedup_by_key(|p| p.0);
    let mut out = Vec::new();
    for run in sorted.chunk_by(|a, b| a.1.is_empty() && b.1.is_empty()) {
        match run {
            [(number, page)] if !page.is_empty() => out.push(format!("{number}({})", page_words(page))),
            _ => out.push(collapse(&run.iter().map(|p| p.0).collect::<Vec<_>>())),
        }
    }
    out.join(",")
}

fn sentence(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || s.ends_with(['.', '!', '?']) {
        s.to_string()
    } else {
        format!("{s}.")
    }
}

/// The dash between two page numbers: an en dash for AMA, a hyphen for Vancouver.
fn pages(pages: &str, style: Style) -> String {
    let (from, to) = match style {
        Style::Ama => ('-', '–'),
        Style::Vancouver => ('–', '-'),
    };
    let chars: Vec<char> = pages.trim().chars().collect();
    let between = |i: usize| {
        i > 0 && chars[i - 1].is_ascii_digit() && chars.get(i + 1).is_some_and(char::is_ascii_digit)
    };
    chars.iter().enumerate().map(|(i, &c)| if c == from && between(i) { to } else { c }).collect()
}

fn locator(r: &Reference, style: Style) -> String {
    // An entry in Zotero may have no date.
    let mut out = if r.year == 0 { String::new() } else { r.year.to_string() };
    let (volume, issue) = (r.volume.trim(), r.issue.trim());
    match (volume.is_empty(), issue.is_empty()) {
        (false, false) => out += &format!(";{volume}({issue})"),
        (false, true) => out += &format!(";{volume}"),
        (true, false) => out += &format!(";({issue})"),
        (true, true) => {}
    }
    if !r.pages.trim().is_empty() {
        out += &format!(":{}", pages(&r.pages, style));
    }
    if !out.is_empty() {
        out.push('.');
    }
    out
}

/// One entry of the reference list. Authors are printed as typed.
pub fn format_reference(r: &Reference, number: u32, style: Style) -> String {
    let mut parts = vec![
        format!("{number}."),
        sentence(&r.authors),
        sentence(&r.title),
        sentence(&r.journal_or_source),
        locator(r, style),
    ];
    let labels = match style {
        Style::Ama => ["doi:", "PMID: ", "ClinicalTrials.gov: ", "Data cut: "],
        Style::Vancouver => ["doi: ", "PubMed PMID: ", "ClinicalTrials.gov ID: ", "Data cutoff: "],
    };
    for (label, value) in labels.iter().zip([&r.doi, &r.pmid, &r.nct_id, &r.data_cut_date]) {
        if !value.trim().is_empty() {
            parts.push(sentence(&format!("{label}{}", value.trim())));
        }
    }
    parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Renumbered {
    /// The cited references in order of first appearance, each with its new number.
    pub ordered: Vec<Reference>,
    /// The claims in reading order, `last_rendered` filled in.
    pub anchors: Vec<Anchor>,
    pub number_of: HashMap<String, u32>,
    /// Old number to new, for text that already shows numbers.
    pub remap: BTreeMap<u32, u32>,
    pub orphans: Vec<String>,
    pub missing: Vec<String>,
    pub per_slide: BTreeMap<u32, Vec<String>>,
    pub bibliography: Vec<String>,
}

/// Numbers the references by first appearance: slide by slide, then shape by shape in the order the shapes first
/// come in `anchors` (the host lists them in PowerPoint's reading order), then row, column and place in the text.
pub fn renumber(references: &[Reference], anchors: &[Anchor], style: Style) -> Renumbered {
    let mut by_id: HashMap<&str, &Reference> = HashMap::new();
    for r in references {
        by_id.entry(&r.id).or_insert(r);
    }
    let mut shape_at = HashMap::new();
    for (i, a) in anchors.iter().enumerate() {
        shape_at.entry((a.slide_index, a.shape_id)).or_insert(i);
    }
    let mut sorted: Vec<&Anchor> = anchors.iter().collect();
    sorted.sort_by_key(|a| {
        let cell = a.table_cell.map(|c| (c.row, c.col));
        (a.slide_index, shape_at[&(a.slide_index, a.shape_id)], cell, a.char_start.unwrap_or(0))
    });

    let mut out = Renumbered::default();
    let mut on_slide: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut unknown = HashSet::new();
    for anchor in sorted {
        let mut numbers = Vec::new();
        let mut parts = Vec::new();
        for id in &anchor.ref_ids {
            let Some(&r) = by_id.get(id.as_str()) else {
                if unknown.insert(id) {
                    out.missing.push(id.clone());
                }
                continue;
            };
            let next = out.ordered.len() as u32 + 1;
            let number = *out.number_of.entry(id.clone()).or_insert(next);
            if number == next {
                if let Some(old) = r.number.filter(|&n| n > 0) {
                    out.remap.entry(old).or_insert(number);
                }
                out.ordered.push(Reference { number: Some(number), ..r.clone() });
            }
            numbers.push(number);
            parts.push((number, anchor.pages.get(id).map_or("", String::as_str)));
            on_slide.entry(anchor.slide_index).or_default().push(number);
        }
        out.anchors.push(Anchor { last_rendered: shown(&parts), ..anchor.clone() });
    }
    let mut listed = HashSet::new();
    out.orphans = references
        .iter()
        .filter(|r| listed.insert(&r.id) && !out.number_of.contains_key(&r.id))
        .map(|r| r.id.clone())
        .collect();
    out.bibliography =
        out.ordered.iter().map(|r| format_reference(r, r.number.unwrap_or(0), style)).collect();
    for (slide, mut numbers) in on_slide {
        numbers.sort_unstable();
        numbers.dedup();
        let entries = numbers.iter().map(|&n| out.bibliography[n as usize - 1].clone()).collect();
        out.per_slide.insert(slide, entries);
    }
    out
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether what is raised at this place reads like m² or 10⁹.
fn is_power(before: &str, raised: &str) -> bool {
    let mark = match raised {
        "2" => '²',
        "3" => '³',
        _ => '¹',
    };
    text::is_exponent(&format!("{before}{mark}"), before.len())
}

/// Where the citations of one text stand now, in order. `raised` are its raised pieces, each with its place, and places
/// count from 1 in UTF-16 units. A citation is there when a whole raised piece says what was last written for it. One whose
/// mark was deleted is left out. One that cannot be told from other raised text stays, but without a `char_length`: it
/// still counts as cited, and nothing may be written there.
pub fn find_marks(text: &str, raised: &[(u32, String)], stored: Vec<Anchor>) -> Vec<Anchor> {
    let all: Vec<u16> = text.encode_utf16().collect();
    let mut pieces: Vec<(u32, &str)> = Vec::new();
    for (start, piece) in raised {
        let mut at = *start;
        for line in piece.split_inclusive(['\r', '\u{b}']) {
            // A space typed behind a mark is raised with it.
            let mark = line.trim();
            if !mark.is_empty() {
                pieces.push((at + units(&line[..line.len() - line.trim_start().len()]) as u32, mark));
            }
            at += units(line) as u32;
        }
    }
    let before = |at: u32| String::from_utf16_lossy(&all[..(at.saturating_sub(1) as usize).min(all.len())]);
    let follows_claim = |at: u32, anchor: &Anchor| {
        let claim = anchor.claim_text_snippet.trim();
        !claim.is_empty() && before(at).trim_end().ends_with(claim)
    };
    let is_where_written = |at: u32, anchor: &Anchor| anchor.char_start == Some(at);

    let mut by_mark: BTreeMap<String, Vec<Anchor>> = BTreeMap::new();
    for anchor in stored {
        by_mark.entry(anchor.last_rendered.clone()).or_default().push(anchor);
    }
    let known: HashSet<String> = by_mark.keys().cloned().collect();
    let mut found = Vec::new();
    for (mark, mut anchors) in by_mark {
        anchors.sort_by_key(|anchor| anchor.char_start);
        let mut free: Vec<u32> = pieces.iter().filter(|(_, piece)| *piece == mark).map(|(at, _)| *at).collect();
        let all = free.len();
        free.retain(|&at| !is_power(&before(at), &mark) || anchors.iter().any(|a| is_where_written(at, a) || follows_claim(at, a)));
        let has_power = free.len() < all;
        let mut at: Vec<Option<u32>> = vec![None; anchors.len()];
        if free.len() != anchors.len() {
            // One was deleted, or somebody raised the same number: first those that something speaks for.
            for (anchor, at) in anchors.iter().zip(&mut at) {
                let there = free.iter().position(|&at| follows_claim(at, anchor)).or_else(|| free.iter().position(|&at| is_where_written(at, anchor)));
                *at = there.map(|i| free.remove(i));
            }
        }
        if free.len() <= at.iter().filter(|at| at.is_none()).count() {
            at.iter_mut().filter(|at| at.is_none()).zip(free.drain(..)).for_each(|(at, there)| *at = Some(there));
        }
        // More of them than are ours, one that reads like m², or typed together with something else.
        let is_unsure = !free.is_empty() || has_power || !mark.is_empty() && pieces.iter().any(|(_, piece)| !known.contains(*piece) && piece.contains(&mark));
        for (anchor, at) in anchors.into_iter().zip(at) {
            if at.is_some() || is_unsure {
                found.push(Anchor { char_start: at.or(anchor.char_start), char_length: at.map(|_| units(&mark) as u32), ..anchor });
            }
        }
    }
    found.sort_by_key(|anchor| anchor.char_start);
    found
}

/// A field of the claims table. What a spreadsheet would run as a formula gets an apostrophe in front.
fn field(value: &str, delimiter: char) -> String {
    let runs = value.starts_with(['\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']);
    let safe = if runs { format!("'{value}") } else { value.to_string() };
    if safe.contains([delimiter, '"', '\r', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// The claims table for the review pack: one row per claim and reference. `delimiter` is `,` or a tab.
/// Slides, rows and columns count from 1.
pub fn claims_table(anchors: &[Anchor], ordered: &[Reference], style: Style, delimiter: char) -> String {
    const HEADERS: [&str; 11] = [
        "Slide",
        "Claim ID",
        "Shape/Cell",
        "Claim Snippet",
        "Rendered Superscript",
        "Ref #",
        "Formatted Reference",
        "Veeva Claim ID",
        "Source Locator",
        "PMID/DOI/NCT",
        "Data Cut Date",
    ];
    let mut by_id: HashMap<&str, (&Reference, u32)> = HashMap::new();
    for (i, r) in ordered.iter().enumerate() {
        by_id.entry(&r.id).or_insert((r, r.number.filter(|&n| n > 0).unwrap_or(i as u32 + 1)));
    }
    let line = |row: &[&str]| row.iter().map(|v| field(v, delimiter)).collect::<Vec<_>>().join(&delimiter.to_string());
    let mut lines = vec![line(&HEADERS)];
    for a in anchors {
        let slide = (a.slide_index + 1).to_string();
        let shape = if a.shape_name.is_empty() { a.shape_id.to_string() } else { a.shape_name.clone() };
        let place = match a.table_cell {
            Some(c) => format!("{shape} [R{}C{}]", c.row + 1, c.col + 1),
            None => shape,
        };
        let rendered = if a.last_rendered.is_empty() {
            let numbers: Vec<u32> = a.ref_ids.iter().filter_map(|id| Some(by_id.get(id.as_str())?.1)).collect();
            collapse(&numbers)
        } else {
            a.last_rendered.clone()
        };
        let start = [&slide, &a.claim_id, &place, &a.claim_text_snippet, &rendered].map(String::as_str);
        let row = |rest: [&str; 6]| line(&[&start[..], &rest[..]].concat());
        if a.ref_ids.is_empty() {
            lines.push(row([""; 6]));
        }
        for id in &a.ref_ids {
            let Some(&(r, number)) = by_id.get(id.as_str()) else {
                lines.push(row(["", &format!("[MISSING REF: {id}]"), "", "", "", ""]));
                continue;
            };
            let ids: Vec<String> = [("PMID: ", &r.pmid), ("DOI: ", &r.doi), ("", &r.nct_id)]
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(label, v)| format!("{label}{}", v.trim()))
                .collect();
            lines.push(row([
                &number.to_string(),
                &format_reference(r, number, style),
                &r.veeva_claim_id,
                a.pages.get(id).unwrap_or(&r.locator),
                &ids.join("; "),
                &r.data_cut_date,
            ]));
        }
    }
    lines.join("\r\n")
}

/// `2` or `1–3`, with spaces around the dash where `spaced`.
fn range(s: &str, i: usize, spaced: bool) -> Option<usize> {
    let end = text::digits(s, i);
    if end == i {
        return None;
    }
    let gap = |at| if spaced { ws(s, at) } else { at };
    let dash = gap(end);
    match char_at(s, dash) {
        Some(c @ ('-' | '–')) => {
            let second = gap(dash + c.len_utf8());
            let last = text::digits(s, second);
            Some(if last > second { last } else { end })
        }
        _ => Some(end),
    }
}

pub(super) fn list(s: &str, i: usize, spaced: bool) -> Option<usize> {
    let gap = |at| if spaced { ws(s, at) } else { at };
    let mut end = range(s, gap(i), spaced)?;
    loop {
        let comma = gap(end);
        let Some(next) = s[comma..].starts_with(',').then(|| range(s, gap(comma + 1), spaced)).flatten() else {
            return Some(if spaced { ws(s, end) } else { end });
        };
        end = next;
    }
}

/// The new form of a list such as `1-3,5`. `None` if any part of it is no number, so that nothing gets lost.
fn remapped(list: &str, remap: &BTreeMap<u32, u32>) -> Option<String> {
    let number = |s: &str| s.trim().parse::<u32>().ok().filter(|&n| n > 0);
    let new = |n: u32| *remap.get(&n).unwrap_or(&n);
    let mut numbers = Vec::new();
    for part in list.split(',') {
        match part.split_once(['-', '–']) {
            Some((from, to)) => {
                let (from, to) = (number(from)?, number(to)?);
                if to < from || to - from > 200 {
                    return None;
                }
                numbers.extend((from..=to).map(new));
            }
            None => numbers.push(new(number(part)?)),
        }
    }
    Some(collapse(&numbers))
}

fn superscript_run(s: &str, i: usize) -> Option<usize> {
    let mut end = text::run(s, i, usize::MAX, text::is_superscript);
    if end == i {
        return None;
    }
    loop {
        let Some(mark @ (',' | '–')) = char_at(s, end) else { return Some(end) };
        let from = end + mark.len_utf8();
        let next = text::run(s, from, usize::MAX, text::is_superscript);
        if next == from {
            return Some(end);
        }
        end = next;
    }
}

/// The marker that starts at `i`, renumbered: `[1,2]`, `^1`, `^{1,3}` or `¹–³`, and where it ends.
fn marker(s: &str, i: usize, remap: &BTreeMap<u32, u32>) -> Option<(usize, String)> {
    let rest = &s[i..];
    for (open, close) in [("[", ']'), ("^{", '}')] {
        if rest.starts_with(open) {
            let inner = i + open.len();
            let end = list(s, inner, true).filter(|&e| s[e..].starts_with(close))?;
            return Some((end + 1, format!("{open}{}{close}", remapped(&s[inner..end], remap)?)));
        }
    }
    if rest.starts_with('^') {
        let end = list(s, i + 1, false)?;
        return Some((end, format!("^{}", remapped(&s[i + 1..end], remap)?)));
    }
    let end = superscript_run(s, i)?;
    if text::is_exponent(s, i) {
        return Some((end, s[i..end].to_string()));
    }
    let digit = |c| text::SUPERSCRIPTS.iter().position(|&d| d == c);
    let plain: String =
        s[i..end].chars().map(|c| digit(c).map_or(c, |d| char::from(b'0' + d as u8))).collect();
    let raised = remapped(&plain, remap)?
        .chars()
        .map(|c| c.to_digit(10).map_or(c, |d| text::SUPERSCRIPTS[d as usize]))
        .collect();
    Some((end, raised))
}

/// Renumbers the citation marks in a plain text such as speaker notes, all in one pass so that swaps work.
pub fn renumber_markers(text: &str, remap: &BTreeMap<u32, u32>) -> String {
    if remap.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(c) = char_at(text, i) {
        match marker(text, i, remap) {
            Some((end, new)) => {
                out += &new;
                i = end;
            }
            None => {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::Value;

    pub(in crate::mlr) fn golden() -> Value {
        serde_json::from_str(include_str!("../../../../testdata/golden/mlr.json")).unwrap()
    }

    pub(in crate::mlr) fn from<T: serde::de::DeserializeOwned>(v: &Value) -> T {
        serde_json::from_value(v.clone()).unwrap()
    }

    /// The old test data names shapes with text; here they have PowerPoint's numbers and a name.
    pub(in crate::mlr) fn anchors(v: &Value, ids: &mut Vec<String>) -> Vec<Anchor> {
        let mut list = v.as_array().unwrap().clone();
        for a in &mut list {
            let name = a["shapeId"].as_str().unwrap().to_string();
            a["shapeId"] = id_of(&name, ids).into();
            a["shapeName"] = name.into();
        }
        from(&Value::Array(list))
    }

    pub(in crate::mlr) fn id_of(name: &str, ids: &mut Vec<String>) -> u32 {
        let at = ids.iter().position(|n| n == name).unwrap_or_else(|| {
            ids.push(name.to_string());
            ids.len() - 1
        });
        at as u32 + 1
    }

    #[test]
    fn a_reference_without_a_year_prints_no_zero() {
        let line = Reference { title: "Data on file, example only".into(), ..Default::default() };
        assert_eq!(format_reference(&line, 1, Style::Ama), "1. Data on file, example only.");
    }

    /// Where `find_marks` sees the citations `(id, mark, stored place, claim)` in a text whose raised pieces are in `{}`.
    fn marks(text: &str, stored: &[(&str, &str, u32, &str)]) -> Vec<(String, Option<u32>)> {
        let (mut plain, mut raised) = (String::new(), Vec::new());
        for (i, part) in text.split(['{', '}']).enumerate() {
            if i % 2 == 1 {
                raised.push((units(&plain) as u32 + 1, part.to_string()));
            }
            plain += part;
        }
        let anchor = |&(id, mark, at, claim): &(&str, &str, u32, &str)| Anchor {
            ref_ids: vec![id.into()],
            last_rendered: mark.into(),
            char_start: Some(at),
            claim_text_snippet: claim.into(),
            ..Default::default()
        };
        let found = find_marks(&plain, &raised, stored.iter().map(anchor).collect());
        found.into_iter().map(|a| (a.ref_ids[0].clone(), a.char_start.filter(|_| a.char_length.is_some()))).collect()
    }

    fn at(id: &str, place: impl Into<Option<u32>>) -> (String, Option<u32>) {
        (id.into(), place.into())
    }

    #[test]
    fn marks_are_found_where_they_stand_after_typing_in_front_of_them() {
        assert_eq!(marks("alpha{1} beta{2}", &[("a", "1", 25, ""), ("b", "2", 31, "")]), [at("a", 6), at("b", 12)]);
        // The same number twice: in the order they were stored, whatever the order of the list.
        assert_eq!(marks("New words, alpha{1} beta{1}", &[("b", "1", 12, ""), ("a", "1", 6, "")]), [at("a", 17), at("b", 23)]);
        // An emoji takes two places. A space or line end behind a mark is raised with it.
        assert_eq!(marks("😀 alpha{1 } beta{2\r}next", &[("a", "1", 6, ""), ("b", "2", 12, "")]), [at("a", 9), at("b", 16)]);
        // Whole sentences changed places.
        assert_eq!(marks("beta{2} alpha{1}", &[("a", "1", 6, ""), ("b", "2", 12, "")]), [at("b", 5), at("a", 12)]);
    }

    #[test]
    fn a_deleted_mark_is_not_found_in_other_digits() {
        assert_eq!(marks("Phase 1 trial", &[("a", "1", 14, "")]), []);
        assert_eq!(marks("Phase 1 trial{12}", &[("a", "1", 8, ""), ("b", "12", 14, "")]), [at("b", 14)]);
        assert_eq!(marks("beta{1}", &[("a", "1", 6, "alpha"), ("b", "1", 12, "beta")]), [at("b", 5)]);
    }

    #[test]
    fn a_mark_that_could_be_another_ones_stays_but_has_no_place() {
        // Two that look alike, one of ours, and nothing says which.
        assert_eq!(marks("so alpha{2} beta{2}", &[("a", "2", 6, "")]), [at("a", None)]);
        assert_eq!(marks("so alpha{2} beta{2}", &[("a", "2", 6, "beta")]), [at("a", 15)]);
        assert_eq!(marks("alpha{2} beta{2}", &[("a", "2", 6, "")]), [at("a", 6)]);
        // Typed together with something else.
        assert_eq!(marks("alpha{1†}", &[("a", "1", 6, "")]), [at("a", None)]);
        assert_eq!(marks("per m{21}", &[("a", "1", 7, "")]), [at("a", None)]);
        assert_eq!(marks("5 mg/m{2} given", &[("a", "2", 14, "")]), [at("a", None)]);
        // A citation behind a unit is one, when its words or its place say so.
        assert_eq!(marks("tumor of 3 cm{2}", &[("a", "2", 14, "")]), [at("a", 14)]);
        assert_eq!(marks("a tumor of 3 cm{2}", &[("a", "2", 14, "tumor of 3 cm")]), [at("a", 16)]);
    }

    #[test]
    fn a_page_stays_with_its_number_and_out_of_a_run() {
        assert_eq!(shown(&[(1, "44"), (2, ""), (3, ""), (4, "")]), "1(p44),2–4");
        assert_eq!(shown(&[(3, ""), (2, "3-5"), (1, "")]), "1,2(pp3–5),3");
        assert_eq!(shown(&[(1, ""), (1, "Table 2"), (2, " ")]), "1(Table 2),2");
    }

    #[test]
    fn the_claims_table_names_the_page_that_was_cited() {
        let refs = [Reference { id: "r".into(), locator: "whole".into(), ..Default::default() }];
        let anchor = Anchor { ref_ids: vec!["r".into()], pages: [("r".to_string(), "44".to_string())].into(), ..Default::default() };
        let table = claims_table(&[anchor], &refs, Style::Ama, ',');
        assert!(table.contains(",44,") && !table.contains("whole"), "{table}");
    }

    #[test]
    fn golden_ranges_and_entries() {
        for case in golden()["collapseCitationNumbers"].as_array().unwrap() {
            // Negative numbers and fractions cannot be given at all.
            let numbers: Vec<u32> =
                case["input"].as_array().unwrap().iter().filter_map(|n| n.as_u64().map(|n| n as u32)).collect();
            assert_eq!(collapse(&numbers), case["output"].as_str().unwrap());
        }
        for case in golden()["formatReference"].as_array().unwrap() {
            let number = case["number"].as_u64().unwrap() as u32;
            let got = format_reference(&from(&case["ref"]), number, from(&case["style"]));
            assert_eq!(got, case["output"].as_str().unwrap());
        }
    }

    #[test]
    fn golden_numbering_and_claims_table() {
        let case = &golden()["renumberDeckCitations"];
        let mut ids = Vec::new();
        let references: Vec<Reference> = from(&case["references"]);
        let got = renumber(&references, &anchors(&case["anchors"], &mut ids), from(&case["style"]));
        let want = &case["output"];
        assert_eq!(got.ordered, from::<Vec<Reference>>(&want["orderedRefs"]));
        assert_eq!(got.anchors, anchors(&want["updatedAnchors"], &mut ids));
        assert_eq!(got.number_of, from(&want["idToNumberMap"]));
        assert_eq!(got.remap, from(&want["numberRemap"]));
        assert_eq!(got.orphans, from::<Vec<String>>(&want["orphanRefIds"]));
        assert_eq!(got.missing, from::<Vec<String>>(&want["missingRefIds"]));
        assert_eq!(got.per_slide, from(&want["perSlideFootnotes"]));
        assert_eq!(got.bibliography, from::<Vec<String>>(&want["masterBibliography"]));

        let table = &golden()["exportClaimsToCsv"];
        let csv = claims_table(&got.anchors, &got.ordered, from(&table["style"]), ',');
        assert_eq!(csv, table["output"].as_str().unwrap());
    }

    /// The old version put the shape ids in ABC order, so "s10" came before "s2" whatever the slide showed.
    #[test]
    fn shapes_count_in_the_order_the_host_lists_them() {
        let reference = |id: &str| Reference { id: id.into(), ..Default::default() };
        let anchor = |shape_id, id: &str, start| Anchor {
            shape_id,
            ref_ids: vec![id.into()],
            char_start: Some(start),
            ..Default::default()
        };
        let refs = [reference("a"), reference("b"), reference("c")];
        let got = renumber(&refs, &[anchor(10, "b", 9), anchor(2, "c", 0), anchor(10, "a", 1)], Style::Ama);
        let order: Vec<&str> = got.ordered.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(order, ["a", "b", "c"]);
    }

    #[test]
    fn a_cell_that_a_spreadsheet_would_run_is_harmless() {
        for bad in ["=1+1", "+SUM(A1)", "-2", "@cmd", "\t=1", "\r=1", "\n=1", "  =1", "＝1"] {
            assert!(field(bad, ',').trim_start_matches('"').starts_with('\''), "{bad:?}");
        }
        assert_eq!(field("a\tb", '\t'), "\"a\tb\"");
        assert_eq!(field("a,b", '\t'), "a,b");
        let claim = Anchor { claim_text_snippet: "=HYPERLINK(\"x\")".into(), ..Default::default() };
        assert!(claims_table(&[claim], &[], Style::Ama, '\t').contains("\"'=HYPERLINK(\"\"x\"\")\""));
    }

    #[test]
    fn golden_marks_in_notes() {
        for case in golden()["renumberPlainTextSuperscripts"].as_array().unwrap() {
            let got = renumber_markers(case["text"].as_str().unwrap(), &from(&case["remap"]));
            assert_eq!(got, case["output"].as_str().unwrap());
        }
    }

    #[test]
    fn marks_in_notes_lose_nothing() {
        let swap = BTreeMap::from([(1, 2), (2, 1), (3, 4)]);
        // The old version renumbered the raised 2 of a unit and the power of ten as if they were citations.
        assert_eq!(renumber_markers("32 kg/m², 10³/µL, cm³ per m²¹", &swap), "32 kg/m², 10³/µL, cm³ per m²¹");
        assert_eq!(renumber_markers("seen in 2025¹", &swap), "seen in 2025²");
        // It also dropped the part of a list that it could not read.
        assert_eq!(renumber_markers("[1,5-3] and [1-900]", &swap), "[1,5-3] and [1-900]");
        assert_eq!(renumber_markers("[ 1 , 3 ] [x] [1", &swap), "[2,4] [x] [1");
    }

    #[test]
    fn find_marks_handles_zero_based_raised_offset_without_underflow() {
        let anchor = Anchor {
            ref_ids: vec!["a".into()],
            last_rendered: "2".into(),
            ..Default::default()
        };
        let found = find_marks("2", &[(0, "2".into())], vec![anchor]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].char_start, Some(0));
    }
}
