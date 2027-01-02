use cc_ooxml::persistence::{decode_payload_chunks, SlideContainerPackage};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::ops::Range;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizeOptions {
    #[serde(default)]
    pub comments: bool,
    #[serde(default)]
    pub notes: bool,
    #[serde(default)]
    pub animations: bool,
    #[serde(default)]
    pub transitions: bool,
    #[serde(default)]
    pub metadata_pii: bool,
    #[serde(default)]
    pub stickies: bool,
    #[serde(default)]
    pub guides: bool,
    #[serde(default)]
    pub data_links: bool,
    /// Only the links to files. Part of `data_links`.
    #[serde(default)]
    pub file_links: bool,
    #[serde(default)]
    pub hidden_slides: bool,
    #[serde(default)]
    pub chart_data: bool,
    /// What we wrote down about icons from outside: set, name, license and date.
    #[serde(default)]
    pub icon_notes: bool,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self {
            comments: true,
            notes: true,
            animations: true,
            transitions: true,
            metadata_pii: true,
            stickies: true,
            guides: true,
            data_links: true,
            file_links: false,
            hidden_slides: true,
            chart_data: true,
            icon_notes: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizeReport {
    pub comments_removed: usize,
    pub notes_removed: usize,
    pub animations_removed: usize,
    pub transitions_removed: usize,
    pub metadata_scrubbed: usize,
    pub stickies_removed: usize,
    pub guides_removed: usize,
    pub data_links_removed: usize,
    pub hidden_slides_removed: usize,
    pub chart_data_removed: usize,
    pub icon_notes_removed: usize,
}

pub fn assert_safe_entry_path(name: &str) -> Result<(), String> {
    if name.starts_with('/') || name.starts_with('\\') || name.contains("..") || name.contains('\\') {
        return Err(format!("Unsafe zip entry path rejected: {name}"));
    }
    Ok(())
}

pub fn assert_no_xxe(xml: &str) -> Result<(), String> {
    let upper = xml.to_ascii_uppercase();
    if upper.contains("<!DOCTYPE") || upper.contains("<!ENTITY") {
        return Err("XML DOCTYPE/ENTITY declaration rejected for safety".to_string());
    }
    Ok(())
}

/// End of the start tag that opens at `start`, just past its `>`.
fn tag_end(xml: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (i, b) in xml.bytes().enumerate().skip(start) {
        match quote {
            Some(q) if b == q => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn tag_name(tag: &str) -> &str {
    let tag = tag.trim_start_matches('<');
    &tag[..tag.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(tag.len())]
}

/// Attributes of the start tag at the front of `xml`: name, value as written, and where ` name="value"` is.
fn attrs(xml: &str) -> Vec<(&str, &str, Range<usize>)> {
    let tag = &xml[..tag_end(xml, 0).unwrap_or(xml.len())];
    let mut found = Vec::new();
    let mut at = 1 + tag_name(tag).len();
    // An element that is not there comes as nothing at all.
    while let Some(eq) = tag.get(at..).and_then(|rest| rest.find('=')).map(|i| at + i) {
        let value = tag[eq + 1..].trim_start();
        let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let from = tag.len() - value.len() + 1;
        let Some(to) = tag[from..].find(quote).map(|i| from + i) else { break };
        found.push((tag[at..eq].trim(), &tag[from..to], at..to + 1));
        at = to + 1;
    }
    found
}

pub fn attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    attrs(xml).into_iter().find(|a| a.0 == name).map(|a| a.1)
}

/// Every element of this exact name, nested ones included, in the order they open.
pub fn elements(xml: &str, name: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut open = Vec::new();
    for (at, _) in xml.match_indices('<') {
        let closing = xml[at + 1..].starts_with('/');
        let from = at + 1 + usize::from(closing);
        let whole = |rest: &str| rest.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>');
        if !xml[from..].strip_prefix(name).is_some_and(whole) {
            continue;
        }
        let Some(end) = tag_end(xml, at) else { break };
        if closing {
            if let Some(i) = open.pop() {
                let element: &mut Range<usize> = &mut found[i];
                element.end = end;
            }
        } else {
            if !xml[..end].ends_with("/>") {
                open.push(found.len());
            }
            found.push(at..end);
        }
    }
    found
}

/// Cuts these ranges, given in order; one inside another counts once.
fn cut(xml: &str, ranges: impl IntoIterator<Item = Range<usize>>) -> (String, usize) {
    let (mut out, mut at, mut count) = (String::new(), 0, 0);
    for range in ranges {
        if range.start >= at {
            out.push_str(&xml[at..range.start]);
            at = range.end;
            count += 1;
        }
    }
    out.push_str(&xml[at..]);
    (out, count)
}

fn remove_where(xml: &str, name: &str, unwanted: impl Fn(&str) -> bool) -> (String, usize) {
    cut(xml, elements(xml, name).into_iter().filter(|r| unwanted(&xml[r.clone()])))
}

fn remove_all(xml: &str, name: &str) -> (String, usize) {
    remove_where(xml, name, |_| true)
}

/// Whether there is anything between the start and end tag.
fn has_content(element: &str) -> bool {
    tag_end(element, 0).is_some_and(|end| element[end..].rfind("</").is_some_and(|i| !element[end..end + i].trim().is_empty()))
}

fn enclosing(xml: &str, name: &str, at: usize) -> Option<Range<usize>> {
    elements(xml, name).into_iter().rfind(|r| r.start < at && at < r.end)
}

/// A linked object leaves its preview picture behind, under the id and name of the frame.
fn picture_of(frame: &str) -> String {
    let Some(picture) = elements(frame, "p:pic").pop() else { return String::new() };
    let mut picture = frame[picture].to_string();
    let Some(frame_props) = elements(frame, "p:cNvPr").first().map(|r| &frame[r.clone()]) else { return picture };
    // A hidden object shows nothing, so no picture stands in for it.
    if matches!(attr(frame_props, "hidden"), Some("1" | "true")) {
        return String::new();
    }
    for key in ["id", "name"] {
        let Some(value) = attr(frame_props, key) else { continue };
        let Some(props) = elements(&picture, "p:cNvPr").first().cloned() else { break };
        if let Some((_, _, span)) = attrs(&picture[props.start..]).into_iter().find(|a| a.0 == key) {
            let value = value.replace('"', "&quot;");
            picture.replace_range(props.start + span.start..props.start + span.end, &format!(" {key}=\"{value}\""));
        }
    }
    picture
}

/// Takes out of a part whatever points to one of these removed relationships.
fn remove_references(mut xml: String, ids: &[String]) -> String {
    let mut from = 0;
    while let Some(start) = xml[from..].find('<').map(|i| from + i) {
        from = start + 1;
        if xml[from..].starts_with(['/', '?', '!']) {
            continue;
        }
        let Some(end) = tag_end(&xml, start) else { break };
        let spans: Vec<Range<usize>> = attrs(&xml[start..end])
            .into_iter()
            .filter(|(name, value, _)| {
                matches!(*name, "r:id" | "r:link" | "r:embed" | "r:pict") && ids.iter().any(|id| id == value)
            })
            .map(|a| a.2)
            .collect();
        if spans.is_empty() {
            continue;
        }
        let name = tag_name(&xml[start..end]).to_string();
        if name == "a:blip" {
            for span in spans.into_iter().rev() {
                xml.replace_range(start + span.start..start + span.end, "");
            }
            continue;
        }
        let element = elements(&xml[start..], &name).first().map_or(start..end, |r| start..start + r.end);
        let (range, instead) = match name.as_str() {
            "p188:commentRel" => (enclosing(&xml, "p:ext", start).unwrap_or(element), String::new()),
            "p:oleObj" => match enclosing(&xml, "p:graphicFrame", start) {
                Some(frame) => (frame.clone(), picture_of(&xml[frame])),
                None => (element, String::new()),
            },
            _ => (element, String::new()),
        };
        from = range.start;
        xml.replace_range(range, &instead);
    }
    remove_where(&xml, "p:ext", |ext| !has_content(ext)).0
}

/// The zip entries in their order, `[Content_Types].xml` first.
type Parts = Vec<(String, Vec<u8>)>;

fn is_xml(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".xml") || lower.ends_with(".rels")
}

const MAX_ZIP_ENTRIES: usize = 8_192;
const MAX_LOAD_BYTES: u64 = 2 << 30;
const MAX_EMBED_DEPTH: usize = 4;

fn decode_utf16_xml(data: &[u8]) -> Option<String> {
    let (le, rest) = if let Some(rest) = data.strip_prefix(&[0xFF, 0xFE]) {
        (true, rest)
    } else if let Some(rest) = data.strip_prefix(&[0xFE, 0xFF]) {
        (false, rest)
    } else {
        return None;
    };
    if rest.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = rest
        .chunks_exact(2)
        .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
        .collect();
    String::from_utf16(&units).ok()
}

fn load(bytes: &[u8]) -> Result<Parts, String> {
    let mut room = MAX_LOAD_BYTES;
    load_with_budget(bytes, &mut room)
}

fn load_with_budget(bytes: &[u8], room: &mut u64) -> Result<Parts, String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Invalid pptx zip: {e}"))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!("Zip archive exceeds maximum entry count ({MAX_ZIP_ENTRIES})"));
    }
    let mut parts = Parts::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| format!("Zip read error: {e}"))?;
        let name = file.name().map_err(|e| format!("Zip read error: {e}"))?.into_owned();
        assert_safe_entry_path(&name)?;
        if file.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        file.by_ref()
            .take(room.saturating_add(1))
            .read_to_end(&mut data)
            .map_err(|e| format!("Read error for {name}: {e}"))?;
        *room = room.checked_sub(data.len() as u64).ok_or("This presentation is too big.")?;
        if is_xml(&name) {
            match std::str::from_utf8(&data) {
                Ok(xml) => assert_no_xxe(xml)?,
                // Other add-ins keep their data there, sometimes as UTF-16; decode to verify no XXE.
                Err(_) if name.starts_with("customXml/") && !name.ends_with(".rels") => {
                    let xml = decode_utf16_xml(&data).ok_or_else(|| format!("Invalid UTF-8/UTF-16 in {name}"))?;
                    assert_no_xxe(&xml)?;
                }
                Err(e) => return Err(format!("Invalid UTF-8 in {name}: {e}")),
            }
        }
        parts.push((name, data));
    }
    parts.sort_by_key(|p| p.0 != "[Content_Types].xml");
    if !parts.iter().any(|p| p.0 == "_rels/.rels") {
        return Err("Not a pptx: _rels/.rels is missing".to_string());
    }
    Ok(parts)
}

fn save(parts: &Parts) -> Result<Vec<u8>, String> {
    const PACKED: [&str; 10] = ["png", "jpg", "jpeg", "gif", "mp4", "m4v", "mov", "mp3", "m4a", "wmv"];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        let extension = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
        let method = if PACKED.contains(&extension.as_str()) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        writer
            .start_file(name, SimpleFileOptions::default().compression_method(method))
            .map_err(|e| format!("Zip write error for {name}: {e}"))?;
        writer.write_all(data).map_err(|e| format!("Zip write body error for {name}: {e}"))?;
    }
    Ok(writer.finish().map_err(|e| format!("Zip finalize error: {e}"))?.into_inner())
}

/// An XML part as text; empty if there is no such part.
fn text<'a>(parts: &'a Parts, name: &str) -> &'a str {
    parts.iter().find(|p| p.0 == name).and_then(|p| std::str::from_utf8(&p.1).ok()).unwrap_or_default()
}

fn edit(parts: &mut Parts, name: &str, change: impl FnOnce(String) -> String) {
    if let Some(part) = parts.iter_mut().find(|p| p.0 == name) {
        if let Ok(xml) = std::str::from_utf8(&part.1) {
            part.1 = change(xml.to_string()).into_bytes();
        }
    }
}

fn names(parts: &Parts, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    parts.iter().map(|p| p.0.clone()).filter(|n| wanted(n)).collect()
}

fn rels_of(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').map_or(("", part), |(dir, file)| (dir, file));
    let slash = if dir.is_empty() { "" } else { "/" };
    format!("{dir}{slash}_rels/{file}.rels")
}

