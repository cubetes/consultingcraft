//! Reads think-cell's charts from a deck: numbers and colors from the chart part that PowerPoint draws, names from the
//! texts around it. think-cell's hidden object and the workbooks are never opened.

use crate::axes::AxisSettings;
use crate::legend::{LegendSettings, NAME_X, ROW_H};
use crate::sequence::{extract_series_from_datasheet, LabelContentMode, NumberFormatKind, SequenceChartKind as Kind, SequenceChartModel, PART_DOWN, PART_FIRST, PART_TOTAL, PART_UP};
use cc_core::ooxml::{attr, elements, has_thinkcell_tag, Deck};
use cc_datasheet::{formula::format_number, Datasheet};
use cc_ooxml::persistence::RectPtBaseline;
use cc_ooxml::xlsx::xml_unescape;
use std::ops::Range;

/// On a copy of a slide that keeps the originals of charts that were converted on it.
pub const TAG_ORIGINALS: &str = "CC_ORIGINALS";

/// A chart of think-cell in a deck, and what it would become.
pub struct Found {
    /// Its place in the deck, from 1.
    pub slide: usize,
    pub slide_id: u32,
    /// The frame that holds its numbers.
    pub shape_id: u32,
    /// Empty when the chart has none of its own.
    pub title: String,
    /// The shapes that make up the chart, the frame of its numbers included.
    pub shapes: Vec<u32>,
    /// On a copy of a slide that keeps the originals of converted charts.
    pub is_kept: bool,
    /// Ours, or in one sentence why it stays as it is.
    pub chart: Result<Converted, String>,
}

/// A chart ready to be drawn as one of ours.
pub struct Converted {
    pub model: SequenceChartModel,
    pub sheet: Datasheet,
    /// Cells of the sheet that were guessed: row and column.
    pub guessed: Vec<(usize, usize)>,
}

type Rect = RectPtBaseline;

const UNREADABLE: &str = "The numbers of this chart cannot be read.";
const BROKEN_WATERFALL: &str = "The bars of this waterfall do not follow one another, perhaps because of a break in the axis.";

/// How something is filled, or a line drawn.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Usual,
    Nothing,
    Color(u32),
}

struct Shape {
    id: u32,
    at: Rect,
    /// The words on it, paragraphs with a space between.
    words: String,
    /// The sizes its runs have written on them, or else that of its list style; in hundredths of a point.
    sizes: Vec<u32>,
    paint: Paint,
    theirs: bool,
    /// The link to the chart part, for a frame with a chart.
    chart: Option<String>,
}

struct Slide {
    number: usize,
    id: u32,
    is_kept: bool,
    part: String,
    shapes: Vec<Shape>,
    theme: Vec<(&'static str, u32)>,
}

/// How many charts of think-cell the deck has. Quick: only its tags and the slides that have some are read.
pub fn count(bytes: &[u8]) -> Result<usize, String> {
    let slides = slides(&mut Deck::open(bytes)?, false);
    Ok(slides.iter().map(|slide| frames(slide).count()).sum())
}

/// Each chart of think-cell, in the order of the slides.
pub fn charts(bytes: &[u8]) -> Result<Vec<Found>, String> {
    let mut deck = Deck::open(bytes)?;
    let mut found = Vec::new();
    for slide in slides(&mut deck, true) {
        let links = deck.links(&slide.part);
        let mut all: Vec<&Shape> = frames(&slide).collect();
        all.sort_by(|a, b| a.at.left.total_cmp(&b.at.left));
        let mut keys = keys(&slide);
        for (i, frame) in all.iter().enumerate() {
            let members: Vec<&Shape> = slide.shapes.iter().filter(|s| s.theirs && s.chart.is_none() && nearest(&all, s) == Some(i)).collect();
            // Where a key is repeated, the closest one counts.
            keys.sort_by(|a, b| far(frame.at, a.text).total_cmp(&far(frame.at, b.text)));
            let part = links.iter().find(|l| Some(&l.0) == frame.chart.as_ref()).and_then(|l| deck.xml(&l.2));
            let read = part.ok_or(UNREADABLE).and_then(|xml| read_chart(&xml, &slide.theme));
            let mut title = read.as_ref().map(|chart| chart.title.clone()).unwrap_or_default();
            if title.is_empty() {
                // A text of its own at the top of the frame.
                let is_title = |s: &&&Shape| !s.words.is_empty() && number(&s.words).is_none() && !keys.iter().any(|k| k.text.id == s.id);
                let top = members.iter().filter(is_title).filter(|s| mid_y(s.at) < frame.at.top + frame.at.height / 10.0);
                title = top.min_by(|a, b| a.at.top.total_cmp(&b.at.top)).map_or_else(String::new, |s| s.words.clone());
            }
            let chart = match read {
                Ok(chart) => convert(frame, &members, &keys, chart, &title),
                Err(why) => Err(why.to_string()),
            };
            let title = chart.as_ref().map_or(title, |c| c.model.title.clone());
            let mut shapes: Vec<u32> = members.iter().map(|s| s.id).chain([frame.id]).collect();
            shapes.sort_unstable();
            found.push(Found { slide: slide.number, slide_id: slide.id, shape_id: frame.id, title, shapes, is_kept: slide.is_kept, chart });
        }
    }
    Ok(found)
}

fn frames(slide: &Slide) -> impl Iterator<Item = &Shape> {
    slide.shapes.iter().filter(|s| s.theirs && s.chart.is_some())
}

/// The frame a shape belongs to: the one it is in or closest to, if it is close to any.
fn nearest(frames: &[&Shape], shape: &Shape) -> Option<usize> {
    let close = frames.iter().enumerate().map(|(i, f)| (i, far(f.at, shape), 40f64.max(0.3 * f.at.width.max(f.at.height)))).filter(|(_, far, most)| far <= most);
    close.min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
}

/// How far the middle of a shape is from a frame: nothing when it is inside.
fn far(f: Rect, shape: &Shape) -> f64 {
    outside(mid_x(shape.at), f.left, f.width).hypot(outside(mid_y(shape.at), f.top, f.height))
}

/// How far `x` lies before or after the stretch that begins at `from`.
fn outside(x: f64, from: f64, length: f64) -> f64 {
    (from - x).max(x - from - length).max(0.0)
}

/// A text beside a square or a short line of a color, as in a key. A key serves all the charts of its slide.
#[derive(Clone, Copy)]
struct Key<'a> {
    text: &'a Shape,
    color: u32,
    mark: Rect,
}

fn keys(slide: &Slide) -> Vec<Key<'_>> {
    // Upright ticks are lines too, and are no key.
    let swatches: Vec<&Shape> = slide.shapes.iter().filter(|s| s.theirs && s.words.is_empty() && (4.0..=24.0).contains(&s.at.width) && s.at.height <= 24.0).collect();
    let keyed = |text| {
        let mark = square(&swatches, text)?;
        match mark.paint {
            Paint::Color(color) => Some(Key { text, color, mark: mark.at }),
            _ => None,
        }
    };
    slide.shapes.iter().filter(|s| s.theirs && !s.words.is_empty()).filter_map(keyed).collect()
}

fn mid_x(at: Rect) -> f64 {
    at.left + at.width / 2.0
}

fn mid_y(at: Rect) -> f64 {
    at.top + at.height / 2.0
}

// ---- The slides ----

/// The slides with shapes of think-cell.
fn slides(deck: &mut Deck, with_colors: bool) -> Vec<Slide> {
    let mut found = Vec::new();
    for (i, (id, part)) in deck.slides().into_iter().enumerate() {
        let links = deck.links(&part);
        let tags: Vec<&str> = links.iter().filter(|l| l.1.ends_with("/tags") && deck.xml(&l.2).is_some_and(|xml| has_thinkcell_tag(&xml))).map(|l| l.0.as_str()).collect();
        if tags.is_empty() {
            continue;
        }
        let is_ours = |xml: String| elements(&xml, "p:tag").into_iter().any(|r| attr(&xml[r], "name") == Some(TAG_ORIGINALS));
        let is_kept = links.iter().any(|l| l.1.ends_with("/tags") && deck.xml(&l.2).is_some_and(is_ours));
        let Some(xml) = deck.xml(&part) else { continue };
        let theme = if with_colors { theme(deck, &part) } else { Vec::new() };
        let shapes = shapes(&xml, &tags, &theme);
        found.push(Slide { number: i + 1, id: id.parse().unwrap_or_default(), is_kept, part, shapes, theme });
    }
    found
}

/// The colors of the theme behind a slide, by their names.
fn theme(deck: &mut Deck, slide: &str) -> Vec<(&'static str, u32)> {
    let mut part = slide.to_string();
    for kind in ["/slideLayout", "/slideMaster", "/theme"] {
        let Some(next) = deck.links(&part).into_iter().find(|l| l.1.ends_with(kind)) else { return Vec::new() };
        part = next.2;
    }
    let xml = deck.xml(&part).unwrap_or_default();
    let scheme = first(&xml, "a:clrScheme");
    let names = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
    let rgb = |name: &str| {
        let color = first(scheme, &format!("a:{name}"));
        let written = attr(first(color, "a:srgbClr"), "val").or_else(|| attr(first(color, "a:sysClr"), "lastClr"))?;
        u32::from_str_radix(written, 16).ok()
    };
    names.iter().filter_map(|name| Some((*name, rgb(name)?))).collect()
}

/// Where the shapes of a group lie on the slide.
#[derive(Clone, Copy)]
struct Map {
    x: f64,
    y: f64,
    by_x: f64,
    by_y: f64,
}

impl Map {
    fn apply(self, at: Rect) -> Rect {
        Rect { left: self.x + at.left * self.by_x, top: self.y + at.top * self.by_y, width: at.width * self.by_x, height: at.height * self.by_y }
    }

    /// The same for the shapes of a group inside this one.
    fn within(self, xfrm: &str) -> Map {
        let Some(at) = rect(xfrm) else { return self };
        let of = |name, key| attr(first(xfrm, name), key).and_then(|v| v.parse::<f64>().ok()).map(|v| v / 12700.0);
        let (by_x, by_y) = (of("a:chExt", "cx").map_or(1.0, |w| at.width / w.max(0.01)), of("a:chExt", "cy").map_or(1.0, |h| at.height / h.max(0.01)));
        let (x, y) = (at.left - of("a:chOff", "x").unwrap_or(at.left) * by_x, at.top - of("a:chOff", "y").unwrap_or(at.top) * by_y);
        Map { x: self.x + x * self.by_x, y: self.y + y * self.by_y, by_x: self.by_x * by_x, by_y: self.by_y * by_y }
    }
}

fn rect(xfrm: &str) -> Option<Rect> {
    let of = |name, key| attr(first(xfrm, name), key)?.parse::<f64>().ok().map(|v| v / 12700.0);
    Some(Rect { left: of("a:off", "x")?, top: of("a:off", "y")?, width: of("a:ext", "cx")?, height: of("a:ext", "cy")? })
}

/// Every shape that can be seen, also one in a group. `tags` are the links to tags of think-cell.
fn shapes(xml: &str, tags: &[&str], theme: &[(&str, u32)]) -> Vec<Shape> {
    let mut all: Vec<(Range<usize>, &str)> = ["p:sp", "p:cxnSp", "p:pic", "p:grpSp", "p:graphicFrame"].iter().flat_map(|n| elements(xml, n).into_iter().map(move |r| (r, *n))).collect();
    all.sort_by_key(|a| a.0.start);
    // The groups around the shape at hand: where each ends, where it puts its shapes, and whether it is theirs.
    let mut groups: Vec<(usize, Map, bool)> = Vec::new();
    let mut found = Vec::new();
    for (range, name) in all {
        groups.retain(|g| g.0 > range.start);
        let one = &xml[range.clone()];
        let (map, mut theirs) = groups.last().map_or((Map { x: 0.0, y: 0.0, by_x: 1.0, by_y: 1.0 }, false), |g| (g.1, g.2));
        let own = first(one, "p:nvPr");
        theirs |= elements(own, "p:tags").into_iter().any(|r| attr(&own[r], "r:id").is_some_and(|id| tags.contains(&id)));
        if name == "p:grpSp" {
            groups.push((range.end, map.within(first(first(one, "p:grpSpPr"), "a:xfrm")), theirs));
            continue;
        }
        let head = first(one, "p:cNvPr");
        let is_frame = name == "p:graphicFrame";
        let Some(at) = rect(first(one, if is_frame { "p:xfrm" } else { "a:xfrm" })) else { continue };
        if attr(head, "hidden") == Some("1") {
            continue;
        }
        let paragraph = |p: &str| {
            let breaks = elements(p, "a:br").into_iter().map(|r| (r.start, " ".to_string()));
            let texts = elements(p, "a:t").into_iter().map(|r| (r.start, xml_unescape(inner(&p[r]))));
            let mut runs: Vec<(usize, String)> = breaks.chain(texts).collect();
            runs.sort_by_key(|run| run.0);
            runs.into_iter().map(|run| run.1).collect::<String>()
        };
        let body = first(one, "p:txBody");
        let size_of = |xml: &str| attr(xml, "sz").and_then(|v| v.parse::<u32>().ok());
        let mut sizes: Vec<u32> = elements(body, "a:rPr").into_iter().filter_map(|r| size_of(&body[r])).collect();
        if sizes.is_empty() && body.contains("<a:t>") {
            sizes.extend(size_of(first(first(first(body, "a:lstStyle"), "a:lvl1pPr"), "a:defRPr")));
        }
        let words = elements(body, "a:p").into_iter().map(|r| paragraph(&body[r])).collect::<Vec<_>>().join(" ");
        // What newer PowerPoints draw stands there twice: as it is, and for older ones.
        let id = attr(head, "id").and_then(|v| v.parse().ok()).unwrap_or_default();
        if found.iter().any(|f: &Shape| f.id == id) {
            continue;
        }
        let look = first(one, "p:spPr");
        found.push(Shape {
            id,
            at: map.apply(at),
            words: words.split_whitespace().collect::<Vec<_>>().join(" "),
            sizes,
            // A line has its color in its outline.
            paint: match name {
                "p:cxnSp" => paint(first(look, "a:ln"), theme),
                _ => paint(&without(look, "a:ln"), theme),
            },
            theirs,
            chart: attr(first(one, "c:chart"), "r:id").filter(|_| is_frame).map(str::to_string),
        });
    }
    found
}

fn first<'a>(xml: &'a str, name: &str) -> &'a str {
    elements(xml, name).into_iter().next().map_or("", |r| &xml[r])
}

/// What stands between the start and the end of an element.
fn inner(element: &str) -> &str {
    match (element.find('>'), element.rfind("</")) {
        (Some(from), Some(to)) if from < to => &element[from + 1..to],
        _ => "",
    }
}

fn without(xml: &str, name: &str) -> String {
    let mut rest = xml.to_string();
    if let Some(r) = elements(xml, name).into_iter().next() {
        rest.replace_range(r, "");
    }
    rest
}

/// The first fill that is written here, with the colors of the theme.
fn paint(xml: &str, theme: &[(&str, u32)]) -> Paint {
    let fills = ["a:noFill", "a:solidFill", "a:gradFill"];
    let Some((range, name)) = fills.iter().filter_map(|n| Some((elements(xml, n).into_iter().next()?, *n))).min_by_key(|f| f.0.start) else { return Paint::Usual };
    if name == "a:noFill" {
        return Paint::Nothing;
    }
    let fill = &xml[range];
    let hex = |written: Option<&str>| written.and_then(|v| u32::from_str_radix(v, 16).ok());
    let scheme = first(fill, "a:schemeClr");
    let named = attr(scheme, "val").map(|name| match name {
        "tx1" => "dk1",
        "bg1" => "lt1",
        "tx2" => "dk2",
        "bg2" => "lt2",
        name => name,
    });
    let color = hex(attr(first(fill, "a:srgbClr"), "val"))
        .or_else(|| hex(attr(first(fill, "a:sysClr"), "lastClr")))
        .or_else(|| theme.iter().find(|c| Some(c.0) == named).map(|c| lit(c.1, scheme)));
    color.map_or(Paint::Usual, Paint::Color)
}

/// A color of the theme made lighter or darker, as PowerPoint does with `lumMod` and `lumOff`.
fn lit(rgb: u32, scheme: &str) -> u32 {
    let share = |name| attr(first(scheme, name), "val").and_then(|v| v.parse::<f64>().ok()).map(|v| v / 100_000.0);
    let (times, plus) = (share("a:lumMod").unwrap_or(1.0), share("a:lumOff").unwrap_or(0.0));
    let parts = [16, 8, 0].map(|shift| f64::from((rgb >> shift) & 255) / 255.0);
    let (low, high) = (parts.iter().copied().fold(1.0, f64::min), parts.iter().copied().fold(0.0, f64::max));
    let light = (low + high) / 2.0;
    let wanted = (light * times + plus).clamp(0.0, 1.0);
    // The same hue and saturation at another lightness.
    let room = |l: f64| 1.0 - (2.0 * l - 1.0).abs();
    let stretch = if room(light) > 0.0 { room(wanted) / room(light) } else { 0.0 };
    let turned = parts.map(|v| ((wanted + (v - light) * stretch).clamp(0.0, 1.0) * 255.0).round() as u32);
    turned[0] << 16 | turned[1] << 8 | turned[2]
}

// ---- The chart part ----

struct Series {
    paint: Paint,
    /// Points with a color of their own.
    own: Vec<(usize, Paint)>,
    values: Vec<Option<f64>>,
    /// Across, for points.
    xs: Vec<Option<f64>>,
    sizes: Vec<Option<f64>>,
    name: Option<String>,
    /// Drawn with a line of its own.
    lined: bool,
    /// Its labels are shown.
    labelled: bool,
    /// Whether they stand at the outside end, where the part says where.
    outside: Option<bool>,
    /// Whether they stand in the middle.
    centered: Option<bool>,
    /// The points with a label, and how far each was moved, as shares of the frame across and down.
    shown: Vec<(usize, f64, f64)>,
    /// How they write a number: before, after, decimals and the power of ten they count in.
    format: Option<(String, String, u8, u8)>,
    /// Labels typed over by hand.
    typed: Vec<(usize, String)>,
}

impl Series {
    fn paint_at(&self, point: usize) -> Paint {
        self.own.iter().find(|own| own.0 == point).map_or(self.paint, |own| own.1)
    }
}

/// How a value axis is drawn.
#[derive(Clone, Copy, Default)]
struct Drawn {
    labels: bool,
    grid: bool,
    line: bool,
    step: Option<f64>,
}

