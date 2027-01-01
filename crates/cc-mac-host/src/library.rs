//! The Library: the ready-made slides for its panel. What goes between them is written down in
//! `artifacts/0-library/CONTRACT.md`.

use crate::arrange::tag;
use crate::chart_host::{readable_charts, stored_chart};
use crate::deck::cover_picture;
use crate::host::MacPowerPointHost;
use crate::layouts::picture;
use crate::parts::{Part, PartTag, TAG_PART};
use crate::storyline;
use cc_charts::figure::{frame_of, lines_of, Frame, Outline, Side, Spot};
use cc_charts::pattern::{self, Page};
use cc_charts::sequence::{extract_series_from_datasheet, SequenceChartKind};
use cc_charts::slides::{self, Slide};
use cc_charts::style::{Look, Style};
use cc_core::storyline::Section;
use cc_office_com::{HostError, OfficeHost};
use cc_ooxml::TAG_ELEMENT_ID;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Of the ready-made slides, in the order of the plan. A group without slides does not show.
const GROUPS: [(&str, &str); 10] = [
    ("start_end", "Start & End"),
    ("structure", "Structure"),
    ("text", "Text"),
    ("numbers", "Numbers"),
    ("compare", "Compare"),
    ("decide", "Decide"),
    ("plan", "Plan"),
    ("process", "Process"),
    ("people", "People"),
    ("diagrams", "Diagrams"),
];

/// What the user keeps: hearts, and what was used last.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    favorites: Vec<String>,
    last: Vec<String>,
}

/// The newest of *Last Used* stay.
const LAST_SHOWN: usize = 8;

pub(crate) static FILE: LazyLock<PathBuf> = LazyLock::new(|| crate::our_folder().unwrap_or_default().join("Library/library.json"));