/// The part that a `.rels` part belongs to; empty for the package itself.
fn source_of(rels: &str) -> String {
    let (dir, file) = rels.rsplit_once("_rels/").unwrap_or(("", rels));
    format!("{dir}{}", file.trim_end_matches(".rels"))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn resolve(source: &str, target: &str) -> String {
    let target = percent_decode(&target.split('#').next().unwrap_or_default().replace("&amp;", "&"));
    if target.is_empty() {
        return source.to_string();
    }
    let dir = if target.starts_with('/') { "" } else { source.rsplit_once('/').map_or("", |s| s.0) };
    let mut path: Vec<&str> = Vec::new();
    for step in dir.split('/').chain(target.split('/')) {
        match step {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            step => path.push(step),
        }
    }
    path.join("/")
}

struct Relationship<'a> {
    at: Range<usize>,
    id: &'a str,
    kind: &'a str,
    target: &'a str,
    external: bool,
}

fn relationships(xml: &str) -> Vec<Relationship<'_>> {
    elements(xml, "Relationship")
        .into_iter()
        .map(|at| {
            let get = |name| attr(&xml[at.start..], name).unwrap_or_default();
            let (id, kind, target) = (get("Id"), get("Type"), get("Target"));
            let external = get("TargetMode") == "External";
            Relationship { at, id, kind, target, external }
        })
        .collect()
}

/// Removes the relationships that `unwanted(source part, relationship)` picks, and what points to them.
fn drop_relationships(parts: &mut Parts, unwanted: impl Fn(&str, &Relationship) -> bool) -> usize {
    let mut count = 0;
    for rels in names(parts, |n| n.ends_with(".rels")) {
        let source = source_of(&rels);
        let xml = text(parts, &rels);
        let dropped: Vec<Relationship> = relationships(xml).into_iter().filter(|r| unwanted(&source, r)).collect();
        if dropped.is_empty() {
            continue;
        }
        count += dropped.len();
        let ids: Vec<String> = dropped.iter().map(|r| r.id.to_string()).collect();
        let rest = cut(xml, dropped.into_iter().map(|r| r.at)).0;
        edit(parts, &rels, |_| rest);
        if is_xml(&source) {
            edit(parts, &source, |xml| remove_references(xml, &ids));
        }
    }
    count
}

/// Keeps what can be reached from the package relationships, and the content types of that.
fn prune(parts: &mut Parts) {
    let mut kept: HashSet<String> = ["[Content_Types].xml", "_rels/.rels"].map(String::from).into();
    let mut todo = vec![String::new()];
    while let Some(source) = todo.pop() {
        for relationship in relationships(text(parts, &rels_of(&source))) {
            if relationship.external {
                continue;
            }
            let target = resolve(&source, relationship.target);
            let found = parts
                .iter()
                .find(|p| p.0 == target)
                .or_else(|| parts.iter().find(|p| p.0.eq_ignore_ascii_case(&target)));
            if let Some((name, _)) = found {
                if kept.insert(name.clone()) {
                    kept.insert(rels_of(name));
                    todo.push(name.clone());
                }
            }
        }
    }
    parts.retain(|p| kept.contains(&p.0));
    let present: HashSet<String> = parts.iter().map(|p| p.0.to_ascii_lowercase()).collect();
    edit(parts, "[Content_Types].xml", |xml| {
        remove_where(&xml, "Override", |o| {
            let part = percent_decode(attr(o, "PartName").unwrap_or_default()).trim_start_matches('/').to_ascii_lowercase();
            !present.contains(&part)
        })
        .0
    });
}

const PRESENTATION: &str = "ppt/presentation.xml";

/// The slides in the order PowerPoint shows them: id in the presentation and part name.
fn slides(parts: &Parts) -> Vec<(String, String)> {
    let presentation = text(parts, PRESENTATION);
    let rels = relationships(text(parts, "ppt/_rels/presentation.xml.rels"));
    elements(presentation, "p:sldId")
        .into_iter()
        .filter_map(|r| {
            let slide = &presentation[r];
            let relationship = rels.iter().find(|rel| Some(rel.id) == attr(slide, "r:id"))?;
            Some((attr(slide, "id")?.to_string(), resolve(PRESENTATION, relationship.target)))
        })
        .collect()
}

/// Takes out the zooms (tiles with the picture of a slide) that lead to one of these slides or sections.
fn remove_zooms(parts: &mut Parts, gone: &[String]) {
    const ZOOMS: [(&str, &str); 3] = [("pslz:sldZmObj", "sldId"), ("psez:sectionZmObj", "sectionId"), ("psuz:summaryZmObj", "sectionId")];
    let is_gone = |block: &str| {
        let leads_away = |(name, key): &(&str, &str)| {
            elements(block, name).into_iter().any(|r| attr(&block[r], key).is_some_and(|id| gone.iter().any(|g| g == id)))
        };
        ZOOMS.iter().any(leads_away)
    };
    for name in names(parts, |n| n.starts_with("ppt/slides/") && n.ends_with(".xml")) {
        let (xml, count) = remove_where(text(parts, &name), "mc:AlternateContent", is_gone);
        if count == 0 {
            continue;
        }
        drop_relationships(parts, |source, r| {
            let is_used = [format!("\"{}\"", r.id), format!("'{}'", r.id)].iter().any(|id| xml.contains(id));
            source == name && r.kind.ends_with("/image") && !is_used
        });
        edit(parts, &name, |_| xml.clone());
    }
}

/// Removes these slides and everything that only they used.
fn remove_slides(parts: &mut Parts, removed: &[(String, String)]) {
    // The thumbnail is a picture of a slide, maybe of one that goes.
    drop_relationships(parts, |source, r| source.is_empty() && r.kind.ends_with("/thumbnail"));
    if !removed.is_empty() {
        let gone = |id: &str| removed.iter().any(|s| s.0 == id);
        let presentation = text(parts, PRESENTATION);
        let sections = elements(presentation, "p14:section").into_iter().map(|r| &presentation[r]);
        // The tile of a section shows one of its slides.
        let sections = sections.filter(|s| elements(s, "p14:sldId").into_iter().any(|r| gone(attr(&s[r], "id").unwrap_or_default())));
        let sections = sections.filter_map(|s| Some(attr(s, "id")?.to_string()));
        let targets: Vec<String> = removed.iter().map(|s| s.0.clone()).chain(sections).collect();
        remove_zooms(parts, &targets);
        edit(parts, PRESENTATION, |xml| {
            let listed = |section: &str| -> Vec<bool> {
                elements(section, "p14:sldId").into_iter().map(|r| gone(attr(&section[r], "id").unwrap_or_default())).collect()
            };
            // A section left empty by this goes too, as its name tells what was in it.
            let xml = remove_where(&xml, "p14:section", |s| !listed(s).is_empty() && listed(s).iter().all(|g| *g)).0;
            let xml = remove_where(&xml, "p14:sldId", |s| gone(attr(s, "id").unwrap_or_default())).0;
            remove_where(&xml, "p:ext", |e| {
                !elements(e, "p14:sectionLst").is_empty() && elements(e, "p14:section").is_empty()
            })
            .0
        });
        drop_relationships(parts, |source, r| {
            !r.external && removed.iter().any(|s| s.1.eq_ignore_ascii_case(&resolve(source, r.target)))
        });
        edit(parts, PRESENTATION, |xml| {
            let xml = remove_where(&xml, "p:custShow", |show| elements(show, "p:sld").is_empty()).0;
            remove_where(&xml, "p:custShowLst", |list| elements(list, "p:custShow").is_empty()).0
        });
        edit(parts, "docProps/app.xml", |xml| {
            ["HeadingPairs", "TitlesOfParts", "Slides", "Notes", "HiddenSlides", "Words", "Paragraphs", "MMClips", "HLinks"]
                .into_iter()
                .fold(xml, |xml, name| remove_all(&xml, name).0)
        });
    }
    prune(parts);
}

/// Keeps only these slides, numbered from 1 as in PowerPoint. Only the links of charts to Excel are stripped from them.
/// Agendas and text fields become plain text: they would follow the smaller deck and lose the chapters that are not in it.
pub fn subset_pptx_bytes(bytes: &[u8], keep: &[usize]) -> Result<Vec<u8>, String> {
    let mut parts = load(bytes)?;
    let all = slides(&parts);
    let removed: Vec<_> = all.iter().enumerate().filter(|(i, _)| !keep.contains(&(i + 1))).map(|(_, s)| s.clone()).collect();
    if removed.len() == all.len() {
        return Err("None of these slides is in the presentation".to_string());
    }
    remove_slides(&mut parts, &removed);
    forget_spares(&mut parts);
    // The path of a linked workbook names people and clients, and the slides are for somebody else.
    // Nor is what the team chose to ignore in a review.
    remove_tags(&mut parts, |name, _| name == "CC_SOURCE" || REVIEW_TAGS.contains(&name) || !removed.is_empty() && matches!(name, "CC_FIELD" | "CC_CHAPTER" | "CC_SLIDE_LIST"));
    save(&parts)
}

/// Takes out the second copy of the labels (see `cc_ooxml::spare`): it repeats the numbers of charts, the paths of linked
/// files and the settings of the deck.
fn forget_spares(parts: &mut Parts) {
    // The mark of a deck or shape that has copies: without it, the next edit of the new file writes them all again.
    remove_tags(parts, |name, _| name == "CC_SPARE");
    for name in names(parts, |n| n.starts_with("ppt/") && n.ends_with(".xml")) {
        edit(parts, &name, |mut xml| {
            // From the end, so that the places before stay right.
            for element in elements(&xml, "p:cNvPr").into_iter().rev() {
                let descr = attrs(&xml[element.start..]).into_iter().find(|a| a.0 == "descr" && a.1.starts_with(cc_ooxml::spare::MARK));
                if let Some((.., at)) = descr {
                    xml.replace_range(element.start + at.start..element.start + at.end, "");
                }
            }
            xml
        });
    }
}

/// Takes the tags out that `unwanted(name, value)` picks, and counts them.
fn remove_tags(parts: &mut Parts, unwanted: impl Fn(&str, &str) -> bool) -> usize {
    let mut count = 0;
    for name in names(parts, |n| n.starts_with("ppt/tags/")) {
        edit(parts, &name, |xml| {
            let is_unwanted = |t: &str| unwanted(attr(t, "name").unwrap_or_default(), attr(t, "val").unwrap_or_default());
            let (xml, removed) = remove_where(&xml, "p:tag", is_unwanted);
            count += removed;
            xml
        });
    }
    count
}

/// A path names people and clients, and nobody else can open it. The web address of a link or a picture works for all.
fn is_file_link(r: &Relationship) -> bool {
    let is_web = ["http://", "https://", "mailto:"].iter().any(|start| r.target.to_ascii_lowercase().starts_with(start));
    let shows = ["/hyperlink", "/image", "/video", "/audio", "/media"].iter().any(|kind| r.kind.ends_with(kind));
    r.external && !(is_web && shows)
}

/// Takes the numbers behind charts out, and all that makes a shape part of one, ours or think-cell's. The style of the
/// deck stays.
/// Counts the places that had some.
fn forget_chart_data(parts: &mut Parts) -> usize {
    const CHART_TAGS: [&str; 9] =
        ["CC_CONTAINER_FORMAT", "CC_ELEMENT_ID", "CC_SHAPE_ID", "CC_SHAPE_ROLE", "CC_SERIES_IDX", "CC_CHART_MODE", "CC_OUTLINE", "CC_SOURCE", "CC_FIGURE"];
    // The workbook of a native chart or of an inserted table, which holds more than what shows. The table leaves its picture.
    let mut count = drop_relationships(parts, |_, r| r.kind.ends_with("/package") || r.kind.ends_with("/oleObject"));
    for name in names(parts, |n| n.starts_with("ppt/tags/")) {
        edit(parts, &name, |xml| {
            if xml.contains("cc_style_json") {
                return xml;
            }
            // The frame of a chart repeats what the slide keeps, and is no place of its own.
            if !xml.contains("\"CC_SHAPE_ROLE\"") {
                count += xml.matches("\"CC_PAYLOAD_CHUNKS\"").count();
            }
            let is_data = |n: &str| n.starts_with("CC_PAYLOAD_") || n.starts_with("THINKCELL") || CHART_TAGS.contains(&n);
            remove_where(&xml, "p:tag", |t| attr(t, "name").is_some_and(is_data)).0
        });
    }
    count
}

/// Changes what one of our tags holds, wherever it is.
fn edit_json(parts: &mut Parts, tag: &str, mut change: impl FnMut(&mut serde_json::Value)) {
    for name in names(parts, |n| n.starts_with("ppt/tags/")) {
        edit(parts, &name, |xml| {
            let found = elements(&xml, "p:tag").into_iter().find(|r| attr(&xml[r.clone()], "name") == Some(tag));
            let Some((at, value)) = found.and_then(|r| Some((r.clone(), attr(&xml[r], "val")?))) else { return xml };
            let plain = [("&quot;", "\""), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
            let json = plain.iter().fold(value.to_string(), |text, (written, c)| text.replace(written, c));
            let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&json) else { return xml };
            change(&mut json);
            let written = plain.iter().rev().fold(json.to_string(), |text, (written, c)| text.replace(c, written));
            let whole = xml[at.clone()].replace(value, &written);
            format!("{}{whole}{}", &xml[..at.start], &xml[at.end..])
        });
    }
}