fn drawn_axis(axis: &str) -> Drawn {
    let is_there = val(axis, "c:delete") != Some("1");
    let grid = elements(axis, "c:majorGridlines").into_iter().next().map(|r| &axis[r]);
    let own = without(&without(axis, "c:majorGridlines"), "c:title");
    let unseen = |xml: &str| paint(first(xml, "a:ln"), &[]) == Paint::Nothing;
    Drawn {
        labels: is_there && val(axis, "c:tickLblPos") != Some("none"),
        grid: grid.is_some_and(|grid| !unseen(grid)),
        line: is_there && !unseen(first(&own, "c:spPr")),
        step: val(axis, "c:majorUnit").and_then(|v| v.parse().ok()),
    }
}

/// What the chart part that PowerPoint draws says.
struct Chart {
    /// `barChart`, `lineChart`, `scatterChart` or `bubbleChart`.
    tag: &'static str,
    horizontal: bool,
    grouping: String,
    gap: u16,
    series: Vec<Series>,
    /// Names of the categories, where the part has them.
    names: Vec<String>,
    /// Where the categories stand across the plot, as shares of it; none where they share it evenly.
    at: Vec<f64>,
    bubble_scale: f64,
    /// The first category at the other end than usual.
    reversed: bool,
    /// Where the plot lies in the frame: left, top, width and height as shares of it.
    layout: Option<[f64; 4]>,
    /// From and to of the axis across, and of the one upright.
    across: [Option<f64>; 2],
    upright: [Option<f64>; 2],
    /// How the axis across is drawn, and the one upright.
    drawn: [Drawn; 2],
    title: String,
    /// The numbers are written as percentages.
    is_percent: bool,
}

fn val<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    attr(first(xml, name), "val")
}

fn cached(series: &str, tag: &str) -> Vec<Option<f64>> {
    let data = first(series, tag);
    let count = val(data, "c:ptCount").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(5000);
    let mut values = vec![None; count];
    for r in elements(data, "c:pt") {
        let point = &data[r];
        let slot = attr(point, "idx").and_then(|i| i.parse::<usize>().ok()).and_then(|i| values.get_mut(i));
        if let Some(slot) = slot {
            *slot = inner(first(point, "c:v")).trim().parse::<f64>().ok().filter(|v| v.is_finite());
        }
    }
    values
}

fn cached_texts(data: &str) -> Vec<String> {
    elements(data, "c:pt").into_iter().map(|r| xml_unescape(inner(first(&data[r], "c:v")))).collect()
}

fn rich_text(title: &str) -> String {
    let words: String = elements(title, "a:t").into_iter().map(|r| xml_unescape(inner(&title[r]))).collect();
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a number format puts around a number, its decimals and the power of ten it counts in. Nothing for `General`.
fn written_as(code: &str) -> Option<(String, String, u8, u8)> {
    let (mut before, mut after) = (String::new(), String::new());
    let (mut digits, mut dot, mut decimals, mut thousands) = (false, false, 0u8, 0u8);
    let mut chars = code.split(';').next()?.chars();
    while let Some(c) = chars.next() {
        let words: String = match c {
            '0' | '#' => {
                (digits, thousands) = (true, 0);
                decimals = decimals.saturating_add(u8::from(dot));
                continue;
            }
            '.' => {
                dot = true;
                continue;
            }
            // A comma after the last digit counts in thousands.
            ',' => {
                thousands = thousands.saturating_add(u8::from(digits));
                continue;
            }
            '"' => chars.by_ref().take_while(|&c| c != '"').collect(),
            '\\' => chars.next().into_iter().collect(),
            '_' | '*' => {
                chars.next();
                continue;
            }
            '[' => {
                chars.by_ref().find(|&c| c == ']');
                continue;
            }
            c => c.to_string(),
        };
        if digits { after.push_str(&words) } else { before.push_str(&words) }
    }
    digits.then_some((before, after, decimals.min(9), thousands.min(4) * 3))
}

fn read_chart(xml: &str, theme: &[(&str, u32)]) -> Result<Chart, &'static str> {
    // A part cut off in the middle must not look like a chart with less in it.
    let area = first(xml, "c:plotArea");
    if !xml.trim_end().ends_with("</c:chartSpace>") || area.is_empty() {
        return Err(UNREADABLE);
    }
    const TAGS: [&str; 16] = [
        "barChart", "lineChart", "scatterChart", "bubbleChart", "areaChart", "area3DChart", "pieChart", "pie3DChart", "doughnutChart", "ofPieChart",
        "bar3DChart", "line3DChart", "radarChart", "stockChart", "surfaceChart", "surface3DChart",
    ];
    let drawn: Vec<(&str, Range<usize>)> = TAGS.iter().flat_map(|tag| elements(area, &format!("c:{tag}")).into_iter().map(move |r| (*tag, r))).collect();
    if drawn.iter().any(|d| d.0.starts_with("area")) {
        return Err("Area charts cannot be converted yet.");
    }
    if drawn.iter().any(|d| ["pieChart", "pie3DChart", "doughnutChart", "ofPieChart"].contains(&d.0)) {
        return Err("Pie charts cannot be converted yet.");
    }
    let has = |tag| drawn.iter().any(|d| d.0 == tag);
    if has("barChart") && has("lineChart") {
        return Err("A chart with both columns and lines cannot be converted yet.");
    }
    let (tag, plot) = match &drawn[..] {
        [] => return Err(UNREADABLE),
        [(tag @ ("barChart" | "lineChart" | "scatterChart" | "bubbleChart"), r)] => (TAGS.iter().find(|t| *t == tag).copied().unwrap_or_default(), &area[r.clone()]),
        [_] => return Err("This kind of chart cannot be converted yet."),
        _ => return Err("A chart with two value axes cannot be converted yet."),
    };
    let grouping = val(plot, "c:grouping").unwrap_or("clustered").to_string();
    // A `%` written as words, `0"%"` or `0\%`, only adds the sign.
    let scales = |code: String| code.split('"').step_by(2).any(|plain| plain.replace("\\%", "").contains('%'));
    let cached_as = elements(plot, "c:numCache").into_iter().map(|r| inner(first(&plot[r], "c:formatCode")));
    let labelled_as = elements(plot, "c:numFmt").into_iter().filter_map(|r| attr(&plot[r], "formatCode"));
    let is_percent = cached_as.chain(labelled_as).any(|code| scales(xml_unescape(code)));
    let series = elements(plot, "c:ser").into_iter().enumerate().map(|(i, r)| {
        let one = &plot[r];
        // The look of the series stands before that of its points, labels and markers.
        let after = ["<c:dPt", "<c:dLbls", "<c:marker", "<c:trendline", "<c:errBars", "<c:cat>", "<c:xVal", "<c:val"];
        let own = &one[..after.iter().filter_map(|tag| one.find(tag)).min().unwrap_or(one.len())];
        let look = first(own, "c:spPr");
        let line = paint(first(look, "a:ln"), theme);
        let lined = matches!(line, Paint::Color(_));
        let written = if tag == "lineChart" || tag == "scatterChart" && lined { line } else { paint(&without(look, "a:ln"), theme) };
        let paint_of = |point: &str| paint(&without(first(point, "c:spPr"), "a:ln"), theme);
        let own_points = elements(one, "c:dPt").into_iter().filter_map(|r| {
            let point = &one[r];
            Some((val(point, "c:idx")?.parse().ok()?, paint_of(point))).filter(|own: &(usize, Paint)| own.1 != Paint::Usual)
        });
        let labels = first(one, "c:dLbls");
        let places: Vec<&str> = elements(labels, "c:dLblPos").into_iter().filter_map(|r| attr(&labels[r], "val")).collect();
        let mostly = |wanted| (!places.is_empty()).then(|| places.iter().filter(|&&place| place == wanted).count() * 2 > places.len());
        let (outside, centered) = (mostly("outEnd"), mostly("ctr"));
        let typed = elements(labels, "c:dLbl").into_iter().filter_map(|r| {
            let label = &labels[r];
            let words = rich_text(first(label, "c:tx"));
            Some((val(label, "c:idx")?.parse().ok()?, words)).filter(|typed: &(usize, String)| !typed.1.is_empty() && val(label, "c:showVal") == Some("1"))
        });
        let paint = match written {
            // What PowerPoint takes when nothing is said.
            Paint::Usual => theme.iter().find(|c| c.0 == format!("accent{}", i % 6 + 1)).map_or(Paint::Usual, |c| Paint::Color(c.1)),
            written => written,
        };
        // Excel shows 0.3 as 30% when the format says so.
        let scale = |v: Vec<Option<f64>>| if is_percent { v.into_iter().map(|v| v.map(|v| (v * 100.0 * 1e9).round() / 1e9)).collect() } else { v };
        let single = elements(labels, "c:dLbl");
        let mut rest = labels.to_string();
        let mut prev_end = 0;
        let top_level: Vec<_> = single
            .iter()
            .filter(|r| {
                let keep = r.start >= prev_end;
                if keep {
                    prev_end = r.end;
                }
                keep
            })
            .collect();
        top_level.into_iter().rev().for_each(|r| rest.replace_range(r.clone(), ""));
        let for_all = elements(&rest, "c:showVal").into_iter().any(|r| attr(&rest[r], "val") == Some("1"));
        let values = scale(cached(one, if tag == "scatterChart" || tag == "bubbleChart" { "c:yVal" } else { "c:val" }));
        let shown = (0..values.len()).filter_map(|i| {
            let own = single.iter().map(|r| &labels[r.clone()]).find(|label| val(label, "c:idx").and_then(|v| v.parse().ok()) == Some(i));
            if !own.map_or(for_all, |label| val(label, "c:showVal") == Some("1")) {
                return None;
            }
            let moved = |way| own.and_then(|label| val(first(label, "c:manualLayout"), way)?.parse::<f64>().ok()).unwrap_or(0.0);
            Some((i, moved("c:x"), moved("c:y")))
        });
        let shown: Vec<(usize, f64, f64)> = shown.collect();
        Series {
            paint,
            own: own_points.collect(),
            lined,
            labelled: elements(labels, "c:showVal").into_iter().any(|r| attr(&labels[r], "val") == Some("1")),
            outside,
            centered,
            shown,
            format: attr(first(labels, "c:numFmt"), "formatCode").and_then(|code| written_as(&xml_unescape(code))),
            typed: typed.collect(),
            values,
            xs: cached(one, "c:xVal"),
            sizes: cached(one, "c:bubbleSize"),
            // The name stands before the labels, which can hold words of their own.
            name: Some(cached_texts(first(own, "c:tx")).join(" ")).filter(|name| !name.is_empty()),
        }
    });
    let series: Vec<Series> = series.collect();
    let mut names = elements(plot, "c:cat").into_iter().next().map_or_else(Vec::new, |r| cached_texts(&plot[r]));
    let head = &area[..drawn[0].1.start];
    let manual = first(head, "c:manualLayout");
    let share = |name| val(manual, name).and_then(|v| v.parse::<f64>().ok());
    let layout = (|| {
        let (x, y) = (share("c:x")?, share("c:y")?);
        let (mut w, mut h) = (share("c:w")?, share("c:h")?);
        // `edge` gives where it ends instead of how large it is.
        if val(manual, "c:wMode") == Some("edge") {
            w -= x;
        }
        if val(manual, "c:hMode") == Some("edge") {
            h -= y;
        }
        Some([x, y, w, h])
    })();
    let scale = |axis: &str| {
        let of = |name| val(axis, name).and_then(|v| v.parse::<f64>().ok());
        [of("c:min"), of("c:max")]
    };
    let value_axis = |at: [&str; 2]| elements(area, "c:valAx").into_iter().map(|r| &area[r]).find(|axis| val(axis, "c:axPos").is_some_and(|p| at.contains(&p)));
    let chart_title = first(&without(xml, "c:plotArea"), "c:title").to_string();
    let across = value_axis(["b", "t"]).map_or([None; 2], scale);
    // think-cell draws its line charts as points joined by lines. Ours stand in even steps and have no gaps.
    let (mut tag, mut at) = (tag, Vec::new());
    if tag == "scatterChart" && !series.is_empty() && series.iter().all(|s| s.lined) {
        let xs: Vec<f64> = series[0].xs.iter().copied().flatten().collect();
        let is_even = xs.len() > 1 && xs.windows(2).all(|w| w[1] > w[0] && (w[1] - w[0] - (xs[1] - xs[0])).abs() <= 1e-6 * (xs[1] - xs[0]).abs());
        let is_whole = |s: &Series| s.xs == series[0].xs && s.values.len() == xs.len() && s.values.iter().all(Option::is_some);
        if !is_even || !series.iter().all(is_whole) {
            return Err("The lines of this chart have gaps or uneven steps, which cannot be converted yet.");
        }
        let (from, to) = (across[0].unwrap_or(xs[0]), across[1].unwrap_or(xs[xs.len() - 1]));
        at = xs.iter().map(|x| (x - from) / (to - from).max(1e-9)).collect();
        // An axis that is shown names them itself.
        let is_named = elements(area, "c:valAx").into_iter().any(|r| val(&area[r.clone()], "c:axPos") == Some("b") && val(&area[r], "c:delete") != Some("1"));
        names = if is_named { xs.iter().map(|&x| format_number(x, None)).collect() } else { Vec::new() };
        tag = "lineChart";
    }
    Ok(Chart {
        tag,
        horizontal: val(plot, "c:barDir") == Some("bar"),
        grouping,
        gap: val(plot, "c:gapWidth").and_then(|v| v.trim_end_matches('%').parse().ok()).unwrap_or(150),
        series,
        names,
        at,
        bubble_scale: val(plot, "c:bubbleScale").and_then(|v| v.parse().ok()).unwrap_or(100.0),
        reversed: val(first(area, "c:catAx"), "c:orientation") == Some("maxMin"),
        layout,
        across,
        upright: value_axis(["l", "r"]).map_or([None; 2], scale),
        drawn: [["b", "t"], ["l", "r"]].map(|at| value_axis(at).map_or_else(Drawn::default, drawn_axis)),
        title: rich_text(&chart_title),
        is_percent,
    })
}

// ---- Numbers on labels ----

/// A number as a label writes it, with each way its separators can be read: value, decimals, and whether with a comma.
struct Number {
    readings: Vec<(f64, u8, bool)>,
    prefix: String,
    suffix: String,
    /// Written with `+`, as differences are.
    plus: bool,
}

fn number(words: &str) -> Option<Number> {
    const MINUS: [char; 3] = ['-', '−', '–'];
    let text: String = words.chars().filter(|c| !c.is_whitespace()).collect();
    let plus = text.starts_with('+');
    let mut negative = text.starts_with(MINUS) || text.starts_with('(') && text.ends_with(')');
    let rest = text.trim_start_matches(['+', '-', '−', '–', '(']).trim_end_matches(')');
    let prefix: String = rest.chars().take_while(|c| "$€£¥~".contains(*c)).collect();
    let rest = &rest[prefix.len()..];
    negative |= rest.starts_with(MINUS);
    let rest = rest.trim_start_matches(MINUS);
    let (body, suffix) = rest.split_at(rest.rfind(|c: char| c.is_ascii_digit())? + 1);
    let is_body = body.starts_with(|c: char| c.is_ascii_digit()) && body.chars().all(|c| c.is_ascii_digit() || ".,'".contains(c));
    if !is_body || !["", "%", "k", "K", "m", "M", "mn", "bn", "B", "€", "$", "£", "x"].contains(&suffix) {
        return None;
    }
    let read = |point: char, thousands: char| {
        let (whole, part) = body.split_once(point).unwrap_or((body, ""));
        let groups: Vec<&str> = whole.split([thousands, '\'']).collect();
        let is_grouped = groups.len() == 1 || !groups[0].is_empty() && groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3);
        let value: f64 = format!("{}.{part}", groups.concat()).parse().ok().filter(|_| is_grouped)?;
        Some((if negative { -value } else { value }, part.len().min(9) as u8, point == ',' && !part.is_empty()))
    };
    let readings: Vec<_> = [read('.', ','), read(',', '.')].into_iter().flatten().collect();
    (!readings.is_empty()).then(|| Number { readings, prefix, suffix: suffix.to_string(), plus })
}

/// The powers of ten a number with this suffix can count in.
fn powers(suffix: &str) -> &'static [u8] {
    match suffix {
        "k" | "K" => &[0, 3],
        "m" | "M" | "mn" => &[0, 6],
        "bn" | "B" => &[0, 9],
        _ => &[0],
    }
}

/// How a label says `value`, if it does: its decimals, whether with a comma, and the power of ten it counts in.
fn says(number: &Number, value: f64, is_share: bool) -> Option<(u8, bool, u8)> {
    let powers = powers(&number.suffix);
    number.readings.iter().find_map(|&(said, decimals, comma)| {
        // Shares that are rounded to add up to 100 can be one off in the last place.
        let tolerance = if is_share { 1.0 } else { 0.5 } * 10f64.powi(-i32::from(decimals)) + 1e-9;
        let pow = powers.iter().find(|&&pow| (said - value / 10f64.powi(pow.into())).abs() <= tolerance)?;
        Some((decimals, comma, *pow))
    })
}

// ---- Putting it together ----

/// What the labels of the data say about how numbers are written.
#[derive(Default)]
struct Written {
    decimals: Option<u8>,
    comma: bool,
    pow: u8,
    prefix: String,
    suffix: String,
    shares: bool,
    totals: bool,
    /// A text on the slide labels a part, not only a total.
    parts: bool,
    /// The labels of the chart itself stand over its columns.
    over: bool,
}

/// The text of a cell, kept from being taken for a formula.
fn as_text(words: &str) -> String {
    if words.starts_with('=') || words.starts_with('\'') { format!("'{words}") } else { words.to_string() }
}