impl Kept {
    /// A missing or damaged file is nothing kept.
    fn read(file: &Path) -> Kept {
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn write(&self, file: &Path) {
        let write = || {
            std::fs::create_dir_all(file.parent().unwrap_or(file))?;
            // First beside it: on a full disk the list from before would be gone.
            let draft = file.with_extension("draft");
            std::fs::write(&draft, serde_json::to_vec(self)?)?;
            std::fs::rename(draft, file)
        };
        if let Err(err) = write() {
            crate::write_log_line(&format!("event=keep_library ok=false err=\"{err}\""));
        }
    }

    fn heart(&mut self, id: &str, on: bool) {
        if !on {
            self.favorites.retain(|there| there != id);
        } else if slides::slide(id).is_some() && !self.favorites.iter().any(|there| there == id) {
            self.favorites.push(id.into());
        }
    }

    /// These stand first now, in their order.
    fn used(&mut self, ids: &[String]) {
        self.last.retain(|there| !ids.contains(there));
        self.last.splice(0..0, ids.iter().cloned());
        self.last.truncate(LAST_SHOWN);
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct List {
    theme: String,
    size: [f64; 2],
    ground: u32,
    groups: Vec<Group>,
    fits: Option<Fits>,
    favorites: Vec<String>,
    last: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Group {
    id: &'static str,
    title: &'static str,
    slides: Vec<Tile>,
}

#[derive(Debug, Serialize)]
struct Tile {
    id: &'static str,
    name: &'static str,
    words: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Fits {
    note: String,
    ids: Vec<&'static str>,
}

const CHARTS: [&str; 4] = ["chart-with-takeaway", "chart-with-table", "shares-over-time", "two-charts"];
const BLOCKS: [&str; 4] = ["columns-with-numbers", "three-columns", "points-with-takeaway", "summary-with-numbers"];
const PLANS: [&str; 3] = ["plan-with-milestones", "phases", "next-steps"];
// lean: the plan also names Columns with Icons, and four slides for a slide with only a title. None of them is made
// yet; add them here when they are.
const TEXT: [&str; 3] = ["two-columns", "three-columns", "text-table-with-tiles"];

/// What the selected slide holds, as far as *Fits This Slide* looks.
#[derive(Debug, Default)]
struct Seen {
    /// Categories of a chart of ours, and whether they read as years.
    chart: Option<(usize, bool)>,
    /// Lanes of a plan of ours.
    lanes: Option<usize>,
    /// Width and height of every other shape with words, but the title.
    blocks: Vec<(f64, f64)>,
    has_title: bool,
    /// A picture, a table, a drawing.
    has_more: bool,
}

fn is_year(category: &str) -> bool {
    let name = category.trim();
    let digits = name.trim_start_matches("FY").trim_end_matches(['A', 'E', 'F', 'B']);
    let is_short = digits.len() == 2 && name.starts_with("FY");
    let is_long = digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20"));
    (is_short || is_long) && digits.bytes().all(|b| b.is_ascii_digit())
}

fn counted(n: usize, what: &str) -> String {
    const WORDS: [&str; 13] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let number = WORDS.get(n).map_or_else(|| n.to_string(), |word| word.to_string());
    format!("{number} {what}{}", if n == 1 { "" } else { "s" })
}

fn fits(seen: &Seen) -> Option<Fits> {
    let near = |a: &(f64, f64), b: &(f64, f64)| (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0;
    let of_one_size = seen.blocks.iter().map(|a| seen.blocks.iter().filter(|b| near(a, b)).count()).filter(|n| (3..=5).contains(n)).max();
    let (note, ids): (String, &[&str]) = if let Some((categories, are_years)) = seen.chart {
        (if are_years { format!("a chart with {}", counted(categories, "year")) } else { "a chart".into() }, &CHARTS)
    } else if let Some(blocks) = of_one_size {
        (counted(blocks, "text block"), &BLOCKS)
    } else if let Some(lanes) = seen.lanes {
        (format!("a plan with {}", counted(lanes, "lane")), &PLANS)
    } else if !seen.blocks.is_empty() || (seen.has_title && seen.has_more) {
        ("some text".into(), &TEXT)
    } else {
        return None;
    };
    Some(Fits { note, ids: ids.to_vec() })
}

/// One entry of a picture: an outline, or one line of text in its box.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Shape {
    #[serde(skip_serializing_if = "Option::is_none")]
    rect: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    /// The ellipse in `rect`.
    #[serde(skip_serializing_if = "Option::is_none")]
    oval: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    segment: Option<[f64; 4]>,
    /// Two handles and the end of every step.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<Vec<[f64; 6]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fill: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dash: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_alpha: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gradient: Option<Run>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<i32>,
}

#[derive(Debug, Serialize)]
struct Run {
    from: [f64; 2],
    to: [f64; 2],
    /// Place, color and opacity.
    stops: Vec<(f64, u32, f64)>,
}

/// What the panel asks.
#[derive(Deserialize)]
#[serde(untagged)]
enum Question {
    Word(Word),
    Shapes { shapes: Vec<String> },
    Insert { insert: Vec<String> },
    Favorite { favorite: String, on: bool },
    /// The four of the Storyline, with `Word::Story`, see `storyline`.
    Read { read: Vec<Section> },
    Picture { picture: cc_core::storyline::Slide },
    Keep { keep: Vec<Section> },
    Make { after: usize, make: Vec<Section> },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Word {
    List,
    /// Of the panel *Map*.
    Maps,
    /// What the Storyline opens with.
    Story,
}

/// The answer to a question of the panel. `None` when PowerPoint does not say which deck and slide are in front, or the
/// question is not one of ours.
pub(crate) fn answer(host: &MacPowerPointHost, question: &[u8], file: &Path) -> Option<String> {
    let text = |answer: serde_json::Result<String>| answer.ok();
    let size = || host.slide_size().ok();
    match serde_json::from_slice(question).ok()? {
        Question::Word(Word::List) => {
            let fits = host.seen().ok().and_then(|seen| fits(&seen));
            text(serde_json::to_string(&list(host.deck_look(), size()?, fits, &Kept::read(file))))
        }
        Question::Word(Word::Maps) => text(serde_json::to_string(&crate::maps::list())),
        Question::Word(Word::Story) => storyline::or_error(host.story()),
        Question::Read { read } => Some(storyline::read(&read).to_string()),
        Question::Picture { picture } => storyline::or_error(host.story_picture(&picture).map(|shapes| serde_json::json!(shapes))),
        Question::Keep { keep } => storyline::or_error(host.keep_story(&keep).map(|()| serde_json::json!({ "kept": true }))),
        Question::Make { after, make } => storyline::or_error(host.make_story(after, &make).map(|said| serde_json::json!({ "said": said }))),
        Question::Shapes { shapes: ids } => text(serde_json::to_string(&shapes(&ids, host.deck_look(), size()?))),
        Question::Favorite { favorite, on } => {
            let mut kept = Kept::read(file);
            kept.heart(&favorite, on);
            kept.write(file);
            text(serde_json::to_string(&serde_json::json!({ "favorites": known(&kept.favorites) })))
        }
        Question::Insert { insert } => {
            // lean: PowerPoint may write the last keys of a text only after this, and Undo would then take them back
            // first. Put the insert off as `waiting::put_off` does for buttons if the live check shows it.
            host.leave_text();
            match host.insert_layouts(&insert) {
                Ok((first, last)) => {
                    let mut kept = Kept::read(file);
                    kept.used(&insert);
                    kept.write(file);
                    let name = insert.first().and_then(|id| slides::slide(id)).map_or("", |s| s.name.as_str());
                    let said = if first == last { format!("“{name}” is slide {first} now.") } else { format!("Slides {first} to {last} are new.") };
                    host.offer_undo(&said);
                    Some(format!(r#"{{"first":{first},"last":{last}}}"#))
                }
                Err(err) => {
                    crate::tell("library_insert", &err);
                    text(serde_json::to_string(&serde_json::json!({ "error": crate::reason(&err) })))
                }
            }
        }
    }
}

impl MacPowerPointHost {
    /// What is on the selected slide.
    fn seen(&self) -> Result<Seen, HostError> {
        let snap = self.selection_snapshot()?;
        let slide = self.current_slide()?;
        let title = slide.get_dispatch("Shapes").and_then(|shapes| shapes.get_dispatch("Title")).and_then(|title| title.get_u32("Id")).ok();
        let mut seen = Seen::default();
        // Our charts that still have a shape on the slide.
        let is_there = |id: &str| snap.shapes.iter().any(|shape| tag(shape, TAG_ELEMENT_ID) == Some(id));
        if let Some(pkg) = self.read_slide_package(snap.active_slide_id)? {
            for object in readable_charts(&pkg).filter(|o| is_there(&o.element_id)) {
                let Some((model, sheet)) = stored_chart(&pkg, &object.element_id) else { continue };
                if model.kind == SequenceChartKind::Gantt {
                    seen.lanes = Some((1..sheet.rows).filter(|r| !sheet.get_raw(*r, 0).trim().is_empty()).count());
                } else {
                    let categories = extract_series_from_datasheet(&sheet).categories;
                    seen.chart = seen.chart.or(Some((categories.len(), categories.iter().all(|c| is_year(c)))));
                }
            }
        }
        for shape in &snap.shapes {
            let part = tag(shape, TAG_PART).and_then(|tag| serde_json::from_str::<PartTag>(tag).ok()).map(|tag| tag.part);
            if tag(shape, TAG_ELEMENT_ID).is_some() || part == Some(Part::Source) {
                continue;
            }
            let has_words = shape.text.as_deref().is_some_and(|text| !text.trim().is_empty());
            if title == Some(shape.shape_id) || part == Some(Part::Title) {
                seen.has_title |= has_words;
            } else if has_words {
                seen.blocks.push((shape.bounds_pt.width, shape.bounds_pt.height));
            } else if !shape.has_text {
                seen.has_more = true;
            }
        }
        Ok(seen)
    }
}

/// Those of these ids that are slides here.
fn known(ids: &[String]) -> Vec<String> {
    ids.iter().filter(|id| slides::slide(id).is_some()).cloned().collect()
}

pub(crate) fn list(look: Look, size: (f64, f64), fits: Option<Fits>, kept: &Kept) -> List {
    let tile = |s: &'static Slide| Tile { id: &s.id, name: &s.name, words: &s.words };
    let groups = GROUPS.iter().map(|(id, title)| Group { id, title, slides: slides::SLIDES.iter().filter(|s| s.group == *title).map(tile).collect() });
    List {
        theme: look.id().into(),
        size: [size.0, size.1],
        ground: look.style().ground,
        groups: groups.filter(|g| !g.slides.is_empty()).collect(),
        fits,
        favorites: known(&kept.favorites),
        last: known(&kept.last),
    }
}

/// A slide of this size on its ground.
pub(crate) fn drawing(style: &Style, size: (f64, f64), ground: u32, spots: Vec<Spot>) -> Vec<Shape> {
    let mut out = vec![Shape { rect: Some([0.0, 0.0, size.0, size.1]), fill: Some(ground), ..Shape::default() }];
    for spot in spots {
        add_shapes(&mut out, &spot, style);
    }
    out
}

/// The pictures of these slides, in the theme and size of the deck. What is not known is left out.
fn shapes(ids: &[String], look: Look, size: (f64, f64)) -> BTreeMap<&'static str, Vec<Shape>> {
    let style = look.style();
    let drawn = |ground, spots| drawing(style, size, ground, spots);
    let of = |file: &'static Slide| (file.id.as_str(), drawn(style.ground, picture(file, look, size)));
    let mut all: BTreeMap<_, _> = ids.iter().filter_map(|id| slides::slide(id)).map(of).collect();
    // The pane behind the Library button shows it beside the layouts. It has no file.
    if ids.iter().any(|id| id == "title-slide") {
        all.insert("title-slide", drawn(pattern::ground(style, Page::Title), cover_picture(look, size)));
    }
    all
}

/// To a hundredth of a point.
fn near(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn four(f: Frame) -> [f64; 4] {
    [f.x, f.y, f.width, f.height].map(near)
}

/// What one shape of a picture becomes: its outline, when there is something to see, and its lines of text.
// lean: a turn and the ends of a line are left out, as no slide has them; a test says when one does.
fn add_shapes(out: &mut Vec<Shape>, spot: &Spot, style: &Style) {
    let mut shape = Shape { fill: spot.fill, ..Shape::default() };
    if let Some(line) = spot.line {
        shape.line = Some(line.rgb);
        shape.line_weight = Some(near(line.weight_pt));
        shape.dash = line.is_dashed.then_some([4.0, 3.0]);
        shape.line_alpha = (line.clear > 0.0).then(|| near(1.0 - line.clear));
    }
    if let Some(gradient) = &spot.gradient {
        // Across the box of the shape, as PowerPoint lays one that does not bend with it.
        let f = frame_of(&spot.outline);
        let (sin, cos) = gradient.angle.to_radians().sin_cos();
        let half = (f.width * cos.abs() + f.height * sin.abs()) / 2.0;
        let (x, y) = (f.x + f.width / 2.0, f.y + f.height / 2.0);
        shape.gradient = Some(Run {
            from: [x - half * cos, y - half * sin].map(near),
            to: [x + half * cos, y + half * sin].map(near),
            stops: gradient.stops.iter().map(|s| (near(s.at), s.rgb, near(1.0 - s.transparency))).collect(),
        });
    }
    // A box that only holds text is not drawn.
    let is_seen = shape.fill.is_some() || shape.line.is_some() || shape.gradient.is_some();
    match &spot.outline {
        Outline::Rounded { frame, radius } => {
            shape.rect = Some(four(*frame));
            shape.radius = (*radius > 0.0).then(|| near(*radius));
        }
        Outline::Oval(frame) => (shape.rect, shape.oval) = (Some(four(*frame)), Some(true)),
        Outline::Path { steps, is_closed } => match steps.as_slice() {
            [[_, _, from], [one, two, to]] if !is_closed && one == from && two == to => shape.segment = Some([from.0, from.1, to.0, to.1].map(near)),
            _ => {
                shape.path = Some(steps.iter().map(|[a, b, c]| [a.0, a.1, b.0, b.1, c.0, c.1].map(near)).collect());
                shape.open = (!is_closed).then_some(true);
            }
        },
    }
    if is_seen {
        out.push(shape);
    }
    let Some(text) = &spot.text else { return };
    let align = match text.side {
        Side::Left => 1,
        Side::Middle => 2,
        Side::Right => 3,
    };
    for (top, line, p) in lines_of(text) {
        if line.is_empty() {
            continue;
        }
        // As PowerPoint gets it: the strong cut of the theme by its name, or bold where it has none.
        // lean: numbers in a third font of a theme are shown in one of these two.
        let (font, bold) = match (p.is_strong, style.font_strong != style.font) {
            (true, true) => (&style.font_strong, false),
            (is_strong, _) => (&style.font, is_strong),
        };
        out.push(Shape {
            rect: Some([text.room.x, top, text.room.width, p.size_pt * 1.2].map(near)),
            text: Some(line),
            size: Some(p.size_pt),
            font: Some(font.clone()),
            color: Some(p.rgb),
            bold: Some(bold),
            align: Some(align),
            ..Shape::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use serde_json::{json, Value};

    /// Also the real answers beside the contract, with `CC_PICTURES` set.
    fn written(name: &str, answer: impl Serialize) -> Value {
        let answer = serde_json::to_value(answer).unwrap();
        if let Ok(folder) = std::env::var("CC_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string(&answer).unwrap()).unwrap();
        }
        answer
    }

    fn ids(of: &[&str]) -> Vec<String> {
        of.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn the_list_has_every_slide_once_in_the_groups_of_the_plan() {
        let kept = Kept { favorites: ids(&["phases", "gone"]), last: ids(&["team", "funnel"]) };
        let list = written("list", list(Look::HOUSE, (960.0, 540.0), Some(Fits { note: "a title".into(), ids: vec!["contact"] }), &kept));
        assert_eq!((&list["theme"], &list["size"], &list["ground"]), (&json!("house"), &json!([960.0, 540.0]), &json!(Look::HOUSE.style().ground)));
        let groups = list["groups"].as_array().unwrap();
        let order: Vec<&str> = groups.iter().map(|g| g["id"].as_str().unwrap()).collect();
        assert_eq!(order, GROUPS.map(|g| g.0), "every group has slides by now");
        let mut there: Vec<&str> = groups.iter().flat_map(|g| g["slides"].as_array().unwrap()).map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(there.len(), slides::SLIDES.len(), "no slide is in a group that the Library does not have");
        there.sort_unstable();
        there.dedup();
        assert_eq!(there.len(), slides::SLIDES.len());
        assert_eq!(groups[0]["slides"][0], json!({ "id": "contact", "name": "Contact", "words": "end people address" }));
        // A heart on a slide that is not here any more stays in the file, and out of the list.
        assert_eq!((&list["favorites"], &list["last"]), (&json!(["phases"]), &json!(["team", "funnel"])));
        assert_eq!(list["fits"], json!({ "note": "a title", "ids": ["contact"] }));
    }

    #[test]
    fn the_shapes_of_a_slide_are_those_of_the_preview_with_a_few_more() {
        let size = (960.0, 540.0);
        let all: Vec<String> = slides::SLIDES.iter().map(|s| s.id.clone()).collect();
        let answer = serde_json::to_value(shapes(&all, Look::HOUSE, size)).unwrap();
        assert_eq!(answer.as_object().unwrap().len(), slides::SLIDES.len());
        for (id, shapes) in answer.as_object().unwrap() {
            let shapes = shapes.as_array().unwrap();
            assert_eq!(shapes[0], json!({ "rect": [0.0, 0.0, 960.0, 540.0], "fill": Look::HOUSE.style().ground }), "{id}: the slide first");
            for shape in shapes {
                let has = |key: &str| shape.get(key).is_some();
                assert_eq!(["rect", "segment", "path"].iter().filter(|key| has(key)).count(), 1, "{id}: {shape}");
                assert!(!(has("oval") || has("radius") || has("text")) || has("rect"), "{id}: {shape}");
                assert!(!has("open") || has("path"), "{id}: {shape}");
                if let Some(gradient) = shape.get("gradient") {
                    assert!(["from", "to", "stops"].iter().all(|key| gradient.get(key).is_some()), "{id}: {shape}");
                }
                if let Some(text) = shape.get("text") {
                    assert!(!has("fill") && !has("line"), "{id}: {shape}");
                    assert!(!text.as_str().unwrap().is_empty() && !text.as_str().unwrap().contains(['\r', '\n']), "{id}: one line");
                    for key in ["size", "font", "color", "bold", "align"] {
                        assert!(has(key), "{id}: no {key} in {shape}");
                    }
                } else {
                    assert!(has("fill") || has("line") || has("gradient"), "{id}: nothing to see in {shape}");
                }
            }
        }
        // One of each: a chart, a table, the steps, the loop, the plan, key figures.
        for id in ["stacked-columns", "next-steps", "three-steps", "loop", "plan-with-milestones", "three-key-figures"] {
            let one = written(&format!("shapes-{id}"), shapes(&ids(&[id, "no-such-slide"]), Look::HOUSE, size));
            assert_eq!(one.as_object().unwrap().keys().collect::<Vec<_>>(), [id]);
        }
        written("shapes-loop-slate", shapes(&ids(&["loop"]), Look::SLATE, size));
    }

    /// The title slide has no file: its picture is that of its layout.
    #[test]
    fn the_pane_has_a_picture_of_the_title_slide_in_every_theme() {
        use cc_charts::pattern::{ground, Page};
        for (look, size) in Look::ALL.into_iter().flat_map(|look| [(look, (960.0, 540.0)), (look, (720.0, 540.0))]) {
            let answer = serde_json::to_value(shapes(&ids(&["title-slide", "two-columns"]), look, size)).unwrap();
            assert_eq!(answer.as_object().unwrap().len(), 2);
            let shapes = answer["title-slide"].as_array().unwrap();
            assert_eq!(shapes[0], json!({ "rect": [0.0, 0.0, size.0, size.1], "fill": ground(look.style(), Page::Title) }), "{}", look.id());
            let texts: Vec<&str> = shapes.iter().filter_map(|s| s["text"].as_str()).collect();
            assert_eq!(texts, ["Title Slide", "Subtitle"], "{}", look.id());
            assert!(shapes.len() > 3, "{}: no drawing of the theme", look.id());
        }
    }

    /// Neither is sent to the panel.
    #[test]
    fn no_slide_has_a_turned_shape_or_a_line_with_an_arrow_or_a_dot() {
        for (file, look) in slides::SLIDES.iter().flat_map(|file| Look::ALL.map(|look| (file, look))) {
            for spot in picture(file, look, (960.0, 540.0)) {
                assert!(spot.turn == 0.0 && spot.line.is_none_or(|line| line.ends == [cc_charts::figure::End::Plain; 2]), "{} {}: {}", file.id, look.id(), spot.name);
            }
        }
    }

    #[test]
    fn hearts_and_the_last_used_are_kept() {
        let file = std::env::temp_dir().join(format!("cc-library-{}/Library/library.json", std::process::id()));
        let mut kept = Kept::read(&file);
        assert_eq!(kept, Kept::default(), "no file yet");
        for (id, on) in [("phases", true), ("team", true), ("phases", true), ("no-such-slide", true), ("phases", false), ("loop", true)] {
            kept.heart(id, on);
        }
        assert_eq!(kept.favorites, ["team", "loop"]);
        kept.used(&ids(&["contact", "team", "phases", "loop", "funnel", "pyramid", "two-by-two"]));
        kept.used(&ids(&["next-steps", "team", "pyramid"]));
        // The newest first, each once, and eight at most.
        assert_eq!(kept.last, ["next-steps", "team", "pyramid", "contact", "phases", "loop", "funnel", "two-by-two"]);
        kept.used(&ids(&["recommendation"]));
        assert_eq!(kept.last.len(), 8);
        kept.write(&file);
        assert_eq!(Kept::read(&file), kept);
        std::fs::write(&file, "half a fi").unwrap();
        assert_eq!(Kept::read(&file), Kept::default());
        std::fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn fits_this_slide_says_what_it_saw_and_names_slides_that_are_here() {
        let note = |seen: Seen| fits(&seen).map(|f| (f.note, f.ids));
        let title = || Seen { has_title: true, ..Seen::default() };
        let chart = |categories| Seen { chart: Some(categories), lanes: Some(4), ..title() };
        assert_eq!(note(chart((4, true))).unwrap(), ("a chart with four years".into(), vec!["chart-with-takeaway", "chart-with-table", "shares-over-time", "two-charts"]));
        assert_eq!(note(chart((13, false))).unwrap().0, "a chart");
        let boxes = |sizes: &[(f64, f64)]| Seen { blocks: sizes.to_vec(), ..title() };
        let (card, head) = ((200.0, 150.0), (200.0, 30.0));
        assert_eq!(
            note(boxes(&[head, head, head, card, (201.0, 152.0), card])).unwrap(),
            ("three text blocks".into(), vec!["columns-with-numbers", "three-columns", "points-with-takeaway", "summary-with-numbers"])
        );
        assert_eq!(note(Seen { lanes: Some(1), ..title() }).unwrap(), ("a plan with one lane".into(), vec!["plan-with-milestones", "phases", "next-steps"]));
        let text = ("some text".into(), vec!["two-columns", "three-columns", "text-table-with-tiles"]);
        for seen in [boxes(&[card, card]), boxes(&[head; 6]), Seen { has_more: true, ..title() }] {
            assert_eq!(note(seen).unwrap(), text);
        }
        // The slides for a slide with only a title are not made yet, and a picture without a word says nothing.
        for seen in [title(), Seen { has_more: true, ..Seen::default() }, Seen::default()] {
            assert_eq!(note(seen), None);
        }
        for id in CHARTS.iter().chain(&BLOCKS).chain(&PLANS).chain(&TEXT) {
            assert!(slides::slide(id).is_some(), "{id}");
        }
        assert!(["FY24", "FY27E", "2026", "1999F"].iter().all(|c| is_year(c)) && !["Q1", "2500", "24", "US", ""].iter().any(|c| is_year(c)));
    }

    #[test]
    fn several_slides_go_in_one_after_another_as_one_step() {
        // The focus is in the slide list, ViewType 11.
        const DECK: &[(&str, i32)] = &[("Count", 2), ("SlideIndex", 3), ("SlideID", 7), ("Id", 5), ("ViewType", 11), ("Type", 2), ("SlideWidth", 960), ("SlideHeight", 540), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9), ("Visible", 0), ("Size", 1), ("RGB", 1), ("Bold", 1), ("Underline", 1), ("Alignment", 1), ("FirstSlideNumber", 1)];
        let file = std::env::temp_dir().join(format!("cc-library-insert-{}/library.json", std::process::id()));
        crate::overlay_bridge::tests::NOTES.take();
        let (calls, answers) = with_fake(None, DECK, |app| {
            fake_says(DECK, &[("Name", "Title 1"), ("FullName", "/a.pptx")]);
            let host = fake_host(app);
            let ask = |question: &str| answer(&host, question.as_bytes(), &file);
            [ask(r#"{"insert":["contact","no-such-slide"]}"#), ask(r#"{"insert":[]}"#), ask(r#"{"insert":["two-columns","three-columns"]}"#)]
        });
        assert!(answers[0].as_deref().unwrap().starts_with(r#"{"error":"#) && answers[1].as_deref().unwrap().starts_with(r#"{"error":"#), "{answers:?}");
        assert_eq!(answers[2].as_deref().unwrap(), r#"{"first":4,"last":5}"#);
        let added: Vec<f64> = calls.iter().filter(|c| c.0 == "AddSlide").map(|c| c.1[0]).collect();
        assert_eq!(added, [4.0, 5.0], "nothing for a list with an unknown slide in it");
        let at = |name: &str| calls.iter().position(|c| c.0 == name);
        assert!(at("Activate") < at("AddSlide") && at("Activate").is_some(), "the slide pane has the focus first");
        assert!(!calls[at("AddSlide").unwrap()..].iter().any(|c| c.0 == "Select"), "nothing on a new slide gets selected");
        assert_eq!(times(&calls, "Run"), 1, "one undo step");
        assert_eq!(Kept::read(&file).last, ["two-columns", "three-columns"]);
        let notes = crate::overlay_bridge::tests::NOTES.take();
        assert_eq!(notes.last().unwrap(), "1 Slides 4 to 5 are new. [Undo: undo]", "{notes:?}");
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