/// Empties the case code and name in the settings of the deck; the fields that show them become plain text.
fn forget_case(parts: &mut Parts) -> usize {
    let mut count = 0;
    edit_json(parts, "CC_PRES_SETTINGS", |settings| {
        for key in ["case_code", "case_name"] {
            if let Some(entry) = settings.get_mut(key).filter(|v| v.as_str().is_some_and(|s| !s.is_empty())) {
                *entry = "".into();
                count += 1;
            }
        }
    });
    if count > 0 {
        remove_tags(parts, |name, value| name == "CC_FIELD" && matches!(value, "case_code" | "case_name"));
    }
    count
}

/// Takes out the themes that nothing is drawn in: their names are those of other clients. Counts them.
fn forget_themes(parts: &mut Parts) -> usize {
    let mut used = String::new();
    for name in names(parts, |n| n.starts_with("ppt/tags/")) {
        let xml = remove_where(text(parts, &name), "p:tag", |t| attr(t, "name") == Some("CC_THEMES")).0;
        // What a chart is drawn in stands with its numbers.
        let tags = elements(&xml, "p:tag").into_iter().filter_map(|r| Some((attr(&xml[r.clone()], "name")?.into(), attr(&xml[r], "val")?.into())));
        let charts = decode_payload_chunks(&tags.collect::<Vec<_>>()).ok().flatten().and_then(|data| SlideContainerPackage::decode_auto(&data).ok());
        for chart in charts.iter().flat_map(|charts| &charts.model.objects) {
            used += &chart.chart_config.as_ref().map(ToString::to_string).unwrap_or_default();
        }
        used += &xml;
    }
    let mut count = 0;
    edit_json(parts, "CC_THEMES", |themes| {
        if let Some(themes) = themes.as_object_mut() {
            let before = themes.len();
            themes.retain(|id, _| used.contains(id.as_str()));
            count += before - themes.len();
        }
    });
    count
}

fn is_hidden(slide: &str) -> bool {
    elements(slide, "p:sld").first().is_some_and(|r| matches!(attr(&slide[r.clone()], "show"), Some("0" | "false")))
}

/// Removes `p:timing` or `p:transition`, with the alternate-content block PowerPoint may wrap it in.
fn remove_effect(xml: &str, name: &str) -> String {
    let shapes = elements(xml, "p:cSld");
    let wrappers = elements(xml, "mc:AlternateContent").into_iter().filter(|r| {
        let block = &xml[r.clone()];
        !shapes.iter().any(|s| s.contains(&r.start))
            && elements(block, "p:cSld").is_empty()
            && !elements(block, name).is_empty()
    });
    remove_all(&cut(xml, wrappers).0, name).0
}

fn scrub_metadata(parts: &mut Parts, room: &mut u64, depth: usize) -> usize {
    const PERSONAL: [(&str, &[&str]); 2] = [
        ("docProps/core.xml", &[
            "dc:creator", "cp:lastModifiedBy", "dc:description", "dc:subject", "cp:keywords", "cp:category",
            "cp:contentStatus",
        ]),
        ("docProps/app.xml", &["Manager", "Company", "HyperlinkBase"]),
    ];
    let mut count = 0;
    for (part, tags) in PERSONAL {
        edit(parts, part, |xml| {
            tags.iter().fold(xml, |xml, tag| {
                count += elements(&xml, tag).into_iter().filter(|r| has_content(&xml[r.clone()])).count();
                remove_all(&xml, tag).0
            })
        });
    }
    // Cached slide/chart/section titles in app.xml can carry stale names even when no slides are removed.
    edit(parts, "docProps/app.xml", |xml| {
        ["HeadingPairs", "TitlesOfParts"].into_iter().fold(xml, |xml, tag| remove_all(&xml, tag).0)
    });
    edit(parts, "docProps/custom.xml", |xml| {
        // A company's sensitivity label must survive a clean-up.
        let (xml, removed) = remove_where(&xml, "property", |p| {
            let name = attr(p, "name").unwrap_or_default();
            !name.starts_with("MSIP_Label_") || name.ends_with("_Owner")
        });
        count += removed;
        xml
    });
    // Embedded Office files name their author too; one that cannot be read, or has nothing, stays as it is.
    if depth < MAX_EMBED_DEPTH {
        for (name, data) in parts.iter_mut() {
            let lower = name.to_ascii_lowercase();
            if !lower.starts_with("ppt/embeddings/") || ![".xlsx", ".xlsm", ".docx", ".pptx"].iter().any(|e| lower.ends_with(e)) {
                continue;
            }
            let Ok(mut inner) = load_with_budget(data, room) else { continue };
            let removed = scrub_metadata(&mut inner, room, depth + 1);
            if removed > 0 {
                prune(&mut inner);
                if let Ok(saved) = save(&inner) {
                    *data = saved;
                    count += removed;
                }
            }
        }
    }
    // SharePoint keeps the people a file was shared with in there.
    let shared = names(parts, |n| n.starts_with("customXml/"));
    let shared: Vec<String> = shared.into_iter().filter(|n| text(parts, n).contains("documentManagement")).collect();
    count += forget_case(parts) + forget_themes(parts);
    count
        + drop_relationships(parts, |source, r| {
            let is_shared = !r.external && shared.iter().any(|n| n.eq_ignore_ascii_case(&resolve(source, r.target)));
            is_shared || r.kind.ends_with("/changesInfo") || r.kind.ends_with("/revisionInfo")
        })
}

/// The tag think-cell puts on each shape it makes. PowerPoint writes the names of tags in capitals.
pub const THINKCELL_TAG: &str = "THINKCELLSHAPEDONOTDELETE";

/// Whether a part of tags holds think-cell's.
pub fn has_thinkcell_tag(tags: &str) -> bool {
    elements(tags, "p:tag").into_iter().any(|r| attr(&tags[r], "name") == Some(THINKCELL_TAG))
}

/// Each shape that think-cell made, also one in a group: the part it is on, and its XML.
pub fn thinkcell_shapes(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let parts = load(bytes)?;
    let is_theirs = |tags: &str| has_thinkcell_tag(text(&parts, tags));
    let mut found = Vec::new();
    for rels in names(&parts, |n| n.starts_with("ppt/") && n.ends_with(".rels")) {
        let source = source_of(&rels);
        let labels = relationships(text(&parts, &rels)).into_iter().filter(|r| r.kind.ends_with("/tags") && is_theirs(&resolve(&source, r.target)));
        let labels: Vec<&str> = labels.map(|r| r.id).collect();
        if labels.is_empty() {
            continue;
        }
        let xml = text(&parts, &source);
        let mut shapes: Vec<Range<usize>> = ["p:sp", "p:cxnSp", "p:pic", "p:grpSp", "p:graphicFrame"].iter().flat_map(|n| elements(xml, n)).collect();
        shapes.sort_by_key(|r| r.start);
        for shape in shapes.into_iter().map(|r| &xml[r]) {
            // Its own labels are the first in it; those of a shape in a group come later.
            let own = elements(shape, "p:nvPr").first().map_or("", |r| &shape[r.clone()]);
            if elements(own, "p:tags").into_iter().any(|r| attr(&own[r], "r:id").is_some_and(|id| labels.contains(&id))) {
                found.push((source.clone(), shape.to_string()));
            }
        }
    }
    Ok(found)
}

/// A deck read part by part, so that only what is asked for gets unpacked.
pub struct Deck<'a>(ZipArchive<Cursor<&'a [u8]>>);

impl<'a> Deck<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        ZipArchive::new(Cursor::new(bytes)).map(Self).map_err(|e| format!("Invalid pptx zip: {e}"))
    }

    /// An XML part; none when it is missing, is not text, is far too big or could read other files.
    pub fn xml(&mut self, part: &str) -> Option<String> {
        const MOST: u64 = 64 << 20;
        let mut xml = String::new();
        self.0.by_name(part).ok()?.take(MOST + 1).read_to_string(&mut xml).ok()?;
        (xml.len() as u64 <= MOST && assert_no_xxe(&xml).is_ok()).then_some(xml)
    }

    /// What a part links to inside the file: id, kind of link and part name.
    pub fn links(&mut self, part: &str) -> Vec<(String, String, String)> {
        let rels = self.xml(&rels_of(part)).unwrap_or_default();
        let inside = relationships(&rels).into_iter().filter(|r| !r.external);
        inside.map(|r| (r.id.to_string(), r.kind.to_string(), resolve(part, r.target))).collect()
    }

    /// The slides in their order: id in the presentation and part name.
    pub fn slides(&mut self) -> Vec<(String, String)> {
        let parts: Parts = [PRESENTATION.to_string(), rels_of(PRESENTATION)]
            .into_iter()
            .filter_map(|name| self.xml(&name).map(|xml| (name, xml.into_bytes())))
            .collect();
        slides(&parts)
    }
}

/// What the review of a deck leaves in it: what was ignored, the references, what cites them and the lists we wrote. And
/// the story of the deck, which is notes for its authors too.
const REVIEW_TAGS: [&str; 7] = ["CC_IGNORED", "CC_REFS", "CC_CITE", "CC_REFLIST", "CC_REFSLIDE", "CC_REFPAGE", "CC_STORY"];