fn convert(frame: &Shape, members: &[&Shape], keys: &[Key], chart: Chart, title: &str) -> Result<Converted, String> {
    let plot = chart.layout.map_or(frame.at, |[x, y, w, h]| Rect {
        left: frame.at.left + x * frame.at.width,
        top: frame.at.top + y * frame.at.height,
        width: w * frame.at.width,
        height: h * frame.at.height,
    });
    if chart.series.iter().all(|s| s.values.iter().all(Option::is_none)) {
        return Err("This chart is empty.".into());
    }
    let texts: Vec<&Shape> = members.iter().copied().filter(|s| !s.words.is_empty()).collect();
    let (mut model, sheet, guessed, in_key) = match chart.tag {
        "scatterChart" | "bubbleChart" => points(&chart, plot, &texts, keys, title),
        _ => columns(&chart, frame.at, plot, &texts, keys, title),
    }?;
    // Everything from the title to the key.
    let mut bounds = frame.at;
    for member in members {
        let (right, bottom) = ((bounds.left + bounds.width).max(member.at.left + member.at.width), (bounds.top + bounds.height).max(member.at.top + member.at.height));
        (bounds.left, bounds.top) = (bounds.left.min(member.at.left), bounds.top.min(member.at.top));
        (bounds.width, bounds.height) = (right - bounds.left, bottom - bounds.top);
    }
    model.bounds_pt = bounds;
    // Without a layout of its own the plot is only guessed.
    if chart.layout.is_some() && plot.width > 0.0 && plot.height > 0.0 {
        model.plot_share = Some([(plot.left - bounds.left) / bounds.width, (plot.top - bounds.top) / bounds.height, plot.width / bounds.width, plot.height / bounds.height]);
    }
    // The size most of its texts have, and of two as common the smaller.
    let mut sizes: Vec<u32> = members.iter().flat_map(|s| s.sizes.iter().copied()).collect();
    sizes.sort_unstable();
    let common = sizes.chunk_by(|a, b| a == b).min_by_key(|same| std::cmp::Reverse(same.len()));
    model.label_pt = common.map(|same| (f64::from(same[0]) / 100.0).clamp(8.0, 24.0));
    model.keyed_names = !in_key.is_empty();
    model.legend = key_legend(&in_key, &texts, keys, &model, &sheet);
    Ok(Converted { model, sheet, guessed })
}

/// The legend where the key of this chart stood, if it has one of its own.
fn key_legend(in_key: &[u32], texts: &[&Shape], keys: &[Key], model: &SequenceChartModel, sheet: &Datasheet) -> Option<LegendSettings> {
    let zoom = model.label_pt.map_or(1.0, |pt| pt / 8.0);
    let entry = |id: &u32| {
        let text = *texts.iter().find(|t| t.id == *id)?;
        // A key without squares: where one would be.
        let none = Rect { left: text.at.left - NAME_X * zoom / 2.0, top: mid_y(text.at), width: 0.0, height: 0.0 };
        Some((text, keys.iter().find(|k| k.text.id == *id).map_or(none, |k| k.mark)))
    };
    let mut entries: Vec<(&Shape, Rect)> = in_key.iter().map(entry).collect::<Option<_>>()?;
    let top = entries.iter().map(|e| mid_y(e.1)).fold(f64::INFINITY, f64::min);
    let row = entries.iter().all(|e| mid_y(e.1) - top <= 6.0);
    entries.sort_by(|a, b| if row { a.1.left.total_cmp(&b.1.left) } else { a.1.top.total_cmp(&b.1.top) });
    let (_, mark) = *entries.first()?;
    let b = model.bounds_pt;
    // Our square is 5 to the right of the legend's left and in the middle of its line.
    let at = ((mid_x(mark) - 5.0 * zoom - b.left) / b.width, (mid_y(mark) - ROW_H * zoom / 2.0 - b.top) / b.height);
    let mut legend = LegendSettings { at: Some(at), row, ..Default::default() };
    let mut listed = model.clone();
    listed.legend = Some(legend);
    let places: Vec<usize> = crate::legend::entries(&listed, &extract_series_from_datasheet(sheet)).iter().filter_map(|l| entries.iter().position(|e| e.0.words == l.name)).collect();
    legend.reversed = places.len() > 1 && places.windows(2).all(|w| w[1] < w[0]);
    Some(legend)
}

/// Whether think-cell wrote the numbers of an axis itself: texts beside the plot that stand where their values are.
fn is_written(texts: &[&Shape], plot: Rect, lying: bool, [min, max]: [Option<f64>; 2], scale: f64) -> bool {
    let (Some(min), Some(max)) = (min, max) else { return false };
    let (min, max) = (min * scale, max * scale);
    let fits = |s: &&&Shape| {
        let (x, y) = (mid_x(s.at), mid_y(s.at));
        let share = if lying { (x - plot.left) / plot.width } else { (plot.top + plot.height - y) / plot.height };
        let is_beside = if lying { y > plot.top + plot.height } else { x < plot.left };
        is_beside && (-0.05..=1.05).contains(&share) && number(&s.words).is_some_and(|n| {
            let at = min + share * (max - min);
            n.readings.iter().any(|r| powers(&n.suffix).iter().any(|&pow| (r.0 * 10f64.powi(pow.into()) - at).abs() <= 0.08 * (max - min)))
        })
    };
    texts.iter().filter(fits).count() > 1
}

/// Shows of an axis what the original showed, on its scale.
fn take_axis(set: &mut AxisSettings, drawn: Drawn, ends: [Option<f64>; 2], scale: f64, written: bool) {
    let labels = drawn.labels || written;
    (set.labels, set.gridlines, set.line) = (Some(labels), Some(drawn.grid), Some(drawn.line));
    [set.min, set.max] = ends.map(|v| v.map(|v| v * scale));
    set.step = drawn.step.filter(|_| labels || drawn.grid).map(|v| v * scale);
}

/// Which way each bar of a waterfall goes, or nothing for a total, and where it ends. `from` is how high its unseen
/// part reaches, `heights` how high the part that is seen is.
fn waterfall(from: &[f64], heights: &[f64], filled: &[bool], is_minus: impl Fn(usize, f64) -> bool) -> Result<(Vec<Option<f64>>, Vec<f64>), &'static str> {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
    let (mut steps, mut levels, mut level) = (Vec::new(), Vec::new(), 0.0);
    for (c, (&from, &height)) in from.iter().zip(heights).enumerate() {
        // A part of the unseen series that has a fill is a total of its own.
        steps.push(if near(from, 0.0) && (c == 0 || filled[c] && near(height, level)) {
            level = height;
            None
        } else if c > 0 && near(from, 0.0) && near(height, level) {
            // A step down to nothing looks like a total; only its label tells them apart.
            is_minus(c, height).then(|| {
                level = 0.0;
                -1.0
            })
        } else if c > 0 && near(from, level) {
            level = from + height;
            Some(1.0)
        } else if c > 0 && near(from + height, level) {
            level = from;
            Some(-1.0)
        } else {
            return Err(BROKEN_WATERFALL);
        });
        levels.push(level);
    }
    Ok((steps, levels))
}

/// The chart, its sheet, the guessed cells, and the texts of a key that named its series.
type Made = (SequenceChartModel, Datasheet, Vec<(usize, usize)>, Vec<u32>);

/// A label that says another number than the data.
struct Differ {
    words: String,
    /// What the data says there, written the way the label is.
    data: Option<String>,
}

impl Differ {
    fn new(words: &str, number: &Number, data: Option<f64>) -> Self {
        let written = data.map(|data| {
            // Of the ways to read the label, the one closest to the data is meant.
            let read = number.readings.iter().flat_map(|&(said, decimals, comma)| powers(&number.suffix).iter().map(move |&pow| (said * 10f64.powi(pow.into()), pow, decimals, comma)));
            let (_, pow, decimals, comma) = read.min_by(|a, b| (a.0 - data).abs().total_cmp(&(b.0 - data).abs())).unwrap_or_default();
            let plain = format!("{:.*}", usize::from(decimals), data / 10f64.powi(pow.into()));
            format!("{}{}{}", number.prefix, if comma { plain.replace('.', ",") } else { plain }, number.suffix)
        });
        Differ { words: words.to_string(), data: written }
    }
}

/// Ours has one color for each series, so a series whose columns differ in color becomes one for each. None with one color.
fn by_point_color(one: &Series, order: &[usize]) -> Vec<Series> {
    let mut paints: Vec<Paint> = Vec::new();
    for &i in order.iter().filter(|&&i| one.values.get(i).is_some_and(Option::is_some)) {
        if !paints.contains(&one.paint_at(i)) {
            paints.push(one.paint_at(i));
        }
    }
    if paints.iter().filter(|p| matches!(p, Paint::Color(_))).count() < 2 {
        return Vec::new();
    }
    let part = |paint: Paint| Series {
        paint,
        own: Vec::new(),
        values: one.values.iter().enumerate().map(|(i, v)| v.filter(|_| one.paint_at(i) == paint)).collect(),
        xs: Vec::new(),
        sizes: Vec::new(),
        name: None,
        lined: false,
        labelled: one.labelled,
        outside: one.outside,
        centered: one.centered,
        shown: one.shown.iter().filter(|label| one.paint_at(label.0) == paint).copied().collect(),
        format: one.format.clone(),
        typed: one.typed.iter().filter(|typed| one.paint_at(typed.0) == paint).cloned().collect(),
    };
    paints.into_iter().map(part).collect()
}

/// Columns, bars, lines and waterfalls: categories across, one series in each row.
fn columns(chart: &Chart, frame: Rect, plot: Rect, texts: &[&Shape], keys: &[Key], title: &str) -> Result<Made, String> {
    let is_bar = chart.tag == "barChart";
    let horizontal = is_bar && chart.horizontal;
    let is_stacked = is_bar && chart.grouping != "clustered" && chart.grouping != "standard";
    let is_percent_stack = is_bar && chart.grouping == "percentStacked";
    let unseen: Vec<&Series> = chart.series.iter().filter(|s| is_bar && s.paint == Paint::Nothing).collect();
    let is_waterfall = !unseen.is_empty() && chart.grouping == "stacked";
    let has_holes = is_bar && chart.series.iter().any(|s| s.paint != Paint::Nothing && s.own.iter().any(|own| own.1 == Paint::Nothing));
    if has_holes || !unseen.is_empty() && !is_waterfall {
        return Err("Some bars of this chart cannot be seen, which cannot be read yet.".into());
    }
    let mut seen: Vec<&Series> = chart.series.iter().filter(|s| !is_bar || s.paint != Paint::Nothing).collect();
    let count = chart.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    // Categories from the left, or from the top. PowerPoint puts the first bar at the bottom.
    let is_turned = horizontal != chart.reversed;
    let order: Vec<usize> = if is_turned { (0..count).rev().collect() } else { (0..count).collect() };
    // Columns or bars side by side turn with their categories; ours start with the first series.
    if is_turned && is_bar && !is_stacked {
        seen.reverse();
    }
    let (start, length) = if horizontal { (plot.top, plot.height) } else { (plot.left, plot.width) };
    let slot = match &chart.at[..] {
        [first, second, ..] => (second - first) * length,
        _ => length / count.max(1) as f64,
    };
    let centers: Vec<f64> = (0..count).map(|c| chart.at.get(c).map_or(start + (c as f64 + 0.5) * slot, |share| start + share * length)).collect();
    let along = |s: &Shape| if horizontal { mid_y(s.at) } else { mid_x(s.at) };
    let column_of = |s: &Shape| (0..count).min_by(|&a, &b| (along(s) - centers[a]).abs().total_cmp(&(along(s) - centers[b]).abs())).unwrap_or(0);

    // ---- names of the categories, under the plot or left of it
    let away = |s: &Shape| if horizontal { plot.left - mid_x(s.at) } else { mid_y(s.at) - plot.top - plot.height };
    let mut below: Vec<usize> = (0..texts.len())
        .filter(|&t| away(texts[t]) > -2.0 && (start - slot / 2.0..=start + length + slot / 2.0).contains(&along(texts[t])))
        // A text with a square of color belongs to a key.
        .filter(|&t| !is_keyed(keys, texts[t]))
        .collect();
    below.sort_by(|&a, &b| along(texts[a]).total_cmp(&along(texts[b])));
    // As many as there are columns are taken in their order, however they were pushed about.
    let in_order = below.len() == count && below.iter().zip(&centers).all(|(&t, &center)| (along(texts[t]) - center).abs() < slot);
    let named: Vec<Option<usize>> = if in_order {
        below.iter().copied().map(Some).collect()
    } else {
        let nearest = |c: usize| below.iter().copied().filter(|&t| (along(texts[t]) - centers[c]).abs() <= slot / 2.0).min_by(|&a, &b| away(texts[a]).total_cmp(&away(texts[b])));
        (0..count).map(nearest).collect()
    };
    let mut used: Vec<usize> = named.iter().flatten().copied().collect();

    let has_no_name = |c: usize| chart.names.get(order[c]).is_none() && named[c].is_none();
    // think-cell builds a Marimekko from columns that touch, with no name under each.
    if is_stacked && chart.gap == 0 && (is_percent_stack || (0..count).any(has_no_name)) {
        return Err("Marimekko charts cannot be converted yet.".into());
    }
    // With one series a key tells its columns apart, by their colors.
    let of_column: Vec<&Key> = (0..count).filter_map(|c| keys.iter().find(|k| seen.len() == 1 && Paint::Color(k.color) == seen[0].paint_at(order[c]))).collect();
    let is_by_key = of_column.len() == count && of_column.iter().any(|k| k.color != of_column[0].color) && (0..count).all(has_no_name);
    let split = match &seen[..] {
        [one] if is_bar && !is_waterfall && !is_percent_stack => by_point_color(one, &order),
        _ => Vec::new(),
    };
    let is_split = !split.is_empty();
    if is_split {
        seen = split.iter().collect();
    }
    // Each column then has one part, which only a stack draws.
    let is_stacked = is_stacked || is_split;
    let values: Vec<Vec<Option<f64>>> = seen.iter().map(|s| order.iter().map(|&i| s.values.get(i).copied().flatten()).collect()).collect();

    let (steps, levels, totals) = if is_waterfall {
        let value = |s: &Series, i: usize| s.values.get(i).copied().flatten().unwrap_or(0.0);
        if unseen.iter().chain(&seen).any(|s| s.values.iter().flatten().any(|&v| v < 0.0)) {
            return Err("A waterfall that goes below zero cannot be converted yet.".into());
        }
        let filled = |i: usize| unseen.iter().filter(move |s| s.paint_at(i) != Paint::Nothing);
        let from: Vec<f64> = order.iter().map(|&i| unseen.iter().filter(|s| s.paint_at(i) == Paint::Nothing).map(|s| value(s, i)).sum()).collect();
        let heights: Vec<f64> = order.iter().map(|&i| seen.iter().chain(filled(i)).map(|s| value(s, i)).sum()).collect();
        // The color of each column that is a filled total.
        let totals: Vec<Option<Paint>> = order.iter().map(|&i| filled(i).find(|s| value(s, i) != 0.0).map(|s| s.paint_at(i))).collect();
        let is_minus = |c: usize, height: f64| {
            let says_it = |n: Number| n.readings.iter().any(|r| r.0 < 0.0) && says(&n, -height, false).is_some();
            texts.iter().any(|t| column_of(t) == c && number(&t.words).is_some_and(says_it))
        };
        let (steps, levels) = waterfall(&from, &heights, &totals.iter().map(Option::is_some).collect::<Vec<_>>(), is_minus)?;
        (steps, levels, totals)
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let signed = |i: usize, c: usize| values[i][c].map(|v| v * steps.get(c).copied().flatten().unwrap_or(1.0));

    // ---- the numbers on the labels must be those of the chart
    let mut written = Written::default();
    for (prefix, suffix, decimals, pow) in seen.iter().filter_map(|s| s.format.as_ref()) {
        (written.prefix, written.suffix) = (prefix.clone(), suffix.clone());
        written.decimals = written.decimals.max(Some(*decimals));
        written.pow = written.pow.max(*pow);
    }
    let has_format = written.decimals.is_some();
    let mut differ = Vec::new();
    // A label typed over by hand shows its own words instead of the number.
    for (row, series) in seen.iter().enumerate() {
        for (i, words) in &series.typed {
            let Some(number) = number(words) else { continue };
            let is_it = |v: f64| says(&number, v, false).is_some() || is_waterfall && says(&number, -v, false).is_some();
            let column = order.iter().position(|o| o == i);
            let value = column.and_then(|c| values[row][c]);
            if !value.is_some_and(is_it) {
                differ.push(Differ::new(words, &number, value));
            }
        }
    }
    // Half of a label at the first or last point of a line stands outside the plot.
    let beside_plot = if chart.at.is_empty() { 2.0 } else { 8.0 };
    let inside = |s: &Shape| {
        let (x, y) = (mid_x(s.at), mid_y(s.at));
        // Totals stand just outside the plot, over the columns or beside the bars.
        let (more_x, more_y) = if horizontal { (30.0, 0.0) } else { (0.0, 30.0) };
        (plot.left - beside_plot..=plot.left + plot.width + f64::max(more_x, beside_plot)).contains(&x) && (plot.top - more_y..=plot.top + plot.height + 2.0).contains(&y)
    };
    // What may be written at a column: the value, and whether it is a share or a total.
    // lean: a label is held to the numbers of its column, not of its own segment; place it by the axis scale if a real deck lets wrong ones through.
    let allowed = |c: usize| {
        let total: f64 = (0..seen.len()).filter_map(|i| signed(i, c)).sum();
        let mut allowed: Vec<(f64, bool, bool)> = Vec::new();
        for v in (0..seen.len()).filter_map(|i| signed(i, c)) {
            allowed.push((v, false, false));
            if is_waterfall {
                allowed.push((v.abs(), false, false));
            }
            if is_percent_stack && total != 0.0 {
                allowed.push((v / total * 100.0, true, false));
            }
        }
        if is_stacked {
            allowed.push((total, false, true));
        }
        if let Some(&level) = levels.get(c) {
            allowed.push((level, false, true));
        }
        allowed
    };
    // The parts that have a number: by the chart's own labels, and below by the texts on the slide.
    let mut their_labels: Vec<(usize, usize)> = seen.iter().enumerate().flat_map(|(row, s)| s.shown.iter().filter_map(|l| order.iter().position(|&i| i == l.0)).map(move |c| (row, c))).collect();
    // Whether a label was found that could be a part's or a total's: a column with one part has both.
    let mut is_either = false;
    // How many of those stand outside their bar, less how many stand in it; the axis says where a bar ends.
    let mut outside_less_inside = 0;
    let axis = if horizontal { chart.across } else { chart.upright };
    let axis = match axis {
        [Some(min), Some(max)] if max > min && !is_percent_stack => Some([min, max].map(|v| if chart.is_percent { v * 100.0 } else { v })),
        _ => None,
    };
    let is_outside = |s: &Shape, c: usize, [min, max]: [f64; 2]| {
        let share = if horizontal { (mid_x(s.at) - plot.left) / plot.width } else { (plot.top + plot.height - mid_y(s.at)) / plot.height };
        let at = min + share * (max - min);
        let parts = || (0..seen.len()).filter_map(|i| signed(i, c));
        at > parts().filter(|v| *v > 0.0).sum() || at < parts().filter(|v| *v < 0.0).sum()
    };
    for (t, text) in texts.iter().enumerate() {
        let Some(number) = number(&text.words).filter(|_| !used.contains(&t) && !is_keyed(keys, text) && inside(text)) else { continue };
        let is_percent = number.suffix == "%";
        let at = column_of(text);
        // In its column, or else in the one it was pushed away from by hand; one in the middle of its column was not.
        let aside = (along(text) - centers[at]) / slot;
        let from = if aside > 0.25 { Some(at + 1).filter(|&c| c < count) } else { at.checked_sub(1).filter(|_| aside < -0.25) };
        let found = [Some(at), from].into_iter().flatten().find_map(|c| {
            let all = allowed(c);
            let fits = all.iter().filter(|a| !is_percent || a.1 || chart.is_percent || !is_percent_stack);
            let fits: Vec<_> = fits.filter_map(|a| says(&number, a.0, a.1).map(|how| (how, a.1, a.2))).collect();
            fits.iter().min_by_key(|f| f.2).map(|&(how, is_share, _)| (c, how, is_share, fits.iter().any(|f| !f.2), fits.iter().any(|f| f.2)))
        });
        let Some((column, (decimals, comma, pow), is_share, is_part, is_total)) = found else {
            // Arrows that show a difference say other numbers on purpose.
            if number.plus || is_percent && !chart.is_percent && !is_percent_stack {
                continue;
            }
            let near = number.readings.first().map_or(0.0, |r| r.0);
            let there = allowed(at).into_iter().filter(|a| !is_percent || a.1 || chart.is_percent || !is_percent_stack).map(|a| a.0);
            let data = there.min_by(|a, b| (a - near).abs().total_cmp(&(b - near).abs()));
            differ.push(Differ::new(&text.words, &number, data));
            continue;
        };
        used.push(t);
        if is_part {
            let total: f64 = (0..seen.len()).filter_map(|i| signed(i, column)).sum();
            let is_it = |i: usize| signed(i, column).is_some_and(|v| says(&number, if is_share { v / total * 100.0 } else { v }, is_share).is_some());
            if let Some(row) = (0..seen.len()).find(|&i| !their_labels.contains(&(i, column)) && is_it(i)) {
                their_labels.push((row, column));
            }
        }
        written.decimals = written.decimals.max(Some(decimals));
        written.comma |= comma;
        written.pow = written.pow.max(pow);
        written.shares |= is_share;
        written.totals |= is_total && !is_part;
        written.parts |= is_part && !is_total;
        if is_part && is_total {
            is_either = true;
            outside_less_inside += axis.map_or(0, |axis| if is_outside(text, column, axis) { 1 } else { -1 });
        }
        if !is_percent && !has_format {
            (written.prefix, written.suffix) = (number.prefix, number.suffix);
        }
    }

    if let Some(one) = differ.first() {
        let cause = if is_waterfall { " A break in the axis does this." } else { "" };
        return Err(match differ.len() {
            1 => match &one.data {
                Some(data) => format!("A label says {}, its data says {data}.{cause}", one.words),
                None => format!("A label says {}, and its data has no number there.{cause}", one.words),
            },
            more => format!("{more} labels say other numbers than the data.{cause}"),
        });
    }

    // With one series PowerPoint's own label at the outside end stands over the column; only clustered bars put it there unasked.
    let at_the_end = seen.iter().all(|s| s.labelled && s.outside.unwrap_or(chart.grouping == "clustered"));
    // Centered labels can have been moved out by hand, which the axis tells.
    let moved_out = axis.is_some_and(|[min, max]| {
        let centered = seen.iter().filter(|s| s.centered.unwrap_or(chart.grouping != "clustered"));
        let outside = centered.clone().flat_map(|s| {
            s.shown.iter().filter_map(move |&(i, x, y)| {
                let value = s.values.get(i).copied().flatten()?;
                let moved = if horizontal { x * frame.width / plot.width } else { -y * frame.height / plot.height };
                let at = value / 2.0 + moved * (max - min);
                Some(at > value.max(0.0) || at < value.min(0.0))
            })
        });
        outside.map(|is_out| if is_out { 1 } else { -1 }).sum::<i32>() > 0
    });
    written.over = is_bar
        && !is_waterfall
        && !is_percent_stack
        && (seen.len() == 1 || is_split)
        && (at_the_end || moved_out)
        && outside_less_inside >= 0
        && !written.parts;
    if is_waterfall {
        // Ours has only the number at the bar, wherever theirs stood.
        let has_number = written.parts || written.totals || is_either;
        written.parts |= has_number;
        written.totals |= has_number || seen.iter().any(|s| s.labelled);
    } else if written.over || outside_less_inside > 0 {
        written.totals = true;
    } else {
        // With no axis to go by and nothing but such labels, they are the parts'.
        written.parts |= is_either && (outside_less_inside < 0 || !written.totals);
    }

    let colors: Vec<Paint> = seen.iter().map(|s| s.paint).collect();
    let mut names: Vec<Option<(String, bool)>> = seen.iter().map(|s| s.name.clone().map(|name| (name, true))).collect();
    // Line ends and stacks have their names top down in another order than the sheet.
    let from_the_top = |rows: &mut Vec<usize>| {
        if chart.tag == "lineChart" {
            // The line that ends higher up has the name higher up.
            let last = |i: usize| values[i].iter().rev().find_map(|v| *v).unwrap_or(f64::MIN);
            rows.sort_by(|&a, &b| last(b).total_cmp(&last(a)));
        } else if is_stacked && !horizontal {
            rows.reverse();
        }
    };
    // Names stand right of the plot, or right of the last bar where that leaves room inside it.
    let beyond = match centers.last() {
        Some(last) if is_stacked && !horizontal => last + slot / (1.0 + f64::from(chart.gap) / 100.0) / 2.0,
        _ => plot.left + plot.width,
    };
    let mut in_key = Vec::new();
    if is_split {
        // Rows that are only colors are named by a key or not at all.
        if !is_by_key {
            in_key = by_color(&mut names, &colors, keys);
            used.extend((0..texts.len()).filter(|&t| in_key.contains(&texts[t].id)));
        }
    } else if !is_by_key {
        in_key = series_names(&mut names, &colors, texts, keys, plot, beyond, &mut used, from_the_top);
    }

    let kind = match (chart.tag, chart.grouping.as_str()) {
        ("lineChart", _) => Kind::Line,
        _ if is_waterfall && horizontal => Kind::WaterfallBar,
        _ if is_waterfall => Kind::Waterfall,
        _ if is_split && horizontal => Kind::StackedBar,
        _ if is_split => Kind::StackedColumn,
        (_, "stacked") if horizontal => Kind::StackedBar,
        (_, "stacked") => Kind::StackedColumn,
        (_, "percentStacked") if horizontal => Kind::Stacked100Bar,
        (_, "percentStacked") => Kind::Stacked100Column,
        _ if horizontal => Kind::ClusteredBar,
        _ => Kind::ClusteredColumn,
    };
    let mut sheet = Datasheet::new("thinkcell", 1, 1);
    let mut guessed = Vec::new();
    for c in 0..count {
        match (chart.names.get(order[c]), named[c]) {
            (Some(name), _) => sheet.set_cell(0, c + 1, as_text(name)),
            (None, t) => {
                let stands_in = || if is_by_key { as_text(&of_column[c].text.words) } else { format!("Category {}", c + 1) };
                sheet.set_cell(0, c + 1, t.map_or_else(stands_in, |t| as_text(&texts[t].words)));
                guessed.push((0, c + 1));
            }
        }
    }
    // With no name at all the chart has no key, and ours then draws none.
    let has_names = names.iter().any(Option::is_some);
    for (i, name) in names.iter().enumerate() {
        let row = i + 1;
        if has_names {
            let (words, is_sure) = name.clone().unwrap_or_else(|| (format!("Series {row}"), false));
            sheet.set_cell(row, 0, as_text(&words));
            if !is_sure {
                guessed.push((row, 0));
            }
        }
        for c in 0..count {
            // The first column of a waterfall is a total already.
            let is_total = c > 0 && steps.get(c) == Some(&None);
            let is_filled = c == 0 && totals.first().is_some_and(Option::is_some);
            match signed(i, c) {
                _ if is_total => sheet.set_cell(row, c + 1, if i == 0 { "=" } else { "" }),
                _ if is_filled && i == 0 => sheet.set_cell(row, 1, format_number(levels[0], None)),
                _ if is_filled => {}
                Some(v) => sheet.set_cell(row, c + 1, format_number(v, None)),
                None => {}
            }
        }
    }
    let mut model = model_of(kind, &written, chart, title, &used, texts);
    model.their_labels = their_labels;
    if is_waterfall {
        model.no_plus = !used.iter().any(|&t| number(&texts[t].words).is_some_and(|n| n.plus));
        if let [Paint::Color(rgb), rest @ ..] = &colors[..] {
            if rest.iter().all(|c| *c == Paint::Color(*rgb)) {
                model.part_colors.extend([PART_UP, PART_DOWN, PART_TOTAL].map(|part| (part, *rgb)));
            }
        }
        // Ours has one color for totals; the last one is the one that stands out.
        if let Some(Paint::Color(rgb)) = totals.iter().rev().flatten().next() {
            model.part_colors.insert(PART_TOTAL, *rgb);
        }
        let stepped = || (0..seen.len()).find(|&i| values[i][0].is_some_and(|v| v != 0.0)).map(|i| seen[i].paint_at(order[0]));
        if let Some(Paint::Color(rgb)) = totals.first().copied().flatten().or_else(stepped) {
            if model.part_colors.get(&PART_TOTAL) != Some(&rgb) {
                model.part_colors.insert(PART_FIRST, rgb);
            }
        }
    }
    model.series_colors = colors_of(&colors, &model);
    // A gap of 0 means the look's own gap in our model.
    model.gap_width_pct = chart.gap.clamp(1, 500);
    // A 100% axis of ours is in percent of its own.
    let value = usize::from(!horizontal);
    let (ends, scale) = match is_percent_stack {
        true => ([None; 2], 1.0),
        false => ([chart.across, chart.upright][value], if chart.is_percent { 100.0 } else { 1.0 }),
    };
    let written_by_them = is_written(texts, plot, horizontal, ends, scale);
    take_axis(&mut model.value_axis, chart.drawn[value], ends, scale, written_by_them);
    // A line whose first point stood on the axis.
    if chart.at.len() > 1 && chart.at[0].abs() < 1e-6 {
        model.category_axis.from_edge = Some(true);
    }
    guessed.sort_unstable();
    Ok((model, sheet, guessed, in_key))
}

/// The names of the series, from the key or from the ends of the bars and lines: those not sure are by their place.
#[allow(clippy::too_many_arguments)]
fn series_names(
    names: &mut [Option<(String, bool)>],
    colors: &[Paint],
    texts: &[&Shape],
    keys: &[Key],
    plot: Rect,
    beyond: f64,
    used: &mut Vec<usize>,
    from_the_top: impl Fn(&mut Vec<usize>),
) -> Vec<u32> {
    let is_right = |t: usize| mid_x(texts[t].at) > beyond;
    // "~1.4x" or "+12%" says something about the chart and names nothing in it.
    let is_remark = |t: usize| number(&texts[t].words).is_some_and(|n| n.plus || !n.prefix.is_empty() || !n.suffix.is_empty());
    // A chart with a name of its own at the end of each series needs no key of another chart.
    let ends_named = (0..texts.len()).filter(|&t| !used.contains(&t) && is_right(t) && !is_keyed(keys, texts[t]) && !is_remark(t)).count() == names.len();
    let serving: Vec<Key> = keys.iter().copied().filter(|k| !ends_named || texts.iter().any(|t| t.id == k.text.id)).collect();
    let mut taken = by_color(names, colors, &serving);
    used.extend((0..texts.len()).filter(|&t| taken.contains(&texts[t].id)));
    let is_apart = |t: usize| is_right(t) || mid_y(texts[t].at) < plot.top || is_keyed(keys, texts[t]);
    let beside: Vec<usize> = (0..texts.len()).filter(|&t| !used.contains(&t) && is_apart(t) && !is_remark(t)).collect();
    let open = names.iter().filter(|n| n.is_none()).count();
    let right: Vec<usize> = beside.iter().copied().filter(|&t| is_right(t)).collect();
    let (mut ends, is_row) = if right.len() == open {
        (right, false)
    } else {
        // A key in one line over the plot. A text alone up there is a title, and numbers there belong to an axis.
        let in_line = |t: usize| {
            let words = |u: &usize| number(&texts[*u].words).is_none() && (mid_y(texts[*u].at) - mid_y(texts[t].at)).abs() <= 6.0;
            beside.iter().copied().filter(words).collect::<Vec<_>>()
        };
        (beside.iter().map(|&t| in_line(t)).find(|line| line.len() == open && open > 1).unwrap_or_default(), true)
    };
    if open == 0 || ends.len() != open {
        return taken;
    }
    let mut rows: Vec<usize> = (0..names.len()).filter(|&i| names[i].is_none()).collect();
    if is_row {
        ends.sort_by(|&a, &b| mid_x(texts[a].at).total_cmp(&mid_x(texts[b].at)));
    } else {
        ends.sort_by(|&a, &b| mid_y(texts[a].at).total_cmp(&mid_y(texts[b].at)));
        from_the_top(&mut rows);
    }
    for (i, t) in rows.into_iter().zip(ends) {
        names[i] = Some((texts[t].words.clone(), false));
        used.push(t);
        taken.push(texts[t].id);
    }
    // With a name at the end of a bar or line, the names were not in a key.
    if !is_row {
        taken.clear();
    }
    taken
}

fn is_keyed(keys: &[Key], text: &Shape) -> bool {
    keys.iter().any(|k| k.text.id == text.id)
}

/// The small square of color just left of a text, as in a key.
fn square<'a>(swatches: &[&'a Shape], text: &Shape) -> Option<&'a Shape> {
    let beside = |s: &&&Shape| (mid_y(s.at) - mid_y(text.at)).abs() <= 8.0 && (-4.0..=16.0).contains(&(text.at.left - s.at.left - s.at.width));
    swatches.iter().find(beside).copied()
}

/// Takes the names that the keys give to the color of one series alone. Gives back the shapes of the texts taken.
fn by_color(names: &mut [Option<(String, bool)>], colors: &[Paint], keys: &[Key]) -> Vec<u32> {
    let mut taken = Vec::new();
    for (i, color) in colors.iter().enumerate() {
        if colors.iter().filter(|other| *other == color).count() != 1 {
            continue;
        }
        if let Some(key) = keys.iter().find(|k| Paint::Color(k.color) == *color) {
            names[i] = Some((key.text.words.clone(), true));
            taken.push(key.text.id);
        }
    }
    taken
}

/// Each series keeps the color it has on the slide; where one is not known, ours go on as usual.
fn colors_of(colors: &[Paint], model: &SequenceChartModel) -> Vec<u32> {
    let own = |(i, paint): (usize, &Paint)| match paint {
        Paint::Color(rgb) => *rgb,
        _ => model.own_color(i),
    };
    colors.iter().enumerate().map(own).collect()
}

fn model_of(kind: Kind, written: &Written, chart: &Chart, title: &str, used: &[usize], texts: &[&Shape]) -> SequenceChartModel {
    let mut model = SequenceChartModel::new("thinkcell", kind, Rect { left: 0.0, top: 0.0, width: 0.0, height: 0.0 });
    // A name of the key is no title.
    let is_taken = used.iter().any(|&t| texts[t].words == title) && title != chart.title;
    model.title = if is_taken { String::new() } else { title.to_string() };
    let is_percent = written.shares || chart.is_percent;
    model.number_format = if is_percent { NumberFormatKind::Percent } else { NumberFormatKind::Number };
    model.label_content = if written.shares {
        LabelContentMode::Percent
    } else if written.parts || !written.over && chart.series.iter().any(|s| s.labelled) {
        LabelContentMode::Value
    } else {
        LabelContentMode::None
    };
    (model.prefix, model.suffix) = if is_percent { (String::new(), "%".into()) } else { (written.prefix.clone(), written.suffix.clone()) };
    // With no label to go by, as many places as the numbers need, up to two.
    let needed = || {
        let values = chart.series.iter().flat_map(|s| s.values.iter().flatten());
        values.map(|v| (0..2).find(|&d| (v * 10f64.powi(d)).fract().abs() < 1e-6).unwrap_or(2) as u8).max().unwrap_or(0)
    };
    model.decimals = written.decimals.unwrap_or_else(needed);
    model.decimal_comma = written.comma;
    model.unit_pow = written.pow;
    model.use_tc_round = false;
    model.show_totals = written.totals;
    model.taken_over = true;
    model
}