/// Sanitizes a `.pptx` zip archive according to `SanitizeOptions`, enforcing
/// path-traversal and XXE protections.
pub fn sanitize_pptx_bytes(
    bytes: &[u8],
    options: &SanitizeOptions,
) -> Result<(Vec<u8>, SanitizeReport), String> {
    let mut room = MAX_LOAD_BYTES;
    let mut parts = load_with_budget(bytes, &mut room)?;
    let mut report = SanitizeReport::default();

    // Hidden slides go first, so the counts are about what stays.
    let mut hidden = slides(&parts);
    hidden.retain(|s| options.hidden_slides && is_hidden(text(&parts, &s.1)));
    report.hidden_slides_removed = hidden.len();
    remove_slides(&mut parts, &hidden);

    if options.comments {
        report.comments_removed = names(&parts, |n| n.starts_with("ppt/comments/") && n.ends_with(".xml"))
            .iter()
            .map(|n| elements(text(&parts, n), "p:cm").len() + elements(text(&parts, n), "p188:cm").len())
            .sum();
        drop_relationships(&mut parts, |_, r| {
            ["/comments", "/commentAuthors", "/authors"].iter().any(|k| r.kind.ends_with(k))
        });
    }
    if options.notes {
        report.notes_removed = drop_relationships(&mut parts, |_, r| r.kind.ends_with("/notesSlide"));
    }
    if options.data_links || options.file_links {
        report.data_links_removed = drop_relationships(&mut parts, |_, r| if options.data_links { r.external } else { is_file_link(r) })
            + remove_tags(&mut parts, |name, _| name == "CC_SOURCE");
        // A list of the link addresses.
        edit(&mut parts, "docProps/app.xml", |xml| remove_all(&xml, "HLinks").0);
    }
    if options.icon_notes {
        report.icon_notes_removed = remove_tags(&mut parts, |name, _| name == "CC_ICON");
        remove_tags(&mut parts, |name, _| matches!(name, "CC_ICON_SET" | "CC_ICON_IN_DECK"));
    }
    // The second copy repeats every tag that one of these takes out.
    if options.icon_notes || options.chart_data || options.data_links || options.file_links || options.metadata_pii || options.comments || options.stickies {
        forget_spares(&mut parts);
    }
    if options.chart_data {
        report.chart_data_removed = forget_chart_data(&mut parts);
    }
    // What was ignored in a review is a note among colleagues.
    if options.comments || options.stickies || options.metadata_pii {
        remove_tags(&mut parts, |name, _| REVIEW_TAGS.contains(&name));
    }
    if options.metadata_pii {
        report.metadata_scrubbed = scrub_metadata(&mut parts, &mut room, 0);
    }

    for name in names(&parts, |n| n.starts_with("ppt/") && n.ends_with(".xml")) {
        let is_slide = ["ppt/slides/", "ppt/slideLayouts/", "ppt/slideMasters/"].iter().any(|d| name.starts_with(d));
        let mut cut_shapes = false;
        edit(&mut parts, &name, |mut xml| {
            if is_slide {
                for (wanted, effect, count) in [
                    (options.animations, "p:timing", &mut report.animations_removed),
                    (options.transitions, "p:transition", &mut report.transitions_removed),
                ] {
                    if wanted && !elements(&xml, effect).is_empty() {
                        xml = remove_effect(&xml, effect);
                        *count += 1;
                    }
                }
                for (wanted, prefix, count) in [
                    (options.stickies, "CC_STICKY_", &mut report.stickies_removed),
                    (options.guides, "CC_SLIDE_GUIDE_", &mut report.guides_removed),
                    // Empty by now, and counted.
                    (options.chart_data, "CC_SLIDE_CONTAINER", &mut 0),
                ] {
                    if !wanted {
                        continue;
                    }
                    let mut shapes: Vec<Range<usize>> =
                        ["p:sp", "p:cxnSp", "p:pic", "p:grpSp"].iter().flat_map(|n| elements(&xml, n)).collect();
                    shapes.retain(|r| {
                        let shape = &xml[r.clone()];
                        elements(shape, "p:cNvPr")
                            .first()
                            .is_some_and(|p| attr(&shape[p.clone()], "name").is_some_and(|n| n.starts_with(prefix)))
                    });
                    shapes.sort_by_key(|r| r.start);
                    let (rest, removed) = cut(&xml, shapes);
                    xml = rest;
                    *count += removed;
                    cut_shapes |= removed > 0;
                }
            }
            if options.guides {
                report.guides_removed +=
                    elements(&xml, "p15:sldGuideLst").into_iter().filter(|r| has_content(&xml[r.clone()])).count();
                xml = remove_where(&xml, "p:ext", |e| !elements(e, "p15:sldGuideLst").is_empty()).0;
                if name == "ppt/viewProps.xml" {
                    xml = remove_all(&xml, "p:guideLst").0;
                }
            }
            xml
        });
        if cut_shapes {
            let xml = text(&parts, &name).to_string();
            const SHAPE_RELS: [&str; 9] = ["/image", "/tags", "/hyperlink", "/oleObject", "/package", "/vmlDrawing", "/media", "/audio", "/video"];
            drop_relationships(&mut parts, |source, r| {
                let is_used = [format!("\"{}\"", r.id), format!("'{}'", r.id)].iter().any(|id| xml.contains(id));
                source == name && SHAPE_RELS.iter().any(|kind| r.kind.ends_with(kind)) && !is_used
            });
        }
    }

    prune(&mut parts);
    Ok((save(&parts)?, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const REL18: &str = "http://schemas.microsoft.com/office/2018/10/relationships";

    fn deck<T: AsRef<[u8]>>(parts: &[(&str, T)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in parts {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(xml.as_ref()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn unzip(bytes: &[u8]) -> BTreeMap<String, String> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut file = zip.by_index(i).unwrap();
                let mut text = String::new();
                file.read_to_string(&mut text).unwrap();
                (file.name().unwrap().into_owned(), text)
            })
            .collect()
    }

    /// No dangling reference, relationship or content type.
    fn check(parts: &BTreeMap<String, String>) {
        for (name, xml) in parts {
            if name.ends_with(".rels") {
                for tail in xml.split("<Relationship ").skip(1) {
                    if !tail.split('>').next().unwrap().contains("External") {
                        let target = tail.split("Target=\"").nth(1).unwrap().split('"').next().unwrap();
                        let target = resolve(&source_of(name), target);
                        assert!(parts.contains_key(&target), "{name} points to missing {target}");
                    }
                }
                continue;
            }
            let rels = parts.get(&rels_of(name)).map(String::as_str).unwrap_or_default();
            for key in ["r:id=\"", "r:link=\"", "r:embed=\""] {
                for rest in xml.split(key).skip(1) {
                    let id = rest.split('"').next().unwrap();
                    assert!(id.is_empty() || rels.contains(&format!("Id=\"{id}\"")), "{name} uses missing {id}");
                }
            }
        }
        for tail in parts["[Content_Types].xml"].split("PartName=\"/").skip(1) {
            let part = percent_decode(tail.split('"').next().unwrap());
            assert!(parts.contains_key(&part), "override for missing {part}");
        }
    }

    fn rels(list: &[(&str, &str, &str)]) -> String {
        let mut xml = String::from("<Relationships>");
        for (id, kind, target) in list {
            let kind = if kind.starts_with("http") { kind.to_string() } else { format!("{REL}/{kind}") };
            let mode = if target.contains(':') { " TargetMode=\"External\"" } else { "" };
            xml += &format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"{mode}/>");
        }
        xml + "</Relationships>"
    }

    fn shape(name: &str, text: &str) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"{name}\" descr=\"a > b\"/></p:nvSpPr>\
             <p:txBody><a:t>{text}</a:t></p:txBody></p:sp>"
        )
    }

    fn slide(attrs: &str, shapes: &str, after: &str) -> String {
        format!("<p:sld{attrs}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld>{after}</p:sld>")
    }

    fn add_types(parts: &mut Vec<(&'static str, String)>) {
        let overrides: String = parts
            .iter()
            .filter(|(n, _)| n.ends_with(".xml"))
            .map(|(n, _)| format!("<Override PartName=\"/{n}\" ContentType=\"x\"/>"))
            .collect();
        parts.insert(0, ("[Content_Types].xml", format!("<Types>{overrides}</Types>")));
    }

    const LAYOUT: (&str, &str, &str) = ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml");

    fn full_deck() -> Vec<(&'static str, String)> {
        let wrapped = "<mc:AlternateContent><mc:Choice Requires=\"p14\"><p:transition p14:dur=\"1\"/></mc:Choice>\
            <mc:Fallback><p:transition/></mc:Fallback></mc:AlternateContent>";
        let ole = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"7\" name=\"Linked table\"/></p:nvGraphicFramePr>\
            <a:graphic><a:graphicData><mc:AlternateContent><mc:Choice Requires=\"v\"><p:oleObj r:id=\"rId5\"><p:link/>\
            </p:oleObj></mc:Choice><mc:Fallback><p:oleObj r:id=\"rId5\"><p:link/><p:pic><p:nvPicPr>\
            <p:cNvPr id=\"0\" name=\"\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId6\" r:link=\"rId5\"/></p:blipFill>\
            </p:pic></p:oleObj></mc:Fallback></mc:AlternateContent></a:graphicData></a:graphic></p:graphicFrame>";
        let link = "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Link\"><a:hlinkClick r:id=\"rId4\"/></p:cNvPr></p:nvSpPr></p:sp>";
        let group = format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"CC_SLIDE_GUIDE_A\"/></p:nvGrpSpPr><p:grpSp>{}</p:grpSp></p:grpSp>",
            shape("inner", "guide text")
        );
        let guides = "<p:extLst><p:ext uri=\"g\"><p15:sldGuideLst><p15:guide id=\"1\"/></p15:sldGuideLst></p:ext></p:extLst>";
        let modern = "<p:extLst><p:ext uri=\"c\"><p188:commentRel r:id=\"rId3\"/></p:ext></p:extLst>";
        let mut parts = vec![
            ("_rels/.rels", rels(&[
                ("rId1", "officeDocument", "ppt/presentation.xml"),
                ("rId2", "extended-properties", "docProps/app.xml"),
                ("rId3", "core-properties", "docProps/core.xml"),
                ("rId4", "custom-properties", "docProps/custom.xml"),
                ("rId5", "metadata/thumbnail", "docProps/thumbnail.jpeg"),
            ])),
            ("docProps/thumbnail.jpeg", "picture".into()),
            ("docProps/app.xml", "<Properties><Manager></Manager><Company>SECRETCO</Company><Slides>3</Slides>\
                <TitlesOfParts>SECRETHIDDEN title</TitlesOfParts></Properties>".into()),
            ("docProps/core.xml", "<cp:coreProperties><dc:creator>SECRETAUTHOR</dc:creator><cp:keywords/>\
                <dc:title>Deck</dc:title></cp:coreProperties>".into()),
            ("docProps/custom.xml", "<Properties><property name=\"MSIP_Label_1_Name\"><v>Internal</v></property>\
                <property name=\"MSIP_Label_1_Owner\"><v>SECRETAUTHOR</v></property>\
                <property name=\"Client\"><v>SECRETCO</v></property></Properties>".into()),
            ("ppt/presentation.xml", format!(
                "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldId id=\"257\" r:id=\"rId2\"/>\
                 <p:sldId id=\"258\" r:id=\"rId3\"/></p:sldIdLst>{guides}</p:presentation>")),
            ("ppt/_rels/presentation.xml.rels", rels(&[
                ("rId1", "slide", "slides/slide1.xml"),
                ("rId2", "slide", "/ppt/slides/slide2.xml"),
                ("rId3", "slide", "slides/slide3.xml"),
                ("rId4", "slideMaster", "slideMasters/slideMaster1.xml"),
                ("rId5", "commentAuthors", "commentAuthors.xml"),
                ("rId6", &format!("{REL18}/authors"), "authors.xml"),
                ("rId7", "changesInfo", "changesInfos/changesInfo1.xml"),
                ("rId8", "viewProps", "viewProps.xml"),
            ])),
            ("ppt/viewProps.xml", "<p:viewPr><p:guideLst><p:guide pos=\"1\"/></p:guideLst></p:viewPr>".into()),
            ("ppt/changesInfos/changesInfo1.xml", "<c>SECRETAUTHOR</c>".into()),
            ("ppt/commentAuthors.xml", "<p:cmAuthorLst><p:cmAuthor name=\"SECRETAUTHOR\"/></p:cmAuthorLst>".into()),
            ("ppt/authors.xml", "<p188:authorLst><p188:author name=\"SECRETAUTHOR\"/></p188:authorLst>".into()),
            ("ppt/slides/slide1.xml", slide("", &format!("{}{link}{ole}{group}", shape("Title", "keep one")),
                &format!("{wrapped}<p:timing><p:tnLst/></p:timing>{modern}"))),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "comments", "../comments/comment1.xml"),
                ("rId3", &format!("{REL18}/comments"), "../comments/modernComment_1.xml"),
                ("rId4", "hyperlink", "file:///SECRETPATH/a.xlsx"),
                ("rId5", "oleObject", "file:///SECRETPATH/b.xlsx"),
                ("rId6", "image", "../media/image1.png"),
                ("rId7", "notesSlide", "../notesSlides/notesSlide1.xml"),
                ("rId8", "chart", "../charts/chart1.xml"),
            ])),
            ("ppt/media/image1.png", "png".into()),
            ("ppt/charts/chart1.xml", "<c:chartSpace><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/>\
                </c:externalData></c:chartSpace>".into()),
            ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "oleObject", "file:///SECRETPATH/c.xlsx")])),
            ("ppt/comments/comment1.xml",
                "<p:cmLst><p:cm authorId=\"0\"><p:text>SECRETCOMMENT</p:text></p:cm></p:cmLst>".into()),
            ("ppt/comments/modernComment_1.xml", "<p188:cmLst><p188:cm id=\"a\"><p188:replyLst><p188:reply/></p188:replyLst>\
                <a:t>SECRETCOMMENT</a:t></p188:cm></p188:cmLst>".into()),
            ("ppt/notesSlides/notesSlide1.xml", "<p:notes><a:t>SECRETNOTE</a:t></p:notes>".into()),
            ("ppt/notesSlides/_rels/notesSlide1.xml.rels", rels(&[("rId1", "slide", "../slides/slide1.xml")])),
            ("ppt/slides/slide2.xml", slide(" show=\"0\"", &shape("Title", "SECRETHIDDEN"), "")),
            ("ppt/slides/_rels/slide2.xml.rels", rels(&[LAYOUT])),
            ("ppt/slides/slide3.xml", slide(" show=\"1\"",
                &format!("{}{}", shape("Title", "keep three"), shape("CC_STICKY_1", "sticky text")),
                "<p:transition spd=\"med\" />")),
            ("ppt/slides/_rels/slide3.xml.rels", rels(&[LAYOUT])),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
            ("ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                rels(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")])),
            ("ppt/slideMasters/slideMaster1.xml", "<p:sldMaster/>".into()),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "theme", "../theme/theme1.xml"),
            ])),
            ("ppt/theme/theme1.xml", "<a:theme/>".into()),
        ];
        add_types(&mut parts);
        parts
    }

    fn off() -> SanitizeOptions {
        serde_json::from_str("{}").unwrap()
    }

    #[test]
    fn sanitize_strips_everything() {
        let (clean, report) = sanitize_pptx_bytes(&deck(&full_deck()), &SanitizeOptions::default()).unwrap();
        let parts = unzip(&clean);
        check(&parts);
        for (name, xml) in &parts {
            assert!(!xml.contains("SECRET"), "{name}: {xml}");
        }
        assert_eq!(report, SanitizeReport {
            comments_removed: 2,
            notes_removed: 1,
            animations_removed: 1,
            transitions_removed: 2,
            metadata_scrubbed: 5,
            stickies_removed: 1,
            guides_removed: 2,
            data_links_removed: 3,
            hidden_slides_removed: 1,
            chart_data_removed: 0,
            icon_notes_removed: 0,
        });
        for kept in ["slides/slide1", "slides/slide3", "slideLayouts/slideLayout1", "slideMasters/slideMaster1",
            "theme/theme1", "charts/chart1"]
        {
            assert!(parts.contains_key(&format!("ppt/{kept}.xml")), "{kept}");
        }
        let one = &parts["ppt/slides/slide1.xml"];
        assert!(one.contains("<p:pic><p:nvPicPr><p:cNvPr id=\"7\" name=\"Linked table\"/>"), "{one}");
        assert!(one.contains("<a:blip r:embed=\"rId6\"/>"), "{one}");
        for gone in ["graphicFrame", "AlternateContent", "p:timing", "p:transition", "commentRel", "GUIDE", "hlinkClick"] {
            assert!(!one.contains(gone), "{gone}: {one}");
        }
        assert!(parts["docProps/custom.xml"].contains("MSIP_Label_1_Name"));
        assert!(!parts["docProps/app.xml"].contains("Manager"));
        assert!(!parts["ppt/viewProps.xml"].contains("guideLst"));
        assert!(!parts["ppt/presentation.xml"].contains("sldGuideLst"));
    }

    #[test]
    fn all_options_off_keeps_everything() {
        let before = full_deck();
        let (clean, report) = sanitize_pptx_bytes(&deck(&before), &off()).unwrap();
        let parts = unzip(&clean);
        check(&parts);
        assert_eq!(report, SanitizeReport::default());
        let mut names: Vec<&str> = before.iter().map(|(n, _)| *n).filter(|n| !n.contains("thumbnail")).collect();
        names.sort_unstable();
        assert_eq!(parts.keys().map(String::as_str).collect::<Vec<_>>(), names);
    }

    #[test]
    fn one_option_leaves_the_others_alone() {
        let cases = [
            (SanitizeOptions { comments: true, ..off() }, [false, true, true]),
            (SanitizeOptions { notes: true, ..off() }, [true, false, true]),
            (SanitizeOptions { hidden_slides: true, ..off() }, [true, true, false]),
        ];
        for (options, [comments, notes, hidden]) in cases {
            let parts = unzip(&sanitize_pptx_bytes(&deck(&full_deck()), &options).unwrap().0);
            check(&parts);
            assert_eq!(parts.contains_key("ppt/comments/comment1.xml"), comments);
            assert_eq!(parts.contains_key("ppt/notesSlides/notesSlide1.xml"), notes);
            assert_eq!(parts.contains_key("ppt/slides/slide2.xml"), hidden);
            assert!(parts["ppt/slides/slide1.xml"].contains("p:timing"));
        }
    }

    /// A deck with these slides (part text and relationships) and these other parts.
    fn small_deck(slides: &[(String, String)], presentation: &str, more: Vec<(&'static str, String)>) -> Vec<u8> {
        const NAMES: [(&str, &str); 2] = [
            ("ppt/slides/slide1.xml", "ppt/slides/_rels/slide1.xml.rels"),
            ("ppt/slides/slide2.xml", "ppt/slides/_rels/slide2.xml.rels"),
        ];
        let mut parts = vec![
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", format!(
                "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldId id=\"257\" r:id=\"rId2\"/></p:sldIdLst>{presentation}</p:presentation>")),
            ("ppt/_rels/presentation.xml.rels", rels(&[
                ("rId1", "slide", "slides/slide1.xml"),
                ("rId2", "slide", "slides/slide2.xml"),
                ("rId3", "tags", "tags/tag1.xml"),
                ("rId4", "customXml", "../customXml/item1.xml"),
                ("rId5", "customXml", "../customXml/item2.xml"),
            ])),
        ];
        for ((part, part_rels), (xml, xml_rels)) in NAMES.into_iter().zip(slides) {
            parts.push((part, xml.clone()));
            parts.push((part_rels, xml_rels.clone()));
        }
        parts.extend(more);
        add_types(&mut parts);
        deck(&parts)
    }

    #[test]
    fn a_clean_up_forgets_which_findings_of_a_review_were_ignored() {
        let ours = ["CC_IGNORED", "CC_REFS", "CC_CITE", "CC_REFLIST", "CC_REFSLIDE", "CC_REFPAGE"];
        let tags: String = ours.iter().map(|name| format!("<p:tag name=\"{name}\" val=\"x\"/>")).collect();
        let tags = format!("<p:tagLst>{tags}<p:tag name=\"CC_PART\" val=\"y\"/></p:tagLst>");
        let page = (slide("", &shape("Field", "shown"), ""), rels(&[LAYOUT, ("rId2", "tags", "../tags/tag2.xml")]));
        let bytes = small_deck(&[page], "", vec![
            ("ppt/tags/tag1.xml", tags.clone().into()),
            ("ppt/tags/tag2.xml", tags.into()),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
        ]);
        for clean in [sanitize_pptx_bytes(&bytes, &SanitizeOptions::default()).unwrap().0, subset_pptx_bytes(&bytes, &[1]).unwrap()] {
            let out = unzip(&clean);
            for name in ["ppt/tags/tag1.xml", "ppt/tags/tag2.xml"] {
                assert!(ours.iter().all(|tag| !out[name].contains(tag)) && out[name].contains("CC_PART"), "{name}: {}", out[name]);
            }
        }
    }

    #[test]
    fn a_clean_up_forgets_the_case_and_who_a_file_was_shared_with() {
        let field = |name: &str| format!("<p:tagLst><p:tag name=\"CC_FIELD\" val=\"{name}\"/></p:tagLst>");
        let tagged = |tag: &str| (slide("", &shape("Field", "shown"), ""), rels(&[LAYOUT, ("rId2", "tags", tag)]));
        let settings = "{&quot;decimal_separator&quot;:&quot;,&quot;,&quot;case_code&quot;:&quot;SECRET \\&quot;1\\&quot;&quot;,&quot;case_name&quot;:&quot;SECRET &amp; Co&quot;}";
        let bytes = small_deck(&[tagged("../tags/tag2.xml"), tagged("../tags/tag3.xml")], "", vec![
            ("ppt/tags/tag1.xml", format!("<p:tagLst><p:tag name=\"CC_PRES_SETTINGS\" val=\"{settings}\"/></p:tagLst>")),
            ("ppt/tags/tag2.xml", field("case_name")),
            ("ppt/tags/tag3.xml", field("section")),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
            ("customXml/item1.xml", "<p:properties><documentManagement><UserInfo><DisplayName>SECRET Person</DisplayName></UserInfo></documentManagement></p:properties>".into()),
            ("customXml/item2.xml", "<b:Sources>kept</b:Sources>".into()),
        ]);
        let (clean, report) = sanitize_pptx_bytes(&bytes, &SanitizeOptions::default()).unwrap();
        let out = unzip(&clean);
        check(&out);
        for (name, xml) in &out {
            assert!(!xml.contains("SECRET"), "{name}: {xml}");
        }
        assert!(out["ppt/tags/tag1.xml"].contains("&quot;decimal_separator&quot;:&quot;,&quot;"), "{}", out["ppt/tags/tag1.xml"]);
        assert!(!out["ppt/tags/tag2.xml"].contains("CC_FIELD"), "the name on the slide would turn into a placeholder");
        assert!(out["ppt/tags/tag3.xml"].contains("CC_FIELD") && out.contains_key("customXml/item2.xml"));
        assert_eq!(report.metadata_scrubbed, 3);
        assert_eq!(sanitize_pptx_bytes(&clean, &SanitizeOptions::default()).unwrap().1.metadata_scrubbed, 0);
    }

    #[test]
    fn the_story_never_leaves_with_slides_for_somebody_else() {
        let bytes = small_deck(&[(slide("", &shape("Part", "shown"), ""), rels(&[LAYOUT, ("rId2", "tags", "../tags/tag2.xml")]))], "", vec![
            ("ppt/tags/tag1.xml", "<p:tagLst><p:tag name=\"CC_STORY\" val=\"SECRET\"/><p:tag name=\"CC_STYLES\" val=\"x\"/></p:tagLst>".into()),
            ("ppt/tags/tag2.xml", "<p:tagLst><p:tag name=\"CC_PART\" val=\"x\"/></p:tagLst>".into()),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
        ]);
        let tags = |out: Vec<u8>| unzip(&out).remove("ppt/tags/tag1.xml").unwrap();
        let cleaned = sanitize_pptx_bytes(&bytes, &SanitizeOptions { metadata_pii: true, ..off() }).unwrap().0;
        for out in [tags(subset_pptx_bytes(&bytes, &[1]).unwrap()), tags(cleaned)] {
            assert!(!out.contains("CC_STORY") && out.contains("CC_STYLES"), "{out}");
        }
    }

    #[test]
    fn a_clean_up_takes_out_the_notes_about_icons_and_nothing_else() {
        let tags = |names: &[&str]| format!("<p:tagLst>{}</p:tagLst>", names.iter().map(|n| format!("<p:tag name=\"{n}\" val=\"x\"/>")).collect::<String>());
        let tagged = |tag: &str| (slide("", &shape("Icon", "shown"), ""), rels(&[LAYOUT, ("rId2", "tags", tag)]));
        let bytes = small_deck(&[tagged("../tags/tag1.xml"), tagged("../tags/tag2.xml")], "", vec![
            ("ppt/tags/tag1.xml", tags(&["CC_ICON", "CC_FIELD"])),
            ("ppt/tags/tag2.xml", tags(&["CC_ICON_SET", "CC_ICON_IN_DECK"])),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
            ("customXml/item1.xml", "<x/>".into()),
            ("customXml/item2.xml", "<x/>".into()),
        ]);
        let (clean, report) = sanitize_pptx_bytes(&bytes, &SanitizeOptions { icon_notes: true, ..off() }).unwrap();
        let out = unzip(&clean);
        check(&out);
        assert_eq!(report.icon_notes_removed, 1, "one icon had a note");
        assert!(out.values().all(|xml| !xml.contains("CC_ICON")), "{out:?}");
        assert!(out["ppt/tags/tag1.xml"].contains("CC_FIELD"));
        assert_eq!(sanitize_pptx_bytes(&bytes, &off()).unwrap().1.icon_notes_removed, 0);
    }

    #[test]
    fn a_clean_up_forgets_the_themes_of_other_clients_and_keeps_those_that_are_used() {
        use cc_ooxml::persistence::*;
        let written = |json: String| json.replace('&', "&amp;").replace('"', "&quot;");
        let tag = |name: &str, value: String| format!("<p:tag name=\"{name}\" val=\"{}\"/>", written(value));
        let chart = r#"{"element_id":"c","kind":"sequence_chart","title":"","chart_config":{"look":"chart_00000003"},"linked_shapes":[]}"#;
        let package = SlideContainerPackage {
            model: serde_json::from_str(&format!(r#"{{"format_version":{FORMAT_VERSION},"container_id":"s","objects":[{chart}]}}"#)).unwrap(),
            datasheet: cc_ooxml::xlsx::XlsxWorkbook::single_sheet(cc_ooxml::xlsx::XlsxSheet::new("c")),
            meta: SlideContainerMeta::default(),
        };
        let chunks = encode_payload_chunks(&package.encode_cfb().unwrap(), 512).into_iter().map(|(name, value)| tag(&name, value)).collect::<String>();
        let themes = ["deck_00000001", "part_00000002", "chart_00000003", "secret_00000004", "newer_00000005"];
        let themes = themes.map(|id| format!(r#""{id}":{{"name":"{} & Co"}}"#, id.split('_').next().unwrap().to_uppercase())).join(",");
        let tagged = |tag: &str| (slide("", &shape("Part", "shown"), ""), rels(&[LAYOUT, ("rId2", "tags", tag)]));
        let bytes = small_deck(&[tagged("../tags/tag2.xml"), tagged("../tags/tag3.xml")], "", vec![
            ("ppt/tags/tag1.xml", format!("<p:tagLst>{}{}</p:tagLst>", tag("CC_PRES_SETTINGS", r#"{"active_theme_id":"deck_00000001"}"#.into()), tag("CC_THEMES", format!("{{{themes}}}")))),
            ("ppt/tags/tag2.xml", format!("<p:tagLst>{}</p:tagLst>", tag("CC_PART", r#"{"part":"source","look":"part_00000002"}"#.into()))),
            ("ppt/tags/tag3.xml", format!("<p:tagLst>{chunks}</p:tagLst>")),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
        ]);
        let left = |options: SanitizeOptions| {
            let (clean, report) = sanitize_pptx_bytes(&bytes, &options).unwrap();
            let xml = unzip(&clean).remove("ppt/tags/tag1.xml").unwrap();
            let found: Vec<&str> = ["DECK &amp; Co", "PART &amp; Co", "CHART &amp; Co", "SECRET", "NEWER"].into_iter().filter(|name| xml.contains(name)).collect();
            (found.join(", "), report.metadata_scrubbed)
        };
        assert_eq!(left(SanitizeOptions { metadata_pii: true, ..off() }), ("DECK &amp; Co, PART &amp; Co, CHART &amp; Co".into(), 2));
        assert_eq!(left(SanitizeOptions::default()), ("DECK &amp; Co, PART &amp; Co".into(), 3), "without its numbers a chart is never drawn again");
        assert_eq!(left(off()).0.split(", ").count(), 5);
    }

    #[test]
    fn a_zoom_to_a_removed_slide_goes_with_its_picture() {
        let zoom = |name: &str, target: &str, rid: &str| format!(
            "<mc:AlternateContent><mc:Choice><p:graphicFrame><{name} {target}><a:blip r:embed=\"{rid}\"/></{name}></p:graphicFrame></mc:Choice>\
             <mc:Fallback><p:pic><a:blip r:embed=\"{rid}\"/></p:pic></mc:Fallback></mc:AlternateContent>");
        let zooms = [
            zoom("pslz:sldZmObj", "sldId=\"257\"", "rId2"),
            zoom("psez:sectionZmObj", "sectionId=\"{B}\"", "rId3"),
            zoom("pslz:sldZmObj", "sldId=\"256\"", "rId4"),
            zoom("pslz:sldZmObj", "sldId=\"257\"", "rId4"),
        ];
        let first = (slide("", &zooms.concat(), ""), rels(&[
            LAYOUT,
            ("rId2", "image", "../media/image1.png"),
            ("rId3", "image", "../media/image2.png"),
            ("rId4", "image", "../media/image3.png"),
        ]));
        let sections = "<p:extLst><p:ext uri=\"s\"><p14:sectionLst><p14:section name=\"A\" id=\"{A}\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section>\
            <p14:section name=\"B\" id=\"{B}\"><p14:sldIdLst><p14:sldId id=\"257\"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst>";
        let bytes = small_deck(&[first, (slide("", "", ""), rels(&[LAYOUT]))], sections, vec![
            ("ppt/tags/tag1.xml", "<p:tagLst/>".into()),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
            ("customXml/item1.xml", "<a/>".into()),
            ("customXml/item2.xml", "<a/>".into()),
            ("ppt/media/image1.png", "of slide 2".into()),
            ("ppt/media/image2.png", "of section B".into()),
            ("ppt/media/image3.png", "of slide 1".into()),
        ]);
        let out = unzip(&subset_pptx_bytes(&bytes, &[1]).unwrap());
        check(&out);
        let left = &out["ppt/slides/slide1.xml"];
        assert!(!left.contains("257") && !left.contains("{B}") && left.contains("sldId=\"256\""), "{left}");
        assert!(!out.contains_key("ppt/media/image1.png") && !out.contains_key("ppt/media/image2.png"));
        assert!(out.contains_key("ppt/media/image3.png"), "another zoom still shows it");
        let whole = unzip(&subset_pptx_bytes(&bytes, &[1, 2]).unwrap());
        assert!(whole.contains_key("ppt/media/image1.png") && whole.contains_key("ppt/media/image2.png"));
    }

    #[test]
    fn subset_keeps_the_chosen_slides() {
        let sections = "<p:extLst><p:ext uri=\"s\"><p14:sectionLst>\
            <p14:section name=\"SECRETSECTION\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section>\
            <p14:section name=\"Kept\"><p14:sldIdLst><p14:sldId id=\"257\"/><p14:sldId id=\"258\"/><p14:sldId id=\"259\"/>\
            </p14:sldIdLst></p14:section><p14:section name=\"Empty\"><p14:sldIdLst/></p14:section>\
            </p14:sectionLst></p:ext></p:extLst>";
        let jump = "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Jump\"><a:hlinkClick r:id=\"rId4\"/></p:cNvPr></p:nvSpPr></p:sp>";
        let mut parts = vec![
            ("_rels/.rels", rels(&[
                ("rId1", "officeDocument", "ppt/presentation.xml"),
                ("rId2", "extended-properties", "docProps/app.xml"),
            ])),
            ("docProps/app.xml", "<Properties><Slides>4</Slides><TitlesOfParts>SECRET1 SECRET3</TitlesOfParts><HLinks>SECRET3 link</HLinks></Properties>".into()),
            ("ppt/presentation.xml", format!(
                "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldId id=\"257\" r:id=\"rId2\"/>\
                 <p:sldId id=\"258\" r:id=\"rId3\"/><p:sldId id=\"259\" r:id=\"rId4\"/></p:sldIdLst>\
                 <p:custShowLst><p:custShow name=\"show\" id=\"0\"><p:sldLst><p:sld r:id=\"rId1\"/><p:sld r:id=\"rId2\"/>\
                 </p:sldLst></p:custShow></p:custShowLst>{sections}</p:presentation>")),
            ("ppt/_rels/presentation.xml.rels", rels(&[
                ("rId1", "slide", "slides/slide1.xml"),
                ("rId2", "slide", "slides/slide2.xml"),
                ("rId3", "slide", "slides/slide3.xml"),
                ("rId4", "slide", "slides/slide4.xml"),
                ("rId5", "slideMaster", "slideMasters/slideMaster1.xml"),
                ("rId6", "font", "fonts/font1.fntdata"),
            ])),
            ("ppt/fonts/font1.fntdata", "font".into()),
            ("ppt/slides/slide1.xml", slide("", &shape("Title", "SECRET1"), "")),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[LAYOUT])),
            ("ppt/slides/slide2.xml", slide("", &format!("{}{jump}", shape("CC_STICKY_1", "keep two")), "<p:timing/>")),
            ("ppt/slides/_rels/slide2.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "notesSlide", "../notesSlides/notesSlide2.xml"),
                ("rId3", "chart", "../charts/chart1.xml"),
                ("rId4", "slide", "slide3.xml"),
                ("rId5", "tags", "../tags/tag1.xml"),
            ])),
            ("ppt/tags/tag1.xml", "<p:tagLst><p:tag name=\"CC_FIELD\" val=\"agenda 0*1\"/><p:tag name=\"CC_CHAPTER\" val=\"{}\"/>\
                <p:tag name=\"CC_SOURCE\" val=\"/Users/SECRET/plan.xlsx\"/><p:tag name=\"CC_CELL\" val=\"1\"/><p:tag name=\"CC_SLIDE_LIST\" val=\"{A}\"/></p:tagLst>".into()),
            ("ppt/notesSlides/notesSlide2.xml", "<p:notes><a:t>note two</a:t></p:notes>".into()),
            ("ppt/notesSlides/_rels/notesSlide2.xml.rels", rels(&[("rId1", "slide", "../slides/slide2.xml")])),
            ("ppt/charts/chart1.xml", "<c:chartSpace><c:externalData r:id=\"rId1\"/></c:chartSpace>".into()),
            ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "package", "../embeddings/book.xlsx")])),
            ("ppt/embeddings/book.xlsx", "workbook".into()),
            ("ppt/slides/slide3.xml", slide("", &shape("Title", "SECRET3"), "")),
            ("ppt/slides/_rels/slide3.xml.rels", rels(&[LAYOUT, ("rId2", "notesSlide", "../notesSlides/notesSlide3.xml")])),
            ("ppt/notesSlides/notesSlide3.xml", "<p:notes><a:t>SECRET3 note</a:t></p:notes>".into()),
            ("ppt/slides/slide4.xml", slide(" show=\"0\"", &shape("Title", "keep four"), "")),
            ("ppt/slides/_rels/slide4.xml.rels", rels(&[LAYOUT])),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
            ("ppt/slideLayouts/slideLayout2.xml", "<p:sldLayout/>".into()),
            ("ppt/slideMasters/slideMaster1.xml", "<p:sldMaster/>".into()),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "slideLayout", "../slideLayouts/slideLayout2.xml"),
                ("rId3", "theme", "../theme/theme1.xml"),
            ])),
            ("ppt/theme/theme1.xml", "<a:theme/>".into()),
        ];
        add_types(&mut parts);
        let bytes = deck(&parts);
        let out = unzip(&subset_pptx_bytes(&bytes, &[4, 2, 2, 9]).unwrap());
        check(&out);
        for (name, xml) in &out {
            assert!(!xml.contains("SECRET"), "{name}: {xml}");
        }
        let presentation = &out["ppt/presentation.xml"];
        let at = |id: &str| presentation.find(id).unwrap();
        assert!(at("r:id=\"rId2\"") < at("r:id=\"rId4\""));
        assert!(presentation.contains("name=\"Kept\"") && presentation.contains("name=\"Empty\""));
        for (name, xml) in &parts {
            if ["fonts/", "theme/", "slideLayouts/", "charts/", "embeddings/"].iter().any(|k| name.contains(k)) {
                assert_eq!(&out[*name], xml, "{name}");
            }
        }
        let two = &out["ppt/slides/slide2.xml"];
        assert!(two.contains("CC_STICKY_1") && two.contains("<p:timing/>") && !two.contains("hlinkClick"));
        assert!(out.contains_key("ppt/notesSlides/notesSlide2.xml"));
        let tags = &out["ppt/tags/tag1.xml"];
        assert!(tags.contains("CC_CELL") && !tags.contains("CC_FIELD") && !tags.contains("CC_CHAPTER"), "{tags}");
        assert!(!tags.contains("CC_SLIDE_LIST"), "a heading of ours without its section would be deleted");
        let whole = unzip(&subset_pptx_bytes(&bytes, &[1, 2, 3, 4]).unwrap());
        assert!(whole["ppt/tags/tag1.xml"].contains("CC_CHAPTER"), "nothing is missing, so the agenda goes on");
        assert!(!whole["ppt/tags/tag1.xml"].contains("CC_SOURCE"), "a path names people and clients");
        assert!(subset_pptx_bytes(&bytes, &[9]).is_err());
    }

    #[test]
    fn elements_match_by_depth_and_whole_name() {
        let xml = "<p:spTree><p:grpSp a=\"x>y\"><p:grpSp/><p:grpSp>1</p:grpSp></p:grpSp><p:sp name='b' />\
            <p:sldId/></p:spTree>";
        let found: Vec<&str> = elements(xml, "p:grpSp").into_iter().map(|r| &xml[r]).collect();
        assert_eq!(found[0], "<p:grpSp a=\"x>y\"><p:grpSp/><p:grpSp>1</p:grpSp></p:grpSp>");
        assert_eq!(found[1..], ["<p:grpSp/>", "<p:grpSp>1</p:grpSp>"]);
        assert_eq!(elements(xml, "p:sp").len(), 1);
        assert_eq!(elements(xml, "p:sld").len(), 0);
        assert_eq!(attr(&xml[elements(xml, "p:sp")[0].clone()], "name"), Some("b"));
        assert_eq!(attr("<p:grpSp a=\"x>y\">", "a"), Some("x>y"));
    }

    fn part(bytes: &[u8], name: &str) -> Vec<u8> {
        let mut data = Vec::new();
        ZipArchive::new(Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_end(&mut data).unwrap();
        data
    }

    #[test]
    fn embedded_office_files_lose_their_author() {
        let office = |author: &str| {
            deck(&[
                ("_rels/.rels", rels(&[("rId1", "core-properties", "docProps/core.xml")])),
                ("docProps/core.xml", format!("<c><dc:creator>{author}</dc:creator></c>")),
            ])
        };
        let (personal, clean) = (office("SECRETAUTHOR"), office(""));
        let embedded = [
            ("ppt/embeddings/Book.XLSX", personal.clone()),
            ("ppt/embeddings/clean.docx", clean.clone()),
            ("ppt/embeddings/locked.xlsm", b"encrypted".to_vec()),
        ];
        let links: Vec<_> = embedded.iter().map(|(name, _)| ("rId", "package", *name)).collect();
        let mut parts = vec![("[Content_Types].xml", b"<Types/>".to_vec()), ("_rels/.rels", rels(&links).into_bytes())];
        parts.extend(embedded.clone());
        let (out, report) = sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { metadata_pii: true, ..off() }).unwrap();
        assert_eq!(report.metadata_scrubbed, 1);
        let book = part(&out, "ppt/embeddings/Book.XLSX");
        assert!(!unzip(&book)["docProps/core.xml"].contains("SECRET"));
        assert_eq!(part(&out, "ppt/embeddings/clean.docx"), clean);
        assert_eq!(part(&out, "ppt/embeddings/locked.xlsm"), b"encrypted");
        let (out, _) = sanitize_pptx_bytes(&deck(&parts), &off()).unwrap();
        assert_eq!(part(&out, "ppt/embeddings/Book.XLSX"), personal);
    }

    #[test]
    fn link_list_goes_with_the_links() {
        let parts = [
            ("_rels/.rels", rels(&[("rId1", "extended-properties", "docProps/app.xml")])),
            ("docProps/app.xml", "<Properties><HLinks>SECRET</HLinks><Slides>1</Slides></Properties>".into()),
        ];
        let (out, report) = sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { data_links: true, ..off() }).unwrap();
        assert_eq!(part(&out, "docProps/app.xml"), b"<Properties><Slides>1</Slides></Properties>");
        assert_eq!(report, SanitizeReport::default());
    }

    #[test]
    fn charts_stay_as_drawings_without_their_numbers() {
        let tagged = |name: &str, id: &str| shape(name, "42").replace("</p:nvSpPr>", &format!("<p:nvPr><p:custDataLst><p:tags r:id=\"{id}\"/></p:custDataLst></p:nvPr></p:nvSpPr>"));
        let tags = |list: &[(&str, &str)]| {
            let list: String = list.iter().map(|(name, value)| format!("<p:tag name=\"{name}\" val=\"{value}\"/>")).collect();
            format!("<p:tagLst>{list}</p:tagLst>")
        };
        let data = |format: &str| tags(&[("CC_CONTAINER_FORMAT", format), ("CC_PAYLOAD_CHUNKS", "1"), ("CC_PAYLOAD_0", "SECRET"), ("CC_PAYLOAD_1", "SECRET of a longer sheet")]);
        let parts = [
            ("[Content_Types].xml", "<Types/>".to_string()),
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldMasterId r:id=\"rId2\"/></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml"), ("rId2", "slideMaster", "slideMasters/slideMaster1.xml")])),
            ("ppt/slides/slide1.xml", format!("<p:sld><p:spTree>{}{}{}{}</p:spTree></p:sld>", tagged("CC_SLIDE_CONTAINER", "rId1"), tagged("Bar", "rId2"), tagged("Copy of the data", "rId3"), tagged("Frame", "rId4"))),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[("rId1", "tags", "../tags/tag1.xml"), ("rId2", "tags", "../tags/tag2.xml"), ("rId3", "tags", "../tags/tag3.xml"), ("rId4", "tags", "../tags/tag5.xml")])),
            ("ppt/slideMasters/slideMaster1.xml", format!("<p:sldMaster>{}</p:sldMaster>", tagged("CC_STYLE_CONTAINER", "rId1"))),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&[("rId1", "tags", "../tags/tag4.xml")])),
            ("ppt/tags/tag1.xml", data("cc_slide_ole_v1")),
            ("ppt/tags/tag2.xml", tags(&[("CC_ELEMENT_ID", "cc_chart_1"), ("CC_SHAPE_ID", "a"), ("CC_SHAPE_ROLE", "chart_fb_bar"), ("CC_SERIES_IDX", "0"), ("CC_CHART_MODE", "x"), ("CC_OUTLINE", "y"), ("CC_CELL", "1"), ("CC_FIGURE", "{SECRET list}")])),
            ("ppt/tags/tag3.xml", data("cc_slide_ole_v1")),
            ("ppt/tags/tag4.xml", data("cc_style_json_v1")),
            ("ppt/tags/tag5.xml", tags(&[("CC_ELEMENT_ID", "cc_chart_1"), ("CC_SHAPE_ID", "cc_chart_1_frame"), ("CC_SHAPE_ROLE", "chart_frame"), ("CC_PAYLOAD_CHUNKS", "2"), ("CC_PAYLOAD_0", "SECRET"), ("CC_PAYLOAD_1", "SECRET")])),
        ];
        let clean = |chart_data| sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { chart_data, ..off() }).unwrap();
        let (out, report) = clean(true);
        assert_eq!(report.chart_data_removed, 2, "the frame of a chart holds the same numbers once more");
        let out = unzip(&out);
        check(&out);
        let slide = &out["ppt/slides/slide1.xml"];
        assert!(!slide.contains("CC_SLIDE_CONTAINER") && slide.contains("name=\"Bar\"") && slide.contains("42"), "{slide}");
        let left: String = out.iter().filter(|(name, _)| name.starts_with("ppt/tags/") && !name.ends_with("tag4.xml")).map(|(_, xml)| xml.as_str()).collect();
        assert!(!left.contains("SECRET") && !left.contains("CC_ELEMENT_ID") && !left.contains("CC_S") && !left.contains("CC_CHART_MODE") && !left.contains("CC_OUTLINE") && !left.contains("CC_FIGURE"), "{left}");
        assert!(left.contains("CC_CELL"), "grid boxes have no hidden numbers, unlike the list of a diagram");
        assert_eq!(out["ppt/tags/tag4.xml"], parts[11].1, "the style of the deck is no data");
        assert_eq!(unzip(&clean(false).0)["ppt/tags/tag1.xml"], parts[8].1);
    }

    #[test]
    fn a_native_chart_loses_its_workbook_with_the_numbers() {
        let parts = [
            ("[Content_Types].xml", "<Types/>".to_string()),
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldId id=\"256\" r:id=\"rId1\"/></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", "<p:sld><p:graphicFrame><c:chart r:id=\"rId1\"/></p:graphicFrame></p:sld>".into()),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[("rId1", "chart", "../charts/chart1.xml")])),
            ("ppt/charts/chart1.xml", "<c:chartSpace><c:v>42</c:v><c:externalData r:id=\"rId1\"/></c:chartSpace>".into()),
            ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "package", "../embeddings/book.xlsx")])),
            ("ppt/embeddings/book.xlsx", "SECRET".into()),
        ];
        let clean = |chart_data| sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { chart_data, ..off() }).unwrap();
        let (out, report) = clean(true);
        assert_eq!(report.chart_data_removed, 1);
        let out = unzip(&out);
        check(&out);
        assert!(!out.contains_key("ppt/embeddings/book.xlsx"));
        assert!(out["ppt/charts/chart1.xml"].contains("42") && !out["ppt/charts/chart1.xml"].contains("externalData"));
        assert!(unzip(&clean(false).0).contains_key("ppt/embeddings/book.xlsx"));
    }

    #[test]
    fn old_workbooks_and_inserted_tables_leave_only_their_picture() {
        let frame = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"7\" name=\"Table\"/></p:nvGraphicFramePr><p:oleObj r:id=\"rId2\"><p:embed/>\
            <p:pic><p:nvPicPr><p:cNvPr id=\"0\" name=\"\"/></p:nvPicPr></p:pic></p:oleObj></p:graphicFrame>";
        let parts = [
            ("[Content_Types].xml", "<Types/>".to_string()),
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldId id=\"256\" r:id=\"rId1\"/></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", format!("<p:sld><p:graphicFrame><c:chart r:id=\"rId1\"/></p:graphicFrame>{frame}</p:sld>")),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[("rId1", "chart", "../charts/chart1.xml"), ("rId2", "package", "../embeddings/table.xlsx")])),
            ("ppt/charts/chart1.xml", "<c:chartSpace><c:v>42</c:v><c:externalData r:id=\"rId1\"/></c:chartSpace>".into()),
            ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "oleObject", "../embeddings/old.bin")])),
            ("ppt/embeddings/old.bin", "SECRET".into()),
            ("ppt/embeddings/table.xlsx", "SECRET".into()),
        ];
        let (out, report) = sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { chart_data: true, ..off() }).unwrap();
        assert_eq!(report.chart_data_removed, 2);
        let out = unzip(&out);
        check(&out);
        assert!(!out.keys().any(|name| name.starts_with("ppt/embeddings/")), "{:?}", out.keys());
        let slide = &out["ppt/slides/slide1.xml"];
        assert!(slide.contains("<p:pic>") && slide.contains("name=\"Table\"") && !slide.contains("oleObj"), "{slide}");
    }

    #[test]
    fn links_to_files_go_and_links_to_the_web_stay() {
        let parts = [
            ("[Content_Types].xml", "<Types/>".to_string()),
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldId id=\"256\" r:id=\"rId1\"/></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", "<p:sld><a:hlinkClick r:id=\"rId1\"/><a:hlinkClick r:id=\"rId2\"/><a:blip r:link=\"rId3\"/><a:blip r:link=\"rId4\"/></p:sld>".into()),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[
                ("rId1", "hyperlink", "https://example.org/report"),
                ("rId2", "hyperlink", "file:///Users/ana/SECRET/plan.docx"),
                ("rId3", "image", "https://example.org/logo.png"),
                ("rId4", "image", "file:///Users/ana/SECRET/logo.png"),
            ])),
        ];
        let (out, _) = sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { file_links: true, ..off() }).unwrap();
        let out = unzip(&out);
        check(&out);
        let links = &out["ppt/slides/_rels/slide1.xml.rels"];
        assert!(!links.contains("SECRET") && links.contains("/report") && links.contains("https://example.org/logo.png"), "{links}");
        assert_eq!(out["ppt/slides/slide1.xml"].matches("r:id=").count(), 1);
    }

    #[test]
    fn charts_forget_their_workbook_with_the_links() {
        let parts = [
            ("_rels/.rels", rels(&[("rId1", "tags", "ppt/tags/tag1.xml")])),
            ("ppt/tags/tag1.xml", "<p:tagLst><p:tag name=\"CC_SOURCE\" val=\"/Users/ana/plan.xlsx\"/><p:tag name=\"CC_CELL\" val=\"1\"/></p:tagLst>".into()),
        ];
        let clean = |data_links| sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { data_links, ..off() }).unwrap();
        let (out, report) = clean(true);
        assert_eq!(part(&out, "ppt/tags/tag1.xml"), b"<p:tagLst><p:tag name=\"CC_CELL\" val=\"1\"/></p:tagLst>");
        assert_eq!(report.data_links_removed, 1);
        assert_eq!(part(&clean(false).0, "ppt/tags/tag1.xml"), parts[1].1.as_bytes());
    }

    #[test]
    fn the_second_copy_of_the_labels_goes_with_what_it_copies() {
        let mark = cc_ooxml::spare::MARK;
        let shape = |name: &str, descr: &str| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"{name}\" descr=\"{descr}\" hidden=\"1\"/></p:nvSpPr></p:sp>");
        let shapes = shape("CC_SPARE", &format!("{mark}U0VDUkVU")) + &shape("Logo", "A chart of the sales");
        let parts = [
            ("[Content_Types].xml", "<Types/>".to_string()),
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldId id=\"256\" r:id=\"rId1\"/></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", slide("", &shapes, "")),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[("rId1", "tags", "../tags/tag1.xml")])),
            ("ppt/tags/tag1.xml", "<p:tagLst><p:tag name=\"CC_SPARE\" val=\"1\"/><p:tag name=\"CC_CELL\" val=\"1\"/></p:tagLst>".into()),
        ];
        // Without its mark, the next edit of the new file writes the copies of all slides again.
        let mark_left = |bytes: Vec<u8>| unzip(&bytes)["ppt/tags/tag1.xml"].contains("CC_SPARE");
        assert!(!mark_left(subset_pptx_bytes(&deck(&parts), &[1]).unwrap()));
        assert!(!mark_left(sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { chart_data: true, ..off() }).unwrap().0));
        assert!(mark_left(sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { animations: true, ..off() }).unwrap().0));
        let after = |bytes: Vec<u8>| unzip(&bytes)["ppt/slides/slide1.xml"].clone();
        let without = after(deck(&parts)).replace(&format!(" descr=\"{mark}U0VDUkVU\""), "");
        for options in [SanitizeOptions { chart_data: true, ..off() }, SanitizeOptions { file_links: true, ..off() }, SanitizeOptions { data_links: true, ..off() }, SanitizeOptions { metadata_pii: true, ..off() }, SanitizeOptions { icon_notes: true, ..off() }, SanitizeOptions { comments: true, ..off() }, SanitizeOptions { stickies: true, ..off() }] {
            assert_eq!(after(sanitize_pptx_bytes(&deck(&parts), &options).unwrap().0), without, "{options:?}");
        }
        assert_eq!(after(sanitize_pptx_bytes(&deck(&parts), &SanitizeOptions { animations: true, ..off() }).unwrap().0), after(deck(&parts)));
        assert_eq!(after(subset_pptx_bytes(&deck(&parts), &[1]).unwrap()), without, "it holds the paths of linked files");
    }

    #[test]
    fn only_custom_xml_may_be_utf16() {
        let utf16: Vec<u8> = "\u{feff}<a/>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let with = |name: &'static str| {
            deck(&[("_rels/.rels", rels(&[("rId1", "customXml", name)]).into_bytes()), (name, utf16.clone())])
        };
        let (out, _) = sanitize_pptx_bytes(&with("customXml/item1.xml"), &SanitizeOptions::default()).unwrap();
        assert_eq!(part(&out, "customXml/item1.xml"), utf16);
        for name in ["ppt/presentation.xml", "docProps/core.xml", "customXml/_rels/item1.xml.rels"] {
            assert!(sanitize_pptx_bytes(&with(name), &off()).is_err(), "{name}");
        }
    }

    #[test]
    fn utf16_custom_xml_with_xxe_is_rejected() {
        for big_endian in [false, true] {
            let text = "\u{feff}<!DOCTYPE foo><a/>";
            let bytes: Vec<u8> = text
                .encode_utf16()
                .flat_map(|u| if big_endian { u.to_be_bytes() } else { u.to_le_bytes() })
                .collect();
            let raw = deck(&[
                ("_rels/.rels", rels(&[("rId1", "customXml", "customXml/item1.xml")]).into_bytes()),
                ("customXml/item1.xml", bytes),
            ]);
            assert!(sanitize_pptx_bytes(&raw, &off()).is_err());
        }
    }

    #[test]
    fn deeply_nested_embedded_pptx_respects_depth_limit() {
        let mut current = deck(&[
            ("_rels/.rels", rels(&[("rId1", "core-properties", "docProps/core.xml")])),
            ("docProps/core.xml", "<c><dc:creator>SECRETAUTHOR</dc:creator></c>".into()),
        ]);
        for _ in 0..8 {
            current = deck(&[
                ("[Content_Types].xml", b"<Types/>".to_vec()),
                ("_rels/.rels", rels(&[("rId1", "package", "ppt/embeddings/inner.pptx")]).into_bytes()),
                ("ppt/embeddings/inner.pptx", current),
            ]);
        }
        let result = sanitize_pptx_bytes(&current, &SanitizeOptions { metadata_pii: true, ..off() });
        assert!(result.is_ok());
    }

    const THEIR_TAGS: &str = "<p:tagLst><p:tag name=\"THINKCELLSHAPEDONOTDELETE\" val=\"SECRETTAG\"/></p:tagLst>";

    /// A shape with the label `tags` on it.
    fn labelled(element: &str, nv: &str, id: u32, tags: &str, inside: &str) -> String {
        format!(
            "<p:{element}><p:{nv}><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:nvPr><p:custDataLst><p:tags r:id=\"{tags}\"/></p:custDataLst>\
             </p:nvPr></p:{nv}>{inside}</p:{element}>"
        )
    }

    /// Made up: a text, a chart with its workbook, a hidden object with data, a group with a line of theirs next to a shape
    /// of the user, and another shape of the user.
    fn thinkcell_deck() -> Vec<(&'static str, String)> {
        let text = labelled("sp", "nvSpPr", 2, "rId2", "<p:txBody><a:t>1.5</a:t></p:txBody>");
        let chart = labelled("graphicFrame", "nvGraphicFramePr", 3, "rId3", "<a:graphic><a:graphicData><c:chart r:id=\"rId4\"/></a:graphicData></a:graphic>");
        let carrier = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"4\" name=\"Object 3\" hidden=\"1\"/><p:nvPr><p:custDataLst><p:tags r:id=\"rId5\"/></p:custDataLst></p:nvPr></p:nvGraphicFramePr>\
            <a:graphic><a:graphicData><mc:AlternateContent><mc:Choice Requires=\"v\"><p:oleObj r:id=\"rId6\"><p:embed/></p:oleObj></mc:Choice><mc:Fallback><p:oleObj r:id=\"rId6\"><p:embed/>\
            <p:pic><p:nvPicPr><p:cNvPr id=\"0\" name=\"\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId7\"/></p:blipFill></p:pic></p:oleObj></mc:Fallback></mc:AlternateContent></a:graphicData></a:graphic></p:graphicFrame>";
        let group = format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"5\" name=\"Group 4\"/><p:nvPr/></p:nvGrpSpPr>{}{}</p:grpSp>",
            labelled("cxnSp", "nvCxnSpPr", 6, "rId8", ""),
            shape("Mine", "7")
        );
        let shapes = format!("{text}{chart}{carrier}{group}{}", shape("Also mine", "8.5"));
        let mut parts = vec![
            ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/></p:sldIdLst></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", slide("", &shapes, "")),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "tags", "../tags/tag1.xml"),
                ("rId3", "tags", "../tags/tag2.xml"),
                ("rId4", "chart", "../charts/chart1.xml"),
                ("rId5", "tags", "../tags/tag3.xml"),
                ("rId6", "oleObject", "../embeddings/oleObject1.bin"),
                ("rId7", "image", "../media/image1.emf"),
                ("rId8", "tags", "../tags/tag4.xml"),
            ])),
            ("ppt/tags/tag1.xml", THEIR_TAGS.into()),
            ("ppt/tags/tag2.xml", THEIR_TAGS.into()),
            ("ppt/tags/tag3.xml", THEIR_TAGS.into()),
            ("ppt/tags/tag4.xml", THEIR_TAGS.into()),
            ("ppt/charts/chart1.xml", "<c:chartSpace><c:v>42</c:v><c:externalData r:id=\"rId1\"/></c:chartSpace>".into()),
            ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "package", "../embeddings/book.xlsx")])),
            ("ppt/embeddings/book.xlsx", "SECRETBOOK".into()),
            ("ppt/embeddings/oleObject1.bin", "SECRETDATA".into()),
            ("ppt/media/image1.emf", "a small grey picture".into()),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
        ];
        add_types(&mut parts);
        parts
    }

    fn ids_of_theirs(bytes: &[u8]) -> Vec<String> {
        let found = thinkcell_shapes(bytes).unwrap();
        found.iter().map(|(_, xml)| attr(&xml[elements(xml, "p:cNvPr")[0].clone()], "id").unwrap().to_string()).collect()
    }

    #[test]
    fn think_cells_shapes_are_known_by_their_tag_also_in_a_group() {
        let bytes = deck(&thinkcell_deck());
        assert_eq!(ids_of_theirs(&bytes), ["2", "3", "4", "6"], "not the group, and nothing of the user");
        assert!(thinkcell_shapes(&deck(&full_deck())).unwrap().is_empty());
    }

    #[test]
    fn without_the_tick_their_parts_come_out_as_they_went_in() {
        let bytes = deck(&thinkcell_deck());
        let theirs = thinkcell_shapes(&bytes).unwrap();
        let all_but = SanitizeOptions { chart_data: false, ..Default::default() };
        let outs = [sanitize_pptx_bytes(&bytes, &all_but).unwrap().0, subset_pptx_bytes(&bytes, &[1]).unwrap()];
        for out in outs {
            assert_eq!(thinkcell_shapes(&out).unwrap(), theirs);
            for name in ["ppt/tags/tag1.xml", "ppt/tags/tag3.xml", "ppt/charts/chart1.xml", "ppt/embeddings/book.xlsx", "ppt/embeddings/oleObject1.bin", "ppt/media/image1.emf"] {
                assert_eq!(part(&out, name), part(&bytes, name), "{name}");
            }
        }
    }

    #[test]
    fn with_the_data_behind_charts_none_of_theirs_is_left() {
        let bytes = deck(&thinkcell_deck());
        let (out, report) = sanitize_pptx_bytes(&bytes, &SanitizeOptions { chart_data: true, ..off() }).unwrap();
        assert_eq!(report.chart_data_removed, 2);
        assert!(thinkcell_shapes(&out).unwrap().is_empty(), "plain shapes now");
        let out = unzip(&out);
        check(&out);
        for (name, xml) in &out {
            assert!(!xml.contains("SECRET") && !xml.contains("THINKCELL"), "{name}: {xml}");
        }
        let slide = &out["ppt/slides/slide1.xml"];
        assert!(slide.contains("Shape 2") && slide.contains("Shape 3") && slide.contains(">8.5<"), "{slide}");
        assert!(!slide.contains("Object 3"), "a hidden object shows nothing, so no picture stands in for it: {slide}");
    }

    #[test]
    fn a_damaged_object_of_theirs_never_stops_the_tool() {
        let mut parts = thinkcell_deck();
        for (name, xml) in &mut parts {
            match *name {
                "ppt/tags/tag1.xml" => *xml = "<p:tagLst><p:tag name=\"THINKCELLSHAPEDONOTDELETE\"".into(),
                "ppt/slides/slide1.xml" => *xml = xml.replace("r:id=\"rId3\"", "r:id=\"rId99\""),
                "ppt/slides/_rels/slide1.xml.rels" => *xml = xml.replace("oleObject1.bin", "gone.bin"),
                _ => {}
            }
        }
        let bytes = deck(&parts);
        assert!(thinkcell_shapes(&bytes).unwrap().iter().all(|(_, xml)| !xml.contains("Shape 3\"")), "a label that is not there is no label");
        for options in [SanitizeOptions::default(), off()] {
            sanitize_pptx_bytes(&bytes, &options).unwrap();
        }
        subset_pptx_bytes(&bytes, &[1]).unwrap();
    }

    #[test]
    fn percent_encoded_media_survives_and_sticky_media_and_titles_are_stripped() {
        let logo = "<p:pic><p:nvPicPr><p:cNvPr id=\"2\" name=\"Logo\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill></p:pic>";
        let sticky = "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"CC_STICKY_PIC\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId3\"/></p:blipFill></p:pic>";
        let mut parts = vec![
            ("_rels/.rels", rels(&[
                ("rId1", "officeDocument", "ppt/presentation.xml"),
                ("rId2", "extended-properties", "docProps/app.xml"),
            ])),
            ("docProps/app.xml", "<Properties><Company>Acme</Company><HeadingPairs><vt:vector/></HeadingPairs><TitlesOfParts>SECRETTITLE</TitlesOfParts></Properties>".into()),
            ("ppt/presentation.xml", "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/></p:sldIdLst></p:presentation>".into()),
            ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml")])),
            ("ppt/slides/slide1.xml", slide("", &format!("{logo}{sticky}"), "")),
            ("ppt/slides/_rels/slide1.xml.rels", rels(&[
                LAYOUT,
                ("rId2", "image", "../media/Company%20Logo.png"),
                ("rId3", "image", "../media/sticky-secret.png"),
            ])),
            ("ppt/media/Company Logo.png", "logo-bytes".into()),
            ("ppt/media/sticky-secret.png", "SECRETSTICKY".into()),
            ("ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout/>".into()),
        ];
        parts.insert(0, ("[Content_Types].xml", "<Types><Override PartName=\"/ppt/media/Company%20Logo.png\" ContentType=\"image/png\"/><Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"x\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"x\"/></Types>".into()));
        let raw = deck(&parts);

        // Subsetting keeps the percent-encoded logo intact.
        let sub = unzip(&subset_pptx_bytes(&raw, &[1]).unwrap());
        check(&sub);
        assert_eq!(sub.get("ppt/media/Company Logo.png").map(String::as_str), Some("logo-bytes"));
        assert!(sub["[Content_Types].xml"].contains("Company%20Logo.png"));

        // Sanitizing with stickies + metadata_pii (and 0 hidden slides) strips sticky media AND TitlesOfParts, while keeping Company Logo.png.
        let (clean, report) = sanitize_pptx_bytes(&raw, &SanitizeOptions { stickies: true, metadata_pii: true, ..off() }).unwrap();
        assert_eq!(report.stickies_removed, 1);
        assert_eq!(report.metadata_scrubbed, 1);
        let out = unzip(&clean);
        check(&out);
        assert_eq!(out.get("ppt/media/Company Logo.png").map(String::as_str), Some("logo-bytes"));
        assert!(!out.contains_key("ppt/media/sticky-secret.png"), "sticky media must be pruned");
        assert!(!out["ppt/slides/_rels/slide1.xml.rels"].contains("sticky-secret"));
        assert!(!out["docProps/app.xml"].contains("TitlesOfParts") && !out["docProps/app.xml"].contains("HeadingPairs"));
    }
}