/// Scatter and bubble charts: one point in each row, named by the text closest to it.
fn points(chart: &Chart, plot: Rect, texts: &[&Shape], keys: &[Key], title: &str) -> Result<Made, String> {
    let is_bubble = chart.tag == "bubbleChart";
    let points: Vec<(usize, f64, f64, Option<f64>)> = chart
        .series
        .iter()
        .enumerate()
        .flat_map(|(s, one)| {
            (0..one.values.len()).filter_map(move |i| Some((s, one.xs.get(i).copied().flatten()?, one.values[i]?, one.sizes.get(i).copied().flatten())))
        })
        .collect();
    if points.is_empty() {
        return Err("This chart is empty.".into());
    }
    let range = |[min, max]: [Option<f64>; 2], values: Vec<f64>| {
        let (low, high) = values.iter().fold((0f64, 0f64), |(low, high), &v| (low.min(v), high.max(v)));
        let (min, max) = (min.unwrap_or(low), max.unwrap_or(high * 1.05));
        (min, if max > min { max - min } else { 1.0 })
    };
    let x = range(chart.across, points.iter().map(|p| p.1).collect());
    let y = range(chart.upright, points.iter().map(|p| p.2).collect());
    let at = |p: &(usize, f64, f64, Option<f64>)| (plot.left + (p.1 - x.0) / x.1 * plot.width, plot.top + plot.height - (p.2 - y.0) / y.1 * plot.height);
    let inside = |s: &Shape| (plot.left - 5.0..=plot.left + plot.width + 5.0).contains(&mid_x(s.at)) && (plot.top - 5.0..=plot.top + plot.height + 5.0).contains(&mid_y(s.at));

    // A number beside a point is one of its own.
    for text in texts.iter().filter(|t| inside(t) && !is_keyed(keys, t)) {
        let Some(number) = number(&text.words) else { continue };
        let is_one = points.iter().any(|p| [Some(p.1), Some(p.2), p.3].into_iter().flatten().any(|v| says(&number, v, false).is_some()));
        if !is_one && !number.plus {
            return Err(format!("A label on the slide says {}, and the chart holds no such number.", text.words));
        }
    }
    // The largest bubble is a quarter of the smaller side of the plot, unless scaled; sizes go by area.
    let biggest = points.iter().filter_map(|p| p.3).fold(0.0, f64::max);
    let largest = 0.25 * plot.width.min(plot.height) * chart.bubble_scale / 100.0;
    let radius = |size: Option<f64>| size.filter(|_| is_bubble && biggest > 0.0).map_or(0.0, |size| largest * (size.max(0.0) / biggest).sqrt() / 2.0);
    // Each name goes to one point, the pairs with the least room between them first.
    let mut pairs: Vec<(f64, f64, usize, usize)> = Vec::new();
    for (t, text) in texts.iter().enumerate().filter(|(_, t)| inside(t) && !is_keyed(keys, t) && number(&t.words).is_none()) {
        for (p, point) in points.iter().enumerate() {
            let (px, py) = at(point);
            let room = outside(px, text.at.left, text.at.width).hypot(outside(py, text.at.top, text.at.height)) - radius(point.3);
            if room <= 15.0 {
                pairs.push((room.max(0.0), (mid_x(text.at) - px).hypot(mid_y(text.at) - py), t, p));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut named: Vec<Option<usize>> = vec![None; points.len()];
    let mut used = Vec::new();
    for (_, _, t, p) in pairs {
        if named[p].is_none() && !used.contains(&t) {
            named[p] = Some(t);
            used.push(t);
        }
    }
    let colors: Vec<Paint> = chart.series.iter().map(|s| s.paint).collect();
    let mut groups: Vec<Option<(String, bool)>> = chart.series.iter().map(|s| s.name.clone().map(|name| (name, true))).collect();
    let taken = by_color(&mut groups, &colors, keys);
    used.extend((0..texts.len()).filter(|&t| taken.contains(&texts[t].id)));

    let mut sheet = Datasheet::new("thinkcell", 1, 1);
    let header: &[&str] = if is_bubble { &["Label", "X", "Y", "Size", "Group"] } else { &["Label", "X", "Y", "Group"] };
    for (c, name) in header.iter().enumerate() {
        sheet.set_cell(0, c, *name);
    }
    let has_names = named.iter().any(Option::is_some);
    let mut guessed = Vec::new();
    for (i, (point, name)) in points.iter().zip(&named).enumerate() {
        let row = i + 1;
        if has_names {
            sheet.set_cell(row, 0, name.map_or_else(|| format!("Point {row}"), |t| as_text(&texts[t].words)));
            guessed.push((row, 0));
        }
        let numbers = [Some(point.1), Some(point.2)].into_iter().chain(is_bubble.then_some(point.3));
        for (c, v) in numbers.enumerate() {
            if let Some(v) = v {
                sheet.set_cell(row, c + 1, format_number(v, None));
            }
        }
        // Without a key one series needs no name, and several get one to tell them apart.
        let group = groups[point.0].clone().or_else(|| (chart.series.len() > 1).then(|| (format!("Group {}", point.0 + 1), false)));
        if let Some((words, is_sure)) = group {
            sheet.set_cell(row, header.len() - 1, as_text(&words));
            if !is_sure {
                guessed.push((row, header.len() - 1));
            }
        }
    }
    let kind = if is_bubble { Kind::Bubble } else { Kind::Scatter };
    let mut model = model_of(kind, &Written::default(), chart, title, &used, texts);
    model.label_content = LabelContentMode::SeriesName;
    model.scatter.show_size_key = false;
    model.series_colors = colors_of(&colors, &model);
    let scale = if chart.is_percent { 100.0 } else { 1.0 };
    for (set, lying, ends, scale) in [(&mut model.category_axis, true, chart.across, 1.0), (&mut model.value_axis, false, chart.upright, scale)] {
        take_axis(set, chart.drawn[usize::from(!lying)], ends, scale, is_written(texts, plot, lying, ends, scale));
    }
    guessed.sort_unstable();
    Ok((model, sheet, guessed, taken))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    // A frame of 400 × 300 at (100, 100); the plot in it is 320 × 240 at (140, 130).
    const FRAME: [f64; 4] = [100.0, 100.0, 400.0, 300.0];
    const PLOT: &str = r#"<c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.1"/><c:w val="0.8"/><c:h val="0.8"/></c:manualLayout></c:layout>"#;
    /// Where three names stand under the plot.
    const UNDER: [f64; 3] = [193.0, 300.0, 407.0];

    fn xfrm(at: [f64; 4]) -> String {
        let [x, y, w, h] = at.map(|v| (v * 12700.0) as i64);
        format!(r#"<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/>"#)
    }

    fn shape(id: u32, at: [f64; 4], fill: &str, words: &str) -> String {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S{id}"/><p:cNvSpPr/><p:nvPr><p:custDataLst><p:tags r:id="tc"/></p:custDataLst></p:nvPr></p:nvSpPr><p:spPr><a:xfrm>{}</a:xfrm>{fill}</p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>{words}</a:t></a:r></a:p></p:txBody></p:sp>"#,
            xfrm(at)
        )
    }

    /// A text of think-cell, its middle at (x, y).
    fn label(id: u32, words: &str, x: f64, y: f64) -> String {
        shape(id, [x - 20.0, y - 7.0, 40.0, 14.0], "", words)
    }

    /// A small square of this color.
    fn swatch(id: u32, rgb: &str, x: f64, y: f64) -> String {
        shape(id, [x - 4.0, y - 4.0, 8.0, 8.0], &fill(rgb), "")
    }

    fn fill(rgb: &str) -> String {
        match rgb {
            "" => "<a:noFill/>".into(),
            scheme if scheme.starts_with("accent") => format!(r#"<a:solidFill><a:schemeClr val="{scheme}"/></a:solidFill>"#),
            rgb => format!(r#"<a:solidFill><a:srgbClr val="{rgb}"/></a:solidFill>"#),
        }
    }

    fn frame(id: u32, chart: &str, at: [f64; 4]) -> String {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Chart {id}"/><p:cNvGraphicFramePr/><p:nvPr><p:custDataLst><p:tags r:id="tc"/></p:custDataLst></p:nvPr></p:nvGraphicFramePr><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData><c:chart r:id="{chart}"/></a:graphicData></a:graphic></p:graphicFrame>"#,
            xfrm(at)
        )
    }

    fn cache(tag: &str, values: &[f64]) -> String {
        let points: String = values.iter().enumerate().filter(|(_, v)| v.is_finite()).map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#)).collect();
        format!(r#"<c:{tag}><c:numRef><c:f>Sheet1!A1</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:{tag}>"#, values.len())
    }

    fn series(i: usize, rgb: &str, values: &str) -> String {
        format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:spPr>{}</c:spPr>{values}</c:ser>"#, fill(rgb))
    }

    fn part(plot: &str) -> String {
        format!(r#"<?xml version="1.0"?><c:chartSpace><c:chart><c:plotArea>{PLOT}{plot}</c:plotArea></c:chart></c:chartSpace>"#)
    }

    /// Columns (`col`) or bars (`bar`); a color of "" is a bar that is not seen.
    fn bars(dir: &str, grouping: &str, reversed: bool, rows: &[(&str, &[f64])]) -> String {
        let series: String = rows.iter().enumerate().map(|(i, (rgb, values))| series(i, rgb, &cache("val", values))).collect();
        let way = if reversed { "maxMin" } else { "minMax" };
        part(&format!(
            r#"<c:barChart><c:barDir val="{dir}"/><c:grouping val="{grouping}"/>{series}<c:gapWidth val="80"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="{way}"/></c:scaling></c:catAx>"#
        ))
    }

    fn lines(rows: &[(&str, &[f64])]) -> String {
        let line = |(i, (rgb, values)): (usize, &(&str, &[f64]))| {
            format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:spPr><a:ln>{}</a:ln></c:spPr>{}</c:ser>"#, fill(rgb), cache("val", values))
        };
        let series: String = rows.iter().enumerate().map(line).collect();
        part(&format!(r#"<c:lineChart><c:grouping val="standard"/>{series}<c:axId val="1"/><c:axId val="2"/></c:lineChart>"#))
    }

    /// Points, with a size each for bubbles. X goes from 0 to 4, Y from 0 to 40.
    fn dots(sizes: bool, xs: &[f64], ys: &[f64], size: &[f64]) -> String {
        let third = if sizes { cache("bubbleSize", size) } else { String::new() };
        let ser = series(0, "1F4E79", &format!("{}{}{third}", cache("xVal", xs), cache("yVal", ys)));
        let tag = if sizes { "bubbleChart" } else { "scatterChart" };
        let axis = |id: u32, at: &str, max: u32| {
            format!(r#"<c:valAx><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/><c:max val="{max}"/><c:min val="0"/></c:scaling><c:axPos val="{at}"/></c:valAx>"#)
        };
        part(&format!(r#"<c:{tag}>{ser}<c:axId val="1"/><c:axId val="2"/></c:{tag}>{}{}"#, axis(1, "b", 4), axis(2, "l", 40)))
    }

    /// Slides of shapes and their charts; the chart of the link `c0` is the first one.
    fn deck(slides: &[(Vec<String>, Vec<String>)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: String, text: String| {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        };
        let link = |id: &str, kind: &str, target: &str| format!(r#"<Relationship Id="{id}" Type="http://x/{kind}" Target="{target}"/>"#);
        let ids: String = (0..slides.len()).map(|i| format!(r#"<p:sldId id="{}" r:id="s{i}"/>"#, 256 + i)).collect();
        put("ppt/presentation.xml".into(), format!("<p:presentation><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"));
        let links: String = (0..slides.len()).map(|i| link(&format!("s{i}"), "slide", &format!("slides/slide{i}.xml"))).collect();
        put("ppt/_rels/presentation.xml.rels".into(), format!("<Relationships>{links}</Relationships>"));
        put("ppt/tags/tag1.xml".into(), r#"<p:tagLst><p:tag name="THINKCELLSHAPEDONOTDELETE" val="made-up"/></p:tagLst>"#.into());
        put("ppt/tags/tag2.xml".into(), format!(r#"<p:tagLst><p:tag name="{TAG_ORIGINALS}" val="1"/></p:tagLst>"#));
        for (s, (shapes, charts)) in slides.iter().enumerate() {
            put(format!("ppt/slides/slide{s}.xml"), format!("<p:sld><p:cSld><p:spTree>{}</p:spTree></p:cSld></p:sld>", shapes.concat()));
            let mut links = link("tc", "tags", "../tags/tag1.xml") + &link("l", "slideLayout", "../slideLayouts/slideLayout1.xml");
            if shapes.concat().contains(KEPT) {
                links += &link("cc", "tags", "../tags/tag2.xml");
            }
            for (c, chart) in charts.iter().enumerate() {
                links += &link(&format!("c{c}"), "chart", &format!("../charts/chart{s}{c}.xml"));
                put(format!("ppt/charts/chart{s}{c}.xml"), chart.clone());
            }
            put(format!("ppt/slides/_rels/slide{s}.xml.rels"), format!("<Relationships>{links}</Relationships>"));
        }
        let rels = |id: &str, kind: &str, target: &str| format!("<Relationships>{}</Relationships>", link(id, kind, target));
        put("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels("m", "slideMaster", "../slideMasters/slideMaster1.xml"));
        put("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels("t", "theme", "../theme/theme1.xml"));
        put("ppt/theme/theme1.xml".into(), r#"<a:theme><a:clrScheme><a:accent1><a:srgbClr val="AA0000"/></a:accent1><a:accent2><a:sysClr val="x" lastClr="00BB00"/></a:accent2></a:clrScheme></a:theme>"#.into());
        zip.finish().unwrap().into_inner()
    }

    /// In the shapes of a made-up slide: it has our tag for a copy with originals.
    const KEPT: &str = "<!-- kept -->";

    #[test]
    fn a_chart_on_a_copy_with_originals_is_known_as_kept() {
        let one = |more: &str| (vec![frame(2, "c0", FRAME), more.to_string()], vec![bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])])]);
        let found = charts(&deck(&[one(""), one(KEPT)])).unwrap();
        assert_eq!(found.iter().map(|one| one.is_kept).collect::<Vec<_>>(), [false, true]);
    }

    /// The only chart of a deck of one slide.
    fn only(shapes: Vec<String>, chart: String) -> Result<Converted, String> {
        let mut found = charts(&deck(&[(shapes, vec![chart])])).unwrap();
        assert_eq!(found.len(), 1);
        found.remove(0).chart
    }

    fn converted(shapes: Vec<String>, chart: String) -> Converted {
        only(shapes, chart).unwrap_or_else(|why| panic!("{why}"))
    }

    fn why(shapes: Vec<String>, chart: String) -> String {
        only(shapes, chart).err().expect("this chart should stay as it is")
    }

    /// The typed cells, `|` between them.
    fn sheet(made: &Converted) -> String {
        let row = |r| (0..made.sheet.cols).map(|c| made.sheet.get_raw(r, c)).collect::<Vec<_>>().join("|");
        (0..made.sheet.rows).map(row).collect::<Vec<_>>().join("\n")
    }

    /// Two series in three columns, with its title, the names under the columns, a key and a total over each column.
    fn stacked() -> (Vec<String>, String) {
        let mut shapes = vec![frame(2, "c0", FRAME), label(3, "Revenue, €m", 200.0, 110.0)];
        shapes.extend(["2023", "2024", "2025"].iter().zip(UNDER).enumerate().map(|(i, (name, x))| label(10 + i as u32, name, x, 385.0)));
        shapes.extend([label(20, "Services", 520.0, 200.0), swatch(21, "2E75B6", 490.0, 200.0), label(22, "Products", 520.0, 220.0), swatch(23, "1F4E79", 490.0, 220.0)]);
        for (i, (low, high, total)) in [("1.0", "4.5", "5.5"), ("2.0", "5.0", "7.0"), ("3.0", "6.0", "9.0")].iter().enumerate() {
            let (i, x) = (i as u32, UNDER[i]);
            shapes.extend([label(30 + i, low, x, 340.0), label(40 + i, high, x, 260.0), label(50 + i, total, x, 125.0)]);
        }
        (shapes, bars("col", "stacked", false, &[("1F4E79", &[1.0, 2.0, 3.0]), ("2E75B6", &[4.5, 5.0, 6.0])]))
    }

    /// The color of one point alone; "" makes it unseen.
    fn point(i: usize, rgb: &str) -> String {
        format!(r#"<c:dPt><c:idx val="{i}"/><c:spPr>{}</c:spPr></c:dPt>"#, fill(rgb))
    }

    /// A label of the chart itself, on its first point, written as `format` says.
    fn labelled(format: &str, own: &str) -> String {
        let own = if own.is_empty() { String::new() } else { format!("<c:tx><c:rich><a:p><a:r><a:t>{own}</a:t></a:r></a:p></c:rich></c:tx>") };
        let format = format.replace('"', "&quot;");
        format!(r#"<c:dLbls><c:dLbl><c:idx val="0"/>{own}<c:numFmt formatCode="{format}" sourceLinked="0"/><c:showVal val="1"/></c:dLbl><c:showVal val="0"/></c:dLbls>"#)
    }

    /// A chart with `what` in its first series.
    fn with(chart: String, what: &str) -> String {
        let values = if chart.contains("<c:val>") { "<c:val>" } else { "<c:xVal>" };
        chart.replacen(values, &format!("{what}{values}"), 1)
    }

    /// A line chart as think-cell draws it: points joined by lines.
    fn joined(xs: &[f64], rows: &[(&str, &[f64])]) -> String {
        let line = |(i, (rgb, ys)): (usize, &(&str, &[f64]))| {
            format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:spPr><a:ln>{}</a:ln></c:spPr>{}{}</c:ser>"#, fill(rgb), cache("xVal", xs), cache("yVal", ys))
        };
        let series: String = rows.iter().enumerate().map(line).collect();
        let axis = |id: u32, at: &str, min: f64, max: f64| {
            format!(r#"<c:valAx><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/><c:max val="{max}"/><c:min val="{min}"/></c:scaling><c:delete val="0"/><c:axPos val="{at}"/></c:valAx>"#)
        };
        part(&format!(r#"<c:scatterChart>{series}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>{}{}"#, axis(1, "b", xs[0], xs[xs.len() - 1]), axis(2, "l", 0.0, 10.0)))
    }

    /// A short line of this color, as in the key of a line chart.
    fn dash(id: u32, rgb: &str, x: f64, y: f64) -> String {
        format!(
            r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="L{id}"/><p:cNvCxnSpPr/><p:nvPr><p:custDataLst><p:tags r:id="tc"/></p:custDataLst></p:nvPr></p:nvCxnSpPr><p:spPr><a:xfrm>{}</a:xfrm><a:ln>{}</a:ln></p:spPr></p:cxnSp>"#,
            xfrm([x - 9.0, y, 18.0, 0.0]),
            fill(rgb)
        )
    }

    /// The only chart of a deck of one slide, with all that was found about it.
    fn found(shapes: Vec<String>, chart: String) -> Found {
        charts(&deck(&[(shapes, vec![chart])])).unwrap().remove(0)
    }

    /// The same with a value axis from 0 to 10, so that a bar of 5 ends half way up the plot, at y 250.
    fn scaled(chart: String) -> String {
        let axis = r#"<c:valAx><c:scaling><c:orientation val="minMax"/><c:max val="10"/><c:min val="0"/></c:scaling><c:axPos val="l"/></c:valAx>"#;
        chart.replace("</c:plotArea>", &format!("{axis}</c:plotArea>"))
    }

    /// The texts that ours writes with these roles.
    fn drawn(made: &Converted, role: &str) -> Vec<String> {
        let chart = crate::sequence::compile_sequence_chart(&made.model, &extract_series_from_datasheet(&made.sheet), None);
        chart.overlay_shapes.iter().filter(|s| s.role == role).filter_map(|s| s.text.clone()).collect()
    }

    #[test]
    fn names_at_the_ends_of_lines_win_over_a_key_of_another_chart() {
        let (left, right) = ([20.0, 100.0, 300.0, 300.0], [360.0, 100.0, 300.0, 300.0]);
        let mut shapes = vec![frame(2, "c0", left), frame(3, "c1", right)];
        shapes.extend([swatch(4, "1F4E79", 34.0, 80.0), label(5, "Home", 62.0, 80.0), swatch(6, "2E75B6", 104.0, 80.0), label(7, "Away", 132.0, 80.0)]);
        shapes.extend([label(10, "Japan", 650.0, 300.0), label(11, "Europe", 650.0, 160.0)]);
        let columns = bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0]), ("2E75B6", &[3.0, 4.0])]);
        let found = charts(&deck(&[(shapes, vec![columns, lines(&[("1F4E79", &[1.0, 2.0]), ("accent1", &[4.0, 9.0])])])])).unwrap();
        let sheets: Vec<String> = found.iter().map(|f| sheet(f.chart.as_ref().unwrap())).collect();
        assert_eq!(sheets, ["|Category 1|Category 2\nHome|1|2\nAway|3|4", "|Category 1|Category 2\nJapan|1|2\nEurope|4|9"]);
    }

    #[test]
    fn a_number_over_its_only_column_is_a_total_and_one_in_it_is_a_part() {
        let chart = || scaled(bars("col", "stacked", false, &[("1F4E79", &[5.0, 8.0, 6.0])]));
        let with_labels = |y: [f64; 3]| {
            let mut shapes = vec![frame(2, "c0", FRAME)];
            shapes.extend(["5", "8", "6"].iter().zip(UNDER).zip(y).enumerate().map(|(i, ((words, x), y))| label(3 + i as u32, words, x, y)));
            converted(shapes, chart())
        };
        // One inside its column does not turn the others into parts.
        let over = with_labels([240.0, 168.0, 300.0]);
        assert_eq!((over.model.show_totals, over.model.label_content), (true, LabelContentMode::None));
        assert_eq!(drawn(&over, "chart_total_label"), ["5", "8", "6"]);
        let inside = with_labels([300.0, 280.0, 210.0]);
        assert_eq!((inside.model.show_totals, inside.model.label_content), (false, LabelContentMode::Value));
        assert_eq!(drawn(&inside, "chart_seg_label"), ["5", "8", "6"]);
    }

    #[test]
    fn a_waterfall_keeps_the_numbers_at_its_bars() {
        let parts: [(&str, &[f64]); 2] = [("", &[0.0, 4.0, 0.0]), ("1F4E79", &[4.0, 2.0, 6.0])];
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend(["4", "2", "6"].iter().zip(UNDER).enumerate().map(|(i, (words, x))| label(3 + i as u32, words, x, 200.0)));
        let made = converted(shapes, bars("col", "stacked", false, &parts));
        assert!(made.model.show_totals);
        assert_eq!(drawn(&made, "chart_total_label"), ["4", "2", "6"]);
        // Also numbers that are of the chart itself.
        let chart = bars("col", "stacked", false, &parts);
        let at = chart.rfind("<c:val>").unwrap();
        let chart = format!("{}{}{}", &chart[..at], labelled("General", ""), &chart[at..]);
        assert!(converted(vec![frame(2, "c0", FRAME)], chart).model.show_totals);
    }

    #[test]
    fn the_size_of_the_texts_is_taken_over() {
        let sized = |shape: String, size: u32| shape.replace("<a:r><a:t>", &format!(r#"<a:r><a:rPr lang="en" sz="{size}"/><a:t>"#));
        let chart = || bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]);
        let with_sizes = |sizes: &[u32]| {
            let mut shapes = vec![frame(2, "c0", FRAME)];
            // What list styles and ends of paragraphs say is not seen.
            let unseen = r#"<a:lstStyle><a:defRPr sz="4000"/></a:lstStyle><a:p><a:endParaRPr sz="4000"/></a:p><a:p>"#;
            shapes.extend(sizes.iter().enumerate().map(|(i, &size)| sized(label(3 + i as u32, "North", 220.0, 385.0), size).replacen("<a:p>", unseen, 1)));
            converted(shapes, chart()).model.label_pt
        };
        assert_eq!(with_sizes(&[1400, 1400, 1000]), Some(14.0));
        assert_eq!(with_sizes(&[1400, 1000]), Some(10.0));
        assert_eq!((with_sizes(&[400]), with_sizes(&[4000])), (Some(8.0), Some(24.0)));
        assert_eq!(with_sizes(&[]), None);
        // A text with no size on its runs has that of its own list style, once.
        let listed = |id: u32, runs: &str| {
            let style = r#"<a:lstStyle><a:lvl1pPr><a:defRPr sz="1600"/></a:lvl1pPr></a:lstStyle><a:p>"#;
            label(id, "North", 220.0, 385.0).replacen("<a:p>", style, 1).replace("<a:r><a:t>North</a:t></a:r>", runs)
        };
        let run = |sz: &str| format!("<a:r><a:rPr {sz}/><a:t>a</a:t></a:r>");
        let size = |texts: Vec<String>| converted([vec![frame(2, "c0", FRAME)], texts].concat(), chart()).model.label_pt;
        assert_eq!(size(vec![listed(3, &run("").repeat(3))]), Some(16.0));
        assert_eq!(size(vec![listed(3, &run(r#"sz="1200""#))]), Some(12.0));
        assert_eq!(size(vec![listed(3, &run("").repeat(3)), listed(4, &run(r#"sz="1200""#).repeat(2))]), Some(12.0));
    }

    #[test]
    fn columns_of_other_colors_become_series_of_their_own() {
        let chart = || with(scaled(bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0, 3.0, 4.0])])), &(point(2, "2E75B6") + &point(3, "2E75B6")));
        let shapes = vec![frame(2, "c0", FRAME), label(3, "4", 420.0, 260.0)];
        let made = converted(shapes.clone(), chart());
        assert_eq!(sheet(&made), "|Category 1|Category 2|Category 3|Category 4\n|1|2||\n|||3|4");
        assert_eq!((made.model.kind, made.model.series_colors.clone(), made.model.show_totals), (Kind::StackedColumn, vec![0x1F4E79, 0x2E75B6], true));
        assert_eq!(drawn(&made, "chart_total_label"), ["1", "2", "3", "4"]);
        let key = vec![swatch(4, "1F4E79", 154.0, 110.0), label(5, "Old", 182.0, 110.0), swatch(6, "2E75B6", 224.0, 110.0), label(7, "New", 252.0, 110.0)];
        let names = ["a", "b", "c", "d"].iter().zip([180.0, 260.0, 340.0, 420.0]).enumerate().map(|(i, (name, x))| label(10 + i as u32, name, x, 385.0));
        let made = converted([shapes, key, names.collect()].concat(), chart());
        assert_eq!(sheet(&made), "|a|b|c|d\nOld|1|2||\nNew|||3|4");
    }

    #[test]
    fn labels_of_the_chart_at_the_outside_end_stand_over_their_column() {
        let at = |place: &str| {
            let place = if place.is_empty() { String::new() } else { format!(r#"<c:dLblPos val="{place}"/>"#) };
            format!(r#"<c:dLbls>{place}<c:showVal val="1"/></c:dLbls>"#)
        };
        let made = |grouping: &str, place: &str, texts: Vec<String>| {
            let chart = with(scaled(bars("col", grouping, false, &[("1F4E79", &[5.0, 8.0])])), &at(place));
            let made = converted([vec![frame(2, "c0", FRAME)], texts].concat(), chart);
            (made.model.show_totals, made.model.label_content)
        };
        let over = (true, LabelContentMode::None);
        let within = (false, LabelContentMode::Value);
        assert_eq!([made("stacked", "outEnd", vec![]), made("clustered", "", vec![])], [over; 2]);
        assert_eq!([made("stacked", "", vec![]), made("clustered", "ctr", vec![])], [within; 2]);
        // A text of the slide in its column says otherwise.
        assert_eq!(made("clustered", "", vec![label(3, "5", 220.0, 300.0)]), within);
        // Also when the columns are split by color.
        let chart = with(bars("col", "clustered", false, &[("1F4E79", &[5.0, 8.0])]), &(point(1, "2E75B6") + &at("")));
        let split = converted(vec![frame(2, "c0", FRAME)], chart);
        assert_eq!((split.model.show_totals, split.model.label_content), over);
        assert_eq!(drawn(&split, "chart_total_label"), ["5", "8"]);
    }

    #[test]
    fn labels_of_the_chart_moved_out_of_their_column_are_totals() {
        // Centered labels of columns of 5, 5 and 5, pushed up (or right) by these shares of the frame.
        let made = |dir: &str, moves: [f64; 3]| {
            let way = if dir == "col" { "y" } else { "x" };
            let one = |(i, by): (usize, &f64)| {
                let by = if dir == "col" { -by } else { *by };
                format!(r#"<c:dLbl><c:idx val="{i}"/><c:layout><c:manualLayout><c:{way} val="{by}"/></c:manualLayout></c:layout><c:dLblPos val="ctr"/><c:showVal val="1"/></c:dLbl>"#)
            };
            let labels = format!(r#"<c:dLbls>{}<c:showVal val="0"/></c:dLbls>"#, moves.iter().enumerate().map(one).collect::<String>());
            let mut chart = scaled(bars(dir, "stacked", false, &[("1F4E79", &[5.0, 5.0, 5.0])]));
            if dir == "bar" {
                chart = chart.replace(r#"axPos val="l""#, r#"axPos val="b""#);
            }
            let made = converted(vec![frame(2, "c0", FRAME)], with(chart, &labels));
            (made.model.show_totals, made.model.label_content)
        };
        let (over, within) = ((true, LabelContentMode::None), (false, LabelContentMode::Value));
        // Half a column of 5 is 60 pt high, a fifth of the frame; half such a bar is 80 pt long, also a fifth.
        for dir in ["col", "bar"] {
            assert_eq!([made(dir, [0.3, 0.3, 0.0]), made(dir, [0.1, 0.1, 0.3])], [over, within], "{dir}");
        }
    }

    #[test]
    fn a_total_of_a_waterfall_can_be_a_filled_part_of_its_unseen_series() {
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend(["Start", "Up", "Down", "End"].iter().zip([180.0, 260.0, 340.0, 420.0]).enumerate().map(|(i, (name, x))| label(3 + i as u32, name, x, 385.0)));
        shapes.push(label(10, "100", 180.0, 200.0));
        let chart = bars("col", "stacked", false, &[("", &[100.0, 100.0, 90.0, 90.0]), ("2E75B6", &[f64::NAN, 20.0, 30.0, f64::NAN])]);
        let chart = with(chart, &(point(0, "1F4E79") + &point(3, "FF0000")));
        let made = converted([shapes.clone(), vec![label(11, "90", 420.0, 200.0)]].concat(), chart.clone());
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Waterfall, "|Start|Up|Down|End\n|100|20|-30|="));
        let colors = [crate::sequence::PART_UP, crate::sequence::PART_DOWN, crate::sequence::PART_TOTAL].map(|part| made.model.part_colors.get(&part).copied());
        assert_eq!(colors, [Some(0x2E75B6), Some(0x2E75B6), Some(0xFF0000)]);
        // As behind a break in the axis: the bar is shorter than the total it stands for.
        assert_eq!(
            why([shapes, vec![label(11, "500", 420.0, 200.0)]].concat(), chart),
            "A label says 500, its data says 90. A break in the axis does this."
        );
    }

    #[test]
    fn columns_that_touch_are_a_marimekko_only_without_a_name_each() {
        let touching = |grouping| bars("col", grouping, false, &[("1F4E79", &[1.0, 2.0])]).replace(r#"gapWidth val="80""#, r#"gapWidth val="0""#);
        let named = vec![frame(2, "c0", FRAME), label(3, "North", 220.0, 385.0), label(4, "South", 380.0, 385.0)];
        // A gap of 0 means the look's own gap in our model, so 1 is as close as it gets.
        assert_eq!(converted(named.clone(), touching("stacked")).model.gap_width_pct, 1);
        assert_eq!(why(named[..2].to_vec(), touching("stacked")), "Marimekko charts cannot be converted yet.");
        assert_eq!(why(named, touching("percentStacked")), "Marimekko charts cannot be converted yet.");
    }

    #[test]
    fn a_number_can_be_written_as_a_rough_one() {
        // The ratio beside the plot is a number too, and so no name.
        let mut shapes = vec![frame(2, "c0", FRAME), label(3, "~1.4x", 490.0, 250.0)];
        // The last column has one part only, so its total could be taken for that part's label.
        shapes.extend(["~23", "~27", "~15"].iter().zip(UNDER).enumerate().map(|(i, (number, x))| label(4 + i as u32, number, x, 125.0)));
        let made = converted(shapes, bars("col", "stacked", false, &[("1F4E79", &[11.0, 14.0, 15.0]), ("2E75B6", &[12.0, 13.0, 0.0])]));
        assert_eq!(sheet(&made), "|Category 1|Category 2|Category 3\n|11|14|15\n|12|13|0");
        let model = &made.model;
        // Totals alone are labelled.
        assert_eq!((model.prefix.as_str(), model.decimals, model.show_totals, model.label_content), ("~", 0, true, LabelContentMode::None));
    }

    #[test]
    fn the_labels_of_the_chart_say_how_its_numbers_are_written() {
        let chart = || bars("col", "clustered", false, &[("1F4E79", &[12.300000000000002, 45.6])]);
        let shapes = vec![frame(2, "c0", FRAME)];
        let made = converted(shapes.clone(), with(chart(), &labelled(r##""€"#,##0.00"k";"-""€"#,##0.00"k""##, "")));
        let model = &made.model;
        // Over clustered columns, where PowerPoint puts them unasked.
        assert_eq!((model.prefix.as_str(), model.suffix.as_str(), model.decimals, model.show_totals), ("€", "k", 2, true));
        let made = converted(shapes.clone(), with(chart(), &labelled(r##"0"%""##, "")));
        assert_eq!((made.model.suffix.as_str(), made.model.decimals, made.model.number_format), ("%", 0, NumberFormatKind::Number));
        assert_eq!(converted(shapes.clone(), chart()).model.label_content, LabelContentMode::None);
        // A label written over by hand shows its own words.
        assert_eq!(why(shapes, with(chart(), &labelled("General", "99"))), "A label says 99, its data says 12.");
    }

    #[test]
    fn one_key_serves_all_the_charts_of_its_slide() {
        let (left, right) = ([20.0, 100.0, 300.0, 300.0], [360.0, 100.0, 300.0, 300.0]);
        let mut shapes = vec![frame(2, "c0", left), frame(3, "c1", right)];
        shapes.extend([swatch(4, "1F4E79", 34.0, 80.0), label(5, "Plan", 62.0, 80.0), swatch(6, "2E75B6", 104.0, 80.0), label(7, "Actual", 132.0, 80.0)]);
        shapes.extend(["Ann", "Ben", "Cy", "Di"].iter().zip([110.0, 230.0, 450.0, 570.0]).enumerate().map(|(i, (name, x))| label(10 + i as u32, name, x, 385.0)));
        let chart = |a: f64| bars("col", "clustered", false, &[("1F4E79", &[a, a + 1.0]), ("2E75B6", &[a + 2.0, a + 3.0])]);
        let found = charts(&deck(&[(shapes, vec![chart(1.0), chart(5.0)])])).unwrap();
        let sheets: Vec<String> = found.iter().map(|f| sheet(f.chart.as_ref().unwrap())).collect();
        assert_eq!(sheets, ["|Ann|Ben\nPlan|1|2\nActual|3|4", "|Cy|Di\nPlan|5|6\nActual|7|8"]);
    }

    #[test]
    fn a_key_can_name_the_columns_of_a_single_series() {
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend([swatch(3, "1F4E79", 154.0, 110.0), label(4, "Before", 182.0, 110.0), swatch(5, "2E75B6", 224.0, 110.0), label(6, "After", 252.0, 110.0)]);
        let made = converted(shapes, with(bars("col", "stacked", false, &[("2E75B6", &[1.0, 4.0])]), &point(0, "1F4E79")));
        assert_eq!(sheet(&made), "|Before|After\n|1|\n||4");
        assert_eq!(made.model.series_colors, [0x1F4E79, 0x2E75B6]);
        assert_eq!(made.guessed, [(0, 1), (0, 2)]);
    }

    #[test]
    fn points_joined_by_lines_are_a_line_chart() {
        // The first point is at the left end of the plot, where half of its label stands outside.
        let shapes = vec![frame(2, "c0", FRAME), label(3, "1", 138.0, 335.0)];
        let years = [2020.0, 2021.0, 2022.0];
        let made = converted(shapes.clone(), joined(&years, &[("1F4E79", &[1.0, 2.0, 3.0])]));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Line, "|2020|2021|2022\n|1|2|3"));
        assert_eq!((made.model.series_colors.clone(), made.guessed.clone()), (vec![0x1F4E79], vec![]));
        assert_eq!(why(shapes.clone(), joined(&years, &[("1F4E79", &[5.0, 2.0, 3.0])])), "A label says 1, its data says 5.");
        // Ours stand in even steps and have no holes.
        for chart in [joined(&years, &[("1F4E79", &[1.0, f64::NAN, 3.0])]), joined(&[2020.0, 2021.0, 2025.0], &[("1F4E79", &[1.0, 2.0, 3.0])])] {
            assert_eq!(why(shapes.clone(), chart), "The lines of this chart have gaps or uneven steps, which cannot be converted yet.");
        }
    }

    #[test]
    fn a_line_in_a_key_names_the_line_of_its_color() {
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend([dash(3, "1F4E79", 154.0, 110.0), label(4, "Low", 184.0, 110.0), dash(5, "2E75B6", 224.0, 110.0), label(6, "High", 254.0, 110.0)]);
        let made = converted(shapes, joined(&[1.0, 2.0], &[("2E75B6", &[4.0, 5.0]), ("1F4E79", &[1.0, 2.0])]));
        assert_eq!(sheet(&made), "|1|2\nHigh|4|5\nLow|1|2");
        assert_eq!(made.guessed, []);
    }

    #[test]
    fn names_beside_the_only_column_belong_to_its_parts() {
        // Right of the bar, which ends at 389, and still over the plot.
        let shapes = vec![frame(2, "c0", FRAME), label(3, "Only", 300.0, 385.0), label(4, "Top", 420.0, 150.0), label(5, "Mid", 420.0, 220.0), label(6, "Low", 420.0, 300.0)];
        let made = converted(shapes, bars("col", "stacked", false, &[("1F4E79", &[70.0]), ("2E75B6", &[45.0]), ("accent1", &[40.0])]));
        assert_eq!(sheet(&made), "|Only\nLow|70\nMid|45\nTop|40");
    }

    #[test]
    fn a_name_beside_its_point_or_bubble_is_found() {
        let long = |id, x: f64, y: f64, words| shape(id, [x, y - 7.0, 90.0, 14.0], "", words);
        let shapes = vec![frame(2, "c0", FRAME), long(3, 225.0, 310.0, "Alpha Industries"), long(4, 385.0, 190.0, "Beta Industries")];
        let made = converted(shapes, dots(false, &[1.0, 3.0], &[10.0, 30.0], &[]));
        assert_eq!(sheet(&made), "Label|X|Y|Group\nAlpha Industries|1|10|\nBeta Industries|3|30|");
        // Bubbles of 30 and 60 pt across.
        let shapes = vec![frame(2, "c0", FRAME), long(3, 240.0, 310.0, "Alpha"), long(4, 415.0, 190.0, "Beta")];
        let made = converted(shapes, dots(true, &[1.0, 3.0], &[10.0, 30.0], &[25.0, 100.0]));
        assert_eq!(sheet(&made), "Label|X|Y|Size|Group\nAlpha|1|10|25|\nBeta|3|30|100|");
    }

    #[test]
    fn a_stacked_column_chart_comes_back_as_it_was_put_in() {
        let (shapes, chart) = stacked();
        let mut found = charts(&deck(&[(shapes, vec![chart])])).unwrap();
        let found = found.remove(0);
        assert_eq!((found.slide, found.slide_id, found.shape_id, found.title.as_str()), (1, 256, 2, "Revenue, €m"));
        let made = found.chart.unwrap();
        assert_eq!(sheet(&made), "|2023|2024|2025\nProducts|1|2|3\nServices|4.5|5|6");
        let model = &made.model;
        assert_eq!((model.kind, model.title.as_str(), model.decimals, model.show_totals, model.gap_width_pct), (Kind::StackedColumn, "Revenue, €m", 1, true, 80));
        assert_eq!((model.number_format, model.prefix.as_str(), model.suffix.as_str()), (NumberFormatKind::Number, "", ""));
        assert_eq!(model.series_colors, [0x1F4E79, 0x2E75B6]);
        // What stood under the chart still shows.
        assert!(model.taken_over);
        // All of it, from the title to the key.
        let b = model.bounds_pt;
        assert_eq!([b.left, b.top, b.width, b.height].map(f64::round), [100.0, 100.0, 440.0, 300.0]);
        // The names under the columns are matched by their place; the key by its color.
        assert_eq!(made.guessed, [(0, 1), (0, 2), (0, 3)]);
        assert_eq!(found.shapes.len(), 18);
        let data = extract_series_from_datasheet(&made.sheet);
        assert_eq!((data.categories.len(), data.series[1].values.clone()), (3, vec![4.5, 5.0, 6.0]));
    }

    #[test]
    fn bars_are_read_from_the_top_down() {
        // As PowerPoint draws it unless told otherwise, the first category is at the bottom.
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend([label(3, "Bottom", 120.0, 330.0), label(4, "Middle", 120.0, 250.0), label(5, "Top", 120.0, 170.0)]);
        let chart = bars("bar", "clustered", false, &[("1F4E79", &[1.0, 2.0, 3.0]), ("2E75B6", &[4.0, 5.0, 6.0])]);
        let made = converted(shapes.clone(), chart);
        // The same within a group, so the second series is the upper one.
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::ClusteredBar, "|Top|Middle|Bottom\n|6|5|4\n|3|2|1"));
        assert_eq!(made.model.series_colors, [0x2E75B6, 0x1F4E79]);
        let made = converted(shapes, bars("bar", "stacked", true, &[("1F4E79", &[1.0, 2.0, 3.0])]));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::StackedBar, "|Top|Middle|Bottom\n|1|2|3"));
    }

    #[test]
    fn a_chart_of_shares_reads_labels_in_percent() {
        let mut shapes = vec![frame(2, "c0", FRAME), label(3, "North", 220.0, 385.0), label(4, "South", 380.0, 385.0)];
        shapes.extend([label(5, "30%", 220.0, 340.0), label(6, "70%", 220.0, 200.0), label(7, "40%", 380.0, 320.0), label(8, "60%", 380.0, 180.0)]);
        let chart = bars("col", "percentStacked", false, &[("accent1", &[3.0, 4.0]), ("accent2", &[7.0, 6.0])]);
        let made = converted(shapes, chart);
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Stacked100Column, "|North|South\n|3|4\n|7|6"));
        assert_eq!((made.model.number_format, made.model.label_content, made.model.decimals), (NumberFormatKind::Percent, LabelContentMode::Percent, 0));
        // The colors of the theme, as they look on this slide.
        assert_eq!(made.model.series_colors, [0xAA0000, 0x00BB00]);
    }

    #[test]
    fn a_line_chart_matches_the_names_at_the_ends_of_its_lines() {
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend(["Q1", "Q2", "Q3"].iter().zip(UNDER).enumerate().map(|(i, (name, x))| label(3 + i as u32, name, x, 385.0)));
        // The name higher up belongs to the line that ends higher up.
        shapes.extend([label(10, "Japan", 490.0, 300.0), label(11, "Europe", 490.0, 160.0)]);
        let made = converted(shapes, lines(&[("1F4E79", &[1.0, 2.0, 3.0]), ("2E75B6", &[4.0, 5.0, 9.0])]));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Line, "|Q1|Q2|Q3\nJapan|1|2|3\nEurope|4|5|9"));
        assert_eq!(made.guessed, [(0, 1), (0, 2), (0, 3), (1, 0), (2, 0)]);
    }

    #[test]
    fn a_waterfall_is_read_from_its_bars_that_are_not_seen() {
        let names = ["Start", "Price", "Cost", "End"];
        let at = [180.0, 260.0, 340.0, 420.0];
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend(names.iter().zip(at).enumerate().map(|(i, (name, x))| label(3 + i as u32, name, x, 385.0)));
        shapes.extend(["420", "60", "-28", "452"].iter().zip(at).enumerate().map(|(i, (number, x))| label(10 + i as u32, number, x, 200.0)));
        let parts: [(&str, &[f64]); 2] = [("", &[0.0, 420.0, 452.0, 0.0]), ("1F4E79", &[420.0, 60.0, 28.0, 452.0])];
        let made = converted(shapes.clone(), bars("col", "stacked", false, &parts));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Waterfall, "|Start|Price|Cost|End\n|420|60|-28|="));
        for part in [crate::sequence::PART_UP, crate::sequence::PART_DOWN, crate::sequence::PART_TOTAL] {
            assert_eq!(made.model.part_colors.get(&part), Some(&0x1F4E79));
        }
        let data = extract_series_from_datasheet(&made.sheet);
        assert_eq!(data.totals, [true, false, false, true]);
        // Bars that do not follow one another, as behind a break in the axis.
        let broken: [(&str, &[f64]); 2] = [("", &[0.0, 120.0, 152.0, 0.0]), ("1F4E79", &[120.0, 60.0, 28.0, 452.0])];
        assert_eq!(why(shapes, bars("col", "stacked", false, &broken)), "The bars of this waterfall do not follow one another, perhaps because of a break in the axis.");
    }

    #[test]
    fn scatter_and_bubble_charts_give_one_point_in_each_row() {
        // (1, 10) is at (220, 310), (3, 30) at (380, 190).
        let shapes = vec![frame(2, "c0", FRAME), label(3, "Alpha", 245.0, 310.0), label(4, "Beta", 405.0, 190.0)];
        let made = converted(shapes.clone(), dots(false, &[1.0, 3.0], &[10.0, 30.0], &[]));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Scatter, "Label|X|Y|Group\nAlpha|1|10|\nBeta|3|30|"));
        assert_eq!(made.guessed, [(1, 0), (2, 0)]);
        let made = converted(shapes, dots(true, &[1.0, 3.0], &[10.0, 30.0], &[5.0, 8.0]));
        assert_eq!((made.model.kind, sheet(&made).as_str()), (Kind::Bubble, "Label|X|Y|Size|Group\nAlpha|1|10|5|\nBeta|3|30|8|"));
    }

    #[test]
    fn two_charts_on_one_slide_keep_their_own_names() {
        let (left, right) = ([20.0, 100.0, 300.0, 300.0], [360.0, 100.0, 300.0, 300.0]);
        let shapes = vec![
            // Listed from left to right, however they stand in the file.
            frame(3, "c1", right),
            frame(2, "c0", left),
            label(4, "Ann", 110.0, 385.0),
            label(5, "Ben", 230.0, 385.0),
            label(6, "Cy", 450.0, 385.0),
            label(7, "Di", 570.0, 385.0),
        ];
        let chart = |a: f64, b: f64| bars("col", "clustered", false, &[("1F4E79", &[a, b])]);
        let found = charts(&deck(&[(shapes, vec![chart(1.0, 2.0), chart(3.0, 4.0)])])).unwrap();
        let sheets: Vec<String> = found.iter().map(|f| sheet(f.chart.as_ref().unwrap())).collect();
        assert_eq!(sheets, ["|Ann|Ben\n|1|2", "|Cy|Di\n|3|4"]);
        let shapes: Vec<&[u32]> = found.iter().map(|f| &f.shapes[..]).collect();
        assert_eq!(shapes, [[2, 4, 5], [3, 6, 7]]);
    }

    #[test]
    fn a_label_moved_by_hand_keeps_its_column() {
        let (mut shapes, chart) = stacked();
        shapes.retain(|s| !s.contains(r#"id="11""#) && !s.contains(r#"id="41""#));
        // The name in the middle was pulled down and to the right, its upper number out of the column.
        shapes.extend([label(11, "2024", 345.0, 405.0), label(41, "5.0", 355.0, 230.0)]);
        let made = converted(shapes, chart);
        assert!(sheet(&made).starts_with("|2023|2024|2025\n"), "{}", sheet(&made));
    }

    #[test]
    fn a_missing_name_leaves_a_marked_stand_in() {
        let (mut shapes, chart) = stacked();
        shapes.retain(|s| !s.contains(r#"id="11""#) && !s.contains(r#"id="23""#));
        let made = converted(shapes, chart);
        assert_eq!(sheet(&made), "|2023|Category 2|2025\nProducts|1|2|3\nServices|4.5|5|6");
        // Without its square of color the second name of the key is matched by its place.
        assert_eq!(made.guessed, [(0, 1), (0, 2), (0, 3), (1, 0)]);
    }

    #[test]
    fn a_label_that_says_another_number_stops_the_chart() {
        let (mut shapes, chart) = stacked();
        shapes.push(label(60, "400", 193.0, 300.0));
        assert_eq!(why(shapes, chart), "A label says 400, its data says 6.");
        // A difference arrow says something else on purpose.
        let (mut shapes, chart) = stacked();
        shapes.push(label(60, "+27%", 250.0, 150.0));
        converted(shapes, chart);
    }

    #[test]
    fn a_title_alone_over_the_plot_names_no_series() {
        let shapes = vec![frame(2, "c0", FRAME), label(3, "Revenue, €m", 200.0, 110.0)];
        let made = converted(shapes, bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]));
        assert_eq!((made.model.title.as_str(), sheet(&made).as_str()), ("Revenue, €m", "|Category 1|Category 2\n|1|2"));
    }

    #[test]
    fn a_key_under_the_plot_names_the_series_and_no_category() {
        // Under the second column, where its own name is gone.
        let shapes = vec![frame(2, "c0", FRAME), label(3, "North", 220.0, 385.0), label(4, "Plan", 380.0, 405.0), swatch(5, "1F4E79", 354.0, 405.0)];
        let made = converted(shapes, bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]));
        assert_eq!(sheet(&made), "|North|Category 2\nPlan|1|2");
    }

    #[test]
    fn a_percent_sign_that_is_only_written_changes_no_number() {
        let chart = bars("col", "clustered", false, &[("1F4E79", &[30.0, 70.0])]).replace("General", "0&quot;%&quot;");
        assert_eq!(sheet(&converted(vec![frame(2, "c0", FRAME)], chart)), "|Category 1|Category 2\n|30|70");
        let chart = bars("col", "clustered", false, &[("1F4E79", &[0.3, 0.7])]).replace("General", "0%");
        assert_eq!(sheet(&converted(vec![frame(2, "c0", FRAME)], chart)), "|Category 1|Category 2\n|30|70");
    }

    #[test]
    fn a_label_on_its_column_is_not_excused_by_the_next_one() {
        // Both say 20, each in the middle of its column, and the second column holds 25.
        let shapes = vec![frame(2, "c0", FRAME), label(3, "20", 220.0, 250.0), label(4, "20", 380.0, 250.0)];
        let chart = bars("col", "clustered", false, &[("1F4E79", &[20.0, 25.0])]);
        assert_eq!(why(shapes, chart), "A label says 20, its data says 25.");
    }

    #[test]
    fn a_bar_hidden_on_its_own_stops_the_chart() {
        let hidden = r#"<c:dPt><c:idx val="1"/><c:spPr><a:noFill/></c:spPr></c:dPt><c:val>"#;
        let chart = bars("col", "stacked", false, &[("1F4E79", &[1.0, 2.0])]).replace("<c:val>", hidden);
        assert_eq!(why(vec![frame(2, "c0", FRAME)], chart), "Some bars of this chart cannot be seen, which cannot be read yet.");
    }

    #[test]
    fn the_numbers_of_an_axis_name_no_series() {
        // At the top of the scale a number can stand a hair above the plot.
        let shapes = vec![frame(2, "c0", FRAME), label(3, "2", 115.0, 129.0)];
        let made = converted(shapes, bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]));
        assert_eq!(sheet(&made), "|Category 1|Category 2\n|1|2");
    }

    #[test]
    fn a_rounded_label_tells_a_step_down_to_nothing_from_a_total() {
        let shapes = vec![frame(2, "c0", FRAME), label(3, "28", 220.0, 200.0), label(4, "-28", 380.0, 200.0)];
        let made = converted(shapes, bars("col", "stacked", false, &[("", &[0.0, 0.0]), ("1F4E79", &[28.4, 28.4])]));
        assert_eq!(sheet(&made), "|Category 1|Category 2\n|28.4|-28.4");
    }

    #[test]
    fn a_shape_written_twice_for_old_and_new_powerpoint_counts_once() {
        let (mut shapes, chart) = stacked();
        let twice = format!("<mc:AlternateContent><mc:Choice>{0}</mc:Choice><mc:Fallback>{0}</mc:Fallback></mc:AlternateContent>", label(11, "2024", 300.0, 385.0));
        shapes.retain(|s| !s.contains(r#"id="11""#));
        shapes.push(twice);
        let found = found(shapes, chart);
        assert_eq!(found.shapes.len(), 18);
        let made = found.chart.unwrap();
        assert!(sheet(&made).starts_with("|2023|2024|2025\n"), "{}", sheet(&made));
    }

    #[test]
    fn the_color_of_one_point_is_not_that_of_its_series() {
        let point = r#"<c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr></c:dPt>"#;
        let chart = bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]).replace(r#"<c:spPr><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></c:spPr>"#, &point.repeat(2));
        // The series keeps that of the theme, and the point gets a series of its own.
        assert_eq!(converted(vec![frame(2, "c0", FRAME)], chart).model.series_colors, [0xFF0000, 0xAA0000]);
    }

    #[test]
    fn what_cannot_be_read_says_why_and_stops_no_other() {
        let shapes = vec![frame(2, "c0", FRAME)];
        let empty = bars("col", "stacked", false, &[("1F4E79", &[f64::NAN, f64::NAN])]);
        assert_eq!(why(shapes.clone(), empty), "This chart is empty.");
        let damaged = "<c:chartSpace><c:chart><c:plotArea><c:barChart>".to_string();
        assert_eq!(why(shapes.clone(), damaged), "The numbers of this chart cannot be read.");
        for (tag, said) in [
            ("areaChart", "Area charts cannot be converted yet."),
            ("pieChart", "Pie charts cannot be converted yet."),
            ("doughnutChart", "Pie charts cannot be converted yet."),
            ("radarChart", "This kind of chart cannot be converted yet."),
        ] {
            let chart = part(&format!("<c:{tag}>{}</c:{tag}>", series(0, "1F4E79", &cache("val", &[1.0]))));
            assert_eq!(why(shapes.clone(), chart), said);
        }
        let mekko = bars("col", "percentStacked", false, &[("1F4E79", &[1.0, 2.0])]).replace(r#"gapWidth val="80""#, r#"gapWidth val="0""#);
        assert_eq!(why(shapes.clone(), mekko), "Marimekko charts cannot be converted yet.");
        let both = bars("col", "clustered", false, &[("1F4E79", &[1.0])]).replace("<c:catAx>", "<c:lineChart></c:lineChart><c:catAx>");
        assert_eq!(why(shapes.clone(), both), "A chart with both columns and lines cannot be converted yet.");
        // One that cannot be read beside one that can.
        let good = bars("col", "clustered", false, &[("1F4E79", &[1.0])]);
        let two = vec![frame(2, "c0", FRAME), frame(3, "c1", [600.0, 100.0, 300.0, 300.0]), frame(4, "gone", FRAME)];
        let found = charts(&deck(&[(two, vec!["junk".into(), good])])).unwrap();
        assert_eq!(found.iter().map(|f| f.chart.is_ok()).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn only_charts_with_the_tag_are_counted() {
        let (shapes, chart) = stacked();
        let ordinary = frame(2, "c0", FRAME).replace(r#"<p:custDataLst><p:tags r:id="tc"/></p:custDataLst>"#, "");
        let bytes = deck(&[(vec![ordinary], vec![chart.clone()]), (shapes.clone(), vec![chart.clone()]), (shapes, vec![chart])]);
        assert_eq!(count(&bytes).unwrap(), 2);
        assert_eq!(charts(&bytes).unwrap().iter().map(|f| f.slide).collect::<Vec<_>>(), [2, 3]);
        assert!(count(b"not a deck").is_err());
    }

    /// A bought deck that stays out of git, so only counts are written here. Without it there is nothing to check.
    #[test]
    fn the_prepared_real_deck_reads_as_counted() {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let Some(bytes) = here.ancestors().find_map(|up| std::fs::read(up.join("artifacts/0-m20/real/collection-45.pptx")).ok()) else { return };
        assert_eq!(count(&bytes), Ok(21));
        let (mut made, mut refused, mut unmarked) = (std::collections::BTreeMap::new(), Vec::new(), 0);
        for found in charts(&bytes).unwrap() {
            match found.chart {
                Ok(chart) => {
                    unmarked += usize::from(chart.guessed.is_empty());
                    *made.entry(format!("{:?}", chart.model.kind)).or_insert(0) += 1;
                }
                Err(why) => refused.push(why),
            }
        }
        let made: Vec<(&str, usize)> = made.iter().map(|(kind, count)| (kind.as_str(), *count)).collect();
        assert_eq!(made, [("Bubble", 1), ("Line", 4), ("Scatter", 1), ("StackedBar", 1), ("StackedColumn", 8), ("Waterfall", 1)]);
        let ending = |end: &str| refused.iter().filter(|why| why.ends_with(end)).count();
        let reasons = [ending("This chart is empty."), ending("A break in the axis does this."), ending("gaps or uneven steps, which cannot be converted yet.")];
        assert_eq!((refused.len(), reasons, unmarked), (5, [2, 2, 1], 4));
    }

    /// The chart of ours, drawn as the plugin does it: in the style of the deck.
    fn compiled(model: &SequenceChartModel, made: &Converted) -> crate::sequence::CompiledSequenceChart {
        let mut model = model.clone();
        model.start_in(crate::style::Look::CRIMSON);
        crate::sequence::compile_sequence_chart(&model, &extract_series_from_datasheet(&made.sheet), None)
    }

    fn near(at: RectPtBaseline, [x, y, w, h]: [f64; 4]) -> bool {
        [at.left - x, at.top - y, at.width - w, at.height - h].iter().all(|off| off.abs() < 0.01)
    }

    fn sized(shapes: Vec<String>, size: u32) -> Vec<String> {
        shapes.into_iter().map(|shape| shape.replace("<a:r><a:t>", &format!(r#"<a:r><a:rPr lang="en" sz="{size}"/><a:t>"#))).collect()
    }

    /// A chart with a value axis from 0 to 20 in steps of 5, and `how` it is drawn.
    fn valued(chart: String, how: &str) -> String {
        let axis = format!(r#"<c:valAx><c:scaling><c:max val="20"/><c:min val="0"/></c:scaling>{how}<c:axPos val="l"/><c:majorUnit val="5"/></c:valAx>"#);
        chart.replace("</c:plotArea>", &format!("{axis}</c:plotArea>"))
    }

    #[test]
    fn the_plot_keeps_its_place_and_grows_with_the_chart() {
        let (shapes, chart) = stacked();
        let made = converted(sized(shapes, 1400), chart);
        assert!(near(compiled(&made.model, &made).plot_rect_pt, [140.0, 130.0, 320.0, 240.0]), "{:?}", compiled(&made.model, &made).plot_rect_pt);
        let mut twice = made.model.clone();
        let b = twice.bounds_pt;
        twice.bounds_pt = RectPtBaseline { width: 2.0 * b.width, height: 2.0 * b.height, ..b };
        assert!(near(compiled(&twice, &made).plot_rect_pt, [b.left + 2.0 * (140.0 - b.left), b.top + 2.0 * (130.0 - b.top), 640.0, 480.0]));
        // Lying bars need other room.
        let mut flipped = made.model.clone();
        (flipped.kind, flipped.flipped) = (flipped.kind.flip(), true);
        assert!(!near(compiled(&flipped, &made).plot_rect_pt, [140.0, 130.0, 320.0, 240.0]));
        // A line whose first point stood on the axis still begins there.
        let line = converted(vec![frame(2, "c0", FRAME)], joined(&[1.0, 2.0, 3.0], &[("1F4E79", &[2.0, 4.0, 3.0])]));
        assert_eq!(line.model.category_axis.from_edge, Some(true));
        let points = converted(vec![frame(2, "c0", FRAME)], dots(false, &[1.0, 3.0], &[10.0, 30.0], &[]));
        assert!(near(compiled(&points.model, &points).plot_rect_pt, [140.0, 130.0, 320.0, 240.0]));
    }

    #[test]
    fn totals_are_as_large_as_the_other_labels_and_not_bold() {
        let (shapes, chart) = stacked();
        let made = converted(sized(shapes, 1400), chart);
        let drawn = compiled(&made.model, &made);
        let totals: Vec<_> = drawn.overlay_shapes.iter().filter(|s| s.role == "chart_total_label").map(|s| (s.font_size_pt, s.bold)).collect();
        assert_eq!(totals, [(14.0, false); 3]);
    }

    #[test]
    fn points_stand_where_they_stood() {
        // (0, 0), (4, 40) and (1, 10) on a plot of 320 by 240 at (140, 130).
        for sizes in [false, true] {
            let made = converted(vec![frame(2, "c0", FRAME)], dots(sizes, &[0.0, 4.0, 1.0], &[0.0, 40.0, 10.0], &[5.0, 8.0, 3.0]));
            let mut at: Vec<(f64, f64)> = compiled(&made.model, &made)
                .fallback_geometry_shapes
                .iter()
                .filter(|s| s.role == "chart_fb_point")
                .map(|s| (s.bounds_pt.left + s.bounds_pt.width / 2.0, s.bounds_pt.top + s.bounds_pt.height / 2.0))
                .collect();
            // Large bubbles are drawn first.
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (at, was) in at.iter().zip([(140.0, 370.0), (220.0, 310.0), (460.0, 130.0)]) {
                assert!((at.0 - was.0).abs() < 0.01 && (at.1 - was.1).abs() < 0.01, "{at:?} {was:?}");
            }
            assert_eq!(at.len(), 3);
        }
    }

    #[test]
    fn a_number_on_a_thin_part_stays_where_the_original_had_one() {
        // No room beside the columns, and none on the middle part either: only the first two had a number there.
        let chart = bars("col", "stacked", false, &[("1F4E79", &[500.0, 500.0, 500.0]), ("2E75B6", &[10.0, 10.0, 10.0])]).replace(r#"gapWidth val="80""#, r#"gapWidth val="10""#);
        let mut shapes = vec![frame(2, "c0", FRAME)];
        shapes.extend(UNDER.iter().enumerate().map(|(i, &x)| label(10 + i as u32, "500", x, 260.0)));
        shapes.extend(UNDER.iter().take(2).enumerate().map(|(i, &x)| label(20 + i as u32, "10", x, 133.0)));
        let made = converted(shapes, chart);
        let shown = compiled(&made.model, &made);
        let thin: Vec<&str> = shown.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label" && s.text.as_deref() == Some("10")).map(|s| s.cc_shape_id.rsplit('_').next().unwrap()).collect();
        assert_eq!(thin, ["c0", "c1"]);
        // The part is lower than the text, so its color is behind the number too.
        assert!(on_its_part(&shown, "s1_c0"), "it lies on its part");
        let number = shown.overlay_shapes.iter().find(|s| s.cc_shape_id.ends_with("_lbl_s1_c0")).unwrap();
        assert_eq!((number.fill_rgb, number.text_rgb), (Some(0x2E75B6), Some(0xFFFFFF)));
        // The second bar is short: with room between them, both its numbers would leave their parts.
        let chart = bars("bar", "stacked", false, &[("BFBFBF", &[400.0, 50.0]), ("1F4E79", &[440.0, 55.0])]);
        let numbers = [("400", 210.0, 310.0), ("440", 370.0, 310.0), ("50", 149.0, 190.0), ("55", 167.0, 190.0)];
        let shapes = numbers.iter().enumerate().map(|(i, &(words, x, y))| label(10 + i as u32, words, x, y)).collect();
        let made = converted(sized([vec![frame(2, "c0", FRAME)], shapes].concat(), 1400), chart);
        assert_eq!(made.model.their_labels.len(), 4);
        let shown = compiled(&made.model, &made);
        for name in ["s0_c0", "s1_c0", "s0_c1", "s1_c1"] {
            assert!(on_its_part(&shown, name), "{name}");
        }
    }

    /// Whether the number of this part has the same middle as the part.
    fn on_its_part(chart: &crate::sequence::CompiledSequenceChart, name: &str) -> bool {
        let middle = |shapes: &[crate::sequence::CompiledShape], id: String| shapes.iter().find(|s| s.cc_shape_id.ends_with(&id)).map(|s| (mid_x(s.bounds_pt), mid_y(s.bounds_pt))).unwrap();
        let (number, part) = (middle(&chart.overlay_shapes, format!("_lbl_{name}")), middle(&chart.fallback_geometry_shapes, format!("_fb_{name}")));
        (number.0 - part.0).abs() < 0.1 && (number.1 - part.1).abs() < 0.1
    }

    #[test]
    fn the_first_column_of_a_waterfall_keeps_its_color_and_steps_have_the_signs_they_had() {
        let steps: [(&str, &[f64]); 2] = [("", &[0.0, 100.0, 120.0]), ("1F4E79", &[100.0, 20.0, 0.0])];
        let chart = with(bars("col", "stacked", false, &steps), &point(2, "FF0000"));
        let made = |step: &str| {
            let shapes = vec![frame(2, "c0", FRAME), label(3, "100", UNDER[0], 300.0), label(4, step, UNDER[1], 180.0), label(5, "120", UNDER[2], 300.0)];
            converted(shapes, chart.clone())
        };
        let totals = |made: &Converted| compiled(&made.model, made).overlay_shapes.into_iter().filter(|s| s.role == "chart_total_label").filter_map(|s| s.text).collect::<Vec<_>>();
        let plain = made("20");
        let fills: Vec<u32> = compiled(&plain.model, &plain).fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").filter_map(|s| s.fill_rgb).collect();
        assert_eq!(fills, [0x1F4E79, 0x1F4E79, 0xFF0000]);
        assert_eq!(totals(&plain), ["100", "20", "120"]);
        assert_eq!(totals(&made("+20")), ["100", "+20", "120"]);
    }

    #[test]
    fn columns_that_touched_still_touch() {
        let chart = bars("col", "stacked", false, &[("1F4E79", &[5.0, 8.0])]).replace(r#"gapWidth val="80""#, r#"gapWidth val="0""#);
        let made = converted(vec![frame(2, "c0", FRAME), label(3, "North", 220.0, 385.0), label(4, "South", 380.0, 385.0)], chart);
        let bars: Vec<RectPtBaseline> = compiled(&made.model, &made).fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").map(|s| s.bounds_pt).collect();
        assert!((bars[1].left - bars[0].left - bars[0].width).abs() < 0.01, "{bars:?}");
    }

    #[test]
    fn names_under_the_columns_stay_inside_the_chart_and_under_the_plot() {
        let (shapes, chart) = stacked();
        let made = converted(sized(shapes, 1400), chart);
        let names: Vec<_> = compiled(&made.model, &made).overlay_shapes.into_iter().filter(|s| s.role == "chart_cat_label").collect();
        assert_eq!(names.len(), 3);
        for name in names {
            let b = name.bounds_pt;
            // The plot ends at 370 and the chart at 400. A line of 14 pt stands in the middle of its box.
            assert!(b.top + b.height <= 400.01 && b.top + b.height / 2.0 - 7.0 >= 370.0, "{b:?}");
        }
    }

    #[test]
    fn the_value_axis_shows_what_the_original_showed() {
        let columns = || bars("col", "clustered", false, &[("1F4E79", &[9.0, 4.0])]);
        let shown = |chart: String, texts: Vec<String>| {
            let made = converted([vec![frame(2, "c0", FRAME)], texts].concat(), chart);
            let drawn = compiled(&made.model, &made);
            let ticks: Vec<String> = drawn.overlay_shapes.iter().filter(|s| s.role == "chart_axis_tick").filter_map(|s| s.text.clone()).collect();
            let grid = drawn.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_grid" && s.line_weight_pt < 1.0).count();
            let highest = drawn.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").map(|s| s.bounds_pt.height).fold(0.0, f64::max);
            let up = drawn.fallback_geometry_shapes.iter().any(|s| s.role == "chart_axis_line");
            (ticks, grid > 0, up, highest)
        };
        let none: Vec<String> = Vec::new();
        let all = ["0", "5", "10", "15", "20"].map(String::from).to_vec();
        // Deleted: nothing of it, but its scale holds: 9 of 20 on 240 points.
        let (ticks, grid, line, high) = shown(valued(columns(), r#"<c:delete val="1"/>"#), vec![]);
        assert_eq!((ticks, grid, line), (none.clone(), false, false));
        assert!((high - 108.0).abs() < 0.01, "{high}");
        // Drawn, with grid lines that are not to be seen.
        let unseen = r#"<c:delete val="0"/><c:majorGridlines><c:spPr><a:ln><a:noFill/></a:ln></c:spPr></c:majorGridlines>"#;
        let (ticks, grid, line, _) = shown(valued(columns(), unseen), vec![]);
        assert_eq!((ticks, grid, line), (all.clone(), false, true));
        let seen = r#"<c:majorGridlines/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#;
        let (ticks, grid, line, _) = shown(valued(columns(), seen), vec![]);
        assert_eq!((ticks, grid, line), (all.clone(), true, false));
        // think-cell writes the numbers itself: texts beside the plot, where their values are.
        let own = r#"<c:tickLblPos val="none"/>"#;
        assert_eq!(shown(valued(columns(), own), vec![]).0, none);
        assert_eq!(shown(valued(columns(), own), vec![label(3, "0", 118.0, 370.0), label(4, "10", 118.0, 250.0), label(5, "20", 118.0, 130.0)]).0, all);
        // Also for points, both ways.
        let off = dots(false, &[1.0, 3.0], &[10.0, 30.0], &[]).replace("<c:axPos", r#"<c:delete val="1"/><c:axPos"#);
        assert_eq!(shown(off, vec![]).0, none);
    }

    #[test]
    fn names_from_a_key_stay_where_the_key_was() {
        let (shapes, chart) = stacked();
        let made = converted(sized(shapes, 800), chart);
        let shown = compiled(&made.model, &made);
        let at = |role: &str| shown.overlay_shapes.iter().chain(&shown.fallback_geometry_shapes).filter(|s| s.role == role).map(|s| s.bounds_pt).collect::<Vec<_>>();
        assert_eq!(at("chart_series_label").len(), 0);
        // The upper square of the key was at (490, 200).
        let square = at("chart_legend_key")[0];
        // Ours can be a little wider than theirs and is then held on the chart.
        assert!((square.left + square.width / 2.0 - 490.0).abs() < 1.0 && (square.top + square.height / 2.0 - 200.0).abs() < 0.01, "{square:?}");
        // A key of another chart names the series and is not drawn again.
        let (left, right) = ([20.0, 100.0, 300.0, 300.0], [360.0, 100.0, 300.0, 300.0]);
        let shapes = vec![frame(2, "c0", left), frame(3, "c1", right), swatch(4, "1F4E79", 34.0, 80.0), label(5, "Home", 62.0, 80.0), swatch(6, "2E75B6", 104.0, 80.0), label(7, "Away", 132.0, 80.0)];
        let columns = || bars("col", "stacked", false, &[("1F4E79", &[1.0, 2.0]), ("2E75B6", &[3.0, 4.0])]);
        let found = charts(&deck(&[(shapes, vec![columns(), columns()])])).unwrap();
        let second = found[1].chart.as_ref().unwrap();
        assert!(second.model.legend.is_none() && sheet(second).contains("Home"));
        assert_eq!(drawn(second, "chart_series_label"), Vec::<String>::new());
    }

    #[test]
    fn the_legend_lists_in_the_order_of_the_key() {
        let key = vec![swatch(4, "1F4E79", 154.0, 110.0), label(5, "Old", 182.0, 110.0), swatch(6, "2E75B6", 224.0, 110.0), label(7, "New", 252.0, 110.0)];
        for (dir, grouping) in [("bar", "clustered"), ("col", "clustered"), ("col", "stacked"), ("bar", "stacked")] {
            let chart = bars(dir, grouping, false, &[("1F4E79", &[1.0, 2.0]), ("2E75B6", &[3.0, 4.0])]);
            let made = converted([vec![frame(2, "c0", FRAME)], key.clone()].concat(), chart);
            let drawn = compiled(&made.model, &made);
            let mut names: Vec<_> = drawn.overlay_shapes.iter().filter(|s| s.role == "chart_legend_name").map(|s| (s.bounds_pt.left, s.text.clone().unwrap())).collect();
            names.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(names.into_iter().map(|n| n.1).collect::<Vec<_>>(), ["Old", "New"], "{dir} {grouping}");
        }
    }

    #[test]
    fn names_beside_the_last_column_stay_beside_it() {
        let names = vec![label(3, "Southern area", 430.0, 200.0), label(4, "Northern area", 430.0, 320.0)];
        let chart = bars("col", "stacked", false, &[("1F4E79", &[5.0]), ("2E75B6", &[5.0])]);
        let made = converted(sized([vec![frame(2, "c0", FRAME)], names].concat(), 1400), chart);
        let drawn = compiled(&made.model, &made);
        let written: Vec<_> = drawn.overlay_shapes.iter().filter(|s| s.role == "chart_series_label").map(|s| (s.bounds_pt.left, s.text.clone().unwrap())).collect();
        assert_eq!(written.iter().map(|w| w.1.as_str()).collect::<Vec<_>>(), ["Southern area", "Northern area"]);
        // The one column of 320 / 1.8 stands in the middle of the plot.
        let edge = 300.0 + 320.0 / 1.8 / 2.0;
        assert!(written.iter().all(|w| w.0 > edge && w.0 < edge + 15.0), "{written:?}");
    }

    #[test]
    fn names_of_bars_are_as_large_as_theirs_and_not_cut() {
        let names = vec![label(3, "Northwest", 120.0, 190.0), label(4, "Southeast", 120.0, 310.0)];
        let made = converted(sized([vec![frame(2, "c0", FRAME)], names].concat(), 1400), bars("bar", "clustered", false, &[("1F4E79", &[1.0, 2.0])]));
        let drawn = compiled(&made.model, &made);
        let written: Vec<_> = drawn.overlay_shapes.iter().filter(|s| s.role == "chart_cat_label").map(|s| (s.text.clone().unwrap(), s.font_size_pt)).collect();
        assert_eq!(written, [("Northwest".to_string(), 14.0), ("Southeast".to_string(), 14.0)]);
    }

    #[test]
    fn a_converted_bubble_chart_gets_no_key_to_its_sizes() {
        let made = converted(vec![frame(2, "c0", FRAME)], dots(true, &[1.0, 3.0], &[10.0, 30.0], &[5.0, 9.0]));
        assert!(compiled(&made.model, &made).overlay_shapes.iter().all(|s| !s.cc_shape_id.contains("_size_")));
    }

    #[test]
    fn nested_data_label_elements_do_not_panic() {
        let nested = r#"<c:dLbls><c:dLbl><c:idx val="0"/><c:dLbl/><c:showVal val="1"/></c:dLbl><c:showVal val="0"/></c:dLbls>"#;
        let chart = with(bars("col", "clustered", false, &[("1F4E79", &[1.0, 2.0])]), nested);
        let made = converted(vec![frame(2, "c0", FRAME)], chart);
        assert_eq!(made.model.series_colors.len(), 1);
    }
}
