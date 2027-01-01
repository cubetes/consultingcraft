//! Maps: areas colored by a number, tiles, and areas sized by a number. The picks are in `docs/sketches/maps-PICK.md`.

pub mod data;
mod labels;
mod place;
mod starter;
mod steps;

pub use starter::{starter, starter_title};

use crate::labels::ManualLabelOffset;
use crate::legend::{self, Around, LegendEntry, Place};
use crate::palette::{readable_on, text_on};
use crate::sequence::{
    apply_manual_offset, free_chart, make_text_shape, text_width, title_shape, two_lines, CompiledSequenceChart, CompiledShape, CompiledShapeKind, LabelContentMode, SequenceChartKind,
    SequenceChartModel, SequenceData,
};
use cc_datasheet::EvalValue;
use cc_ooxml::persistence::RectPtBaseline;
use data::{atlas, plain, turn, Area, Atlas, Point, Ring, Section, PLACES};
use labels::{box4, overlap, Box4, Fit, Item, Raster};
use place::{area_of, near};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapView {
    /// Every area in its place, colored.
    #[default]
    Map,
    /// One tile of the same size each.
    Tiles,
    /// Areas as large as their number.
    Size,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MapSettings {
    /// The id of one of [`data::PLACES`].
    pub place: String,
    pub view: MapView,
    /// By size: circles instead of true shapes. None is what fits the map: circles for the world.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circles: Option<bool>,
    /// Where a new color begins, smallest first. Empty is round numbers that fit the data.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<f64>,
    /// Names in the sheet that were looked at and do not belong on the map, as [`data::plain`] writes them.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub left_out: BTreeSet<String>,
}

impl MapSettings {
    pub fn atlas(&self) -> &'static Atlas {
        // A map from a later version is drawn as the first one rather than not at all.
        atlas(&self.place).or_else(|| atlas(data::PLACES[0].0)).expect("the maps of the plugin")
    }

    pub fn has_circles(&self) -> bool {
        self.circles.unwrap_or(self.place == "world")
    }
}

/// A name in the sheet that is on no map.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unknown {
    /// Its row in the sheet.
    pub row: usize,
    pub typed: String,
    /// The one area that was probably meant, as it is shown.
    pub meant: Option<String>,
}

/// What the sheet says about one area.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub area: usize,
    pub series: usize,
    /// The first column: the color. None is an empty cell or a word that is no number.
    pub value: Option<f64>,
    /// The second column: the size. Without one the first counts for both.
    pub size: Option<f64>,
}

fn number(data: &SequenceData, series: usize, column: usize) -> Option<f64> {
    if data.rows.is_empty() {
        return data.series[series].values.get(column).copied();
    }
    match data.rows.get(*data.series_rows.get(series)?)?.get(column + 1)? {
        EvalValue::Number(v) if v.is_finite() => Some(*v),
        _ => None,
    }
}

/// Every area with a row in the sheet, each once: the last row of an area counts.
pub fn entries(model: &SequenceChartModel, data: &SequenceData) -> Vec<Entry> {
    let atlas = model.map.atlas();
    let mut out: Vec<Entry> = Vec::new();
    for (series, s) in data.series.iter().enumerate() {
        let Some(area) = atlas.find(&s.name).filter(|_| !model.map.left_out.contains(&plain(&s.name))) else { continue };
        out.retain(|e| e.area != area);
        out.push(Entry { area, series, value: number(data, series, 0), size: number(data, series, 1) });
    }
    out
}

/// The names nobody on this map has, but for those that were left out.
pub fn unknown(model: &SequenceChartModel, data: &SequenceData) -> Vec<Unknown> {
    let atlas = model.map.atlas();
    let missing = data.series.iter().enumerate().filter(|(_, s)| !s.name.is_empty() && atlas.find(&s.name).is_none() && !model.map.left_out.contains(&plain(&s.name)));
    missing
        .map(|(i, s)| Unknown { row: data.series_rows.get(i).copied().unwrap_or(i + 1), typed: s.name.clone(), meant: atlas.suggest(&s.name).map(|a| atlas.areas[a].names[0].clone()) })
        .collect()
}

/// What the map does not show of the sheet, when nobody is asked about it.
pub fn note(model: &SequenceChartModel, data: &SequenceData) -> Option<String> {
    let atlas = model.map.atlas();
    let shown = |area: usize| &atlas.areas[area].names[0];
    if let Some(EvalValue::Text(first)) = data.rows.first().and_then(|row| row.first()) {
        if let Some(area) = atlas.find(first) {
            return Some(format!("{} stands in the first row, which is for the headings.", shown(area)));
        }
    }
    let (mut seen, mut twice) = (BTreeSet::new(), BTreeSet::new());
    for area in data.series.iter().filter_map(|s| atlas.find(&s.name)) {
        if !seen.insert(area) {
            twice.insert(area);
        }
    }
    match twice.len() {
        0 => {}
        1 => return Some(format!("{} has more than one row. The last one counts.", shown(*twice.first()?))),
        n => return Some(format!("{n} names have more than one row. The last ones count.")),
    }
    let read = Reading::of(model, data);
    if read.view != MapView::Size {
        return None;
    }
    let drawn: BTreeSet<usize> = read.sizes().iter().map(|s| s.0).collect();
    let missing: Vec<usize> = read.found.iter().map(|e| e.area).filter(|area| !drawn.contains(area)).collect();
    match missing[..] {
        [] => None,
        [one] => Some(format!("{} has no size above zero, so it is not drawn.", shown(one))),
        _ => Some(format!("{} names have no size above zero, so they are not drawn.", missing.len())),
    }
}

/// Colored parts that are no row of the sheet: `STEP` and the ones after it are the colors of the legend, from the smallest
/// number up or in the order of the words.
pub const STEP: usize = 1100;
/// What has no number.
pub const NO_NUMBER: usize = 1199;
/// The one color that the steps are made of. Until somebody picks one, it is the accent of the look.
pub const BASE: usize = 1200;

/// Maps on which everybody knows the codes. The names would fit in half of the areas only.
const KNOWN_BY_CODE: [&str; 2] = ["europe", "united_states"];
/// The size of the smallest label, and of the legend.
const FONT_PT: f64 = 8.0;
const TITLE_H: f64 = 27.0;
/// More than the largest slide has (56 inches).
const MOST_PT: f64 = 5000.0;
/// Between the legend and the map.
const BESIDE_MAP: f64 = 28.0;

/// What the chart makes of the sheet: where every row belongs, and its color.
struct Reading {
    found: Vec<Entry>,
    /// The words of the first column, if it has no numbers.
    words: Vec<String>,
    /// For every row the place of its word.
    word_of: Vec<Option<usize>>,
    limits: Vec<f64>,
    /// The colors of the legend, the smallest number first, and that for no number.
    steps: Vec<u32>,
    gray: u32,
    /// The second column has numbers.
    has_sizes: bool,
    /// Numbers count for the colors as if they were written with so many.
    decimals: u8,
    view: MapView,
}

/// A number as it is written on the chart: 29.6 that is shown as 30 also counts as 30.
fn as_shown(v: f64, decimals: u8) -> f64 {
    let f = 10f64.powi(decimals.into());
    (v * f).round() / f
}

/// Those of the chart. More where different numbers would all be written alike, and for shares such as 0.9 and 0.04, where
/// one would look like a zero.
pub fn decimals_for(model: &SequenceChartModel, values: &[f64]) -> u8 {
    let are_small = values.iter().all(|v| v.abs() < 1.0);
    let is_enough = |d: &u8| {
        let differ = |f: &dyn Fn(f64) -> f64| values.iter().any(|v| f(*v) != f(values[0]));
        let is_lost = |v: &f64| *v != 0.0 && as_shown(*v, *d) == 0.0;
        // More than three nobody can set, and one tiny number would make all the others long.
        (differ(&|v| as_shown(v, *d)) || !differ(&|v| v)) && !(are_small && *d < 3 && values.iter().any(is_lost))
    };
    (model.decimals..=6).find(is_enough).unwrap_or(model.decimals)
}

impl Reading {
    fn of(model: &SequenceChartModel, data: &SequenceData) -> Self {
        let found = entries(model, data);
        let mut words: Vec<String> = Vec::new();
        let mut word_of = vec![None; found.len()];
        if found.iter().all(|e| e.value.is_none()) {
            for (e, at) in found.iter().zip(&mut word_of) {
                let cell = data.series_rows.get(e.series).and_then(|r| data.rows.get(*r)?.get(1));
                let Some(EvalValue::Text(word)) = cell.filter(|c| !c.display_string(None).trim().is_empty()) else { continue };
                let word = word.trim();
                *at = words.iter().position(|w| w.eq_ignore_ascii_case(word)).or_else(|| {
                    words.push(word.into());
                    Some(words.len() - 1)
                });
            }
        }
        let values: Vec<f64> = found.iter().filter_map(|e| e.value).collect();
        let decimals = decimals_for(model, &values);
        let limits = if model.map.limits.is_empty() {
            let shown: Vec<f64> = values.iter().map(|v| as_shown(*v, decimals)).collect();
            steps::limits(&shown, 0.1f64.powi(decimals.into()))
        } else {
            let mut own: Vec<f64> = model.map.limits.iter().copied().filter(|v| v.is_finite()).collect();
            own.sort_by(f64::total_cmp);
            own.dedup();
            own
        };
        let (style, ground) = (model.style(), model.ground());
        let is_calm = model.highlight.is_some();
        let base = if is_calm { style.ink } else { model.part_colors.get(&BASE).copied().unwrap_or(style.accent) };
        let count = if words.is_empty() { limits.len() + 1 } else { words.len() };
        let steps = if words.is_empty() || is_calm { steps::ramp(readable_on(base, ground), ground, count, is_calm) } else { steps::groups(model, count) };
        // Behind a highlight everything is calm, also what somebody gave a color.
        let picked = |part: usize, usual: u32| model.part_colors.get(&part).copied().filter(|_| !is_calm).unwrap_or(usual);
        let steps = steps.into_iter().enumerate().map(|(i, rgb)| picked(STEP + i, rgb)).collect();
        let has_sizes = found.iter().any(|e| e.size.is_some());
        let mut out = Reading { found, words, word_of, limits, steps, gray: picked(NO_NUMBER, steps::gray(model)), has_sizes, decimals, view: model.map.view };
        // Nothing above zero has a size: rather the map than an empty slide.
        if out.view == MapView::Size && out.sizes().is_empty() {
            out.view = MapView::Map;
        }
        out
    }

    fn step_of(&self, entry: usize) -> Option<usize> {
        self.word_of[entry].or_else(|| self.found[entry].value.map(|v| steps::step(as_shown(v, self.decimals), &self.limits)))
    }

    fn fill(&self, model: &SequenceChartModel, entry: usize) -> u32 {
        let series = self.found[entry].series;
        if model.is_lit(series, None) {
            return model.fill(series, None, false);
        }
        let own = model.part_colors.get(&series).copied().filter(|_| model.highlight.is_none());
        own.or_else(|| self.step_of(entry).map(|s| self.steps[s])).unwrap_or(self.gray)
    }

    /// The number that is written on an area.
    fn number(&self, entry: usize) -> Option<f64> {
        let e = &self.found[entry];
        if self.view == MapView::Size && self.has_sizes { e.size } else { e.value }
    }

    /// The areas that can be drawn as large as their number.
    fn sizes(&self) -> Vec<(usize, f64)> {
        let size = |e: &Entry| if self.has_sizes { e.size } else { e.value };
        self.found.iter().filter_map(|e| Some((e.area, size(e).filter(|v| *v > 0.0)?))).collect()
    }

    fn legend(&self, model: &SequenceChartModel, has_gray: bool) -> Vec<LegendEntry> {
        let entry = |part: usize, name: String, rgb: u32| LegendEntry { part, name, rgb, is_line: false };
        let values: Vec<f64> = self.found.iter().filter_map(|e| e.value).collect();
        let texts: Vec<String> = match (self.limits.as_slice(), values.as_slice()) {
            _ if !self.words.is_empty() => self.words.clone(),
            (_, []) => Vec::new(),
            ([], [one, ..]) => vec![SequenceChartModel { decimals: self.decimals, ..model.clone() }.format_value(*one)],
            (l, _) => {
                let texts: Vec<String> = l.iter().map(|v| limit_text(model, *v)).collect();
                // A dash after a minus cannot be read.
                let to = if l[0] < 0.0 { " to " } else { "–" };
                let between = texts.windows(2).map(|w| format!("{}{to}{}", w[0], w[1]));
                [format!("under {}", texts[0])].into_iter().chain(between).chain([format!("{} and more", texts[texts.len() - 1])]).collect()
            }
        };
        let mut out: Vec<LegendEntry> = texts.into_iter().enumerate().map(|(i, t)| entry(STEP + i, t, self.steps[i])).collect();
        // In a column the largest number stands on top; words keep the order of the sheet.
        if self.words.is_empty() && !model.legend.is_some_and(|l| l.row) {
            out.reverse();
        }
        if has_gray {
            out.push(entry(NO_NUMBER, if self.words.is_empty() { "no number" } else { "none" }.into(), self.gray));
        }
        out
    }
}

/// A limit in full, also where the numbers of the chart have fewer decimals.
fn limit_text(model: &SequenceChartModel, v: f64) -> String {
    let is_whole = |d: &u8| ((v * 10f64.powi((*d).into())).round() / 10f64.powi((*d).into()) - v).abs() < 1e-9 * v.abs().max(1e-9);
    let decimals = (0..=6).find(is_whole).unwrap_or(6);
    SequenceChartModel { decimals, ..model.clone() }.format_value(v)
}

fn has_countries(place: &str) -> bool {
    PLACES.iter().find(|p| p.0 == place).is_none_or(|p| p.1 == Section::Countries)
}

/// One area as it is drawn.
struct Mark {
    area: usize,
    /// Its row among those that were found.
    entry: Option<usize>,
    form: Form,
}

/// Where it stands, before the whole map is fitted into its frame.
#[derive(Clone, Copy)]
enum Form {
    /// Its rings, so many times as large and then moved.
    Shape(f64, Point),
    /// Its radius and its middle.
    Circle(f64, Point),
    /// Half its side and its middle.
    Tile(f64, Point),
}

impl Form {
    /// The same after the whole map was made `k` times as large and moved.
    fn on(self, k: f64, by: Point) -> Self {
        let to = |p: Point| (p.0 * k + by.0, p.1 * k + by.1);
        match self {
            Form::Shape(a, p) => Form::Shape(a * k, to(p)),
            Form::Circle(r, p) => Form::Circle(r * k, to(p)),
            Form::Tile(r, p) => Form::Tile(r * k, to(p)),
        }
    }

    /// Its outline. An area that was sized by a number has fewer points: many are nearer to each other than anybody can see.
    fn rings(self, atlas: &Atlas, area: usize, is_sized: bool) -> Vec<Ring> {
        let area = &atlas.areas[area];
        let round = |r: f64, m: Point| (0..64).map(|i| (f64::from(i) * PI / 32.0).sin_cos()).map(|(s, c)| (m.0 + r * c, m.1 + r * s)).collect();
        match self {
            Form::Shape(k, by) => {
                let placed = |r: &Ring| -> Ring { r.iter().map(|p| (p.0 * k + by.0, p.1 * k + by.1)).collect() };
                if is_sized { near(area).iter().map(placed).map(|r| thinned(r, 0.25)).filter(|r| r.len() > 2).collect() } else { area.rings.iter().filter_map(|r| cut(r, atlas.size)).map(|r| placed(&r)).collect() }
            }
            Form::Circle(r, m) => vec![round(r, m)],
            Form::Tile(h, (x, y)) => vec![vec![(x - h, y - h), (x + h, y - h), (x + h, y + h), (x - h, y + h)]],
        }
    }

    fn kind(self) -> CompiledShapeKind {
        match self {
            Form::Shape(..) => CompiledShapeKind::Area,
            Form::Circle(..) => CompiledShapeKind::Oval,
            Form::Tile(..) => CompiledShapeKind::Rect,
        }
    }
}

/// What of a ring lies on the map: around Europe, Russia and the Sahara go on far beyond it.
fn cut(ring: &Ring, (w, h): Point) -> Option<Cow<'_, Ring>> {
    if ring.iter().all(|p| (0.0..=w).contains(&p.0) && (0.0..=h).contains(&p.1)) {
        return Some(Cow::Borrowed(ring));
    }
    let mut out = ring.clone();
    // How far inside of one edge after the other a point lies.
    let edges: [&dyn Fn(Point) -> f64; 4] = [&|p| p.0, &|p| w - p.0, &|p| p.1, &|p| h - p.1];
    for inside in edges {
        let mut kept = Ring::new();
        for (i, b) in out.iter().enumerate() {
            let a = out[(i + out.len() - 1) % out.len()];
            let (da, db) = (inside(a), inside(*b));
            if (da < 0.0) != (db < 0.0) {
                let t = da / (da - db);
                kept.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
            if db >= 0.0 {
                kept.push(*b);
            }
        }
        out = kept;
    }
    (out.len() > 2).then_some(Cow::Owned(out))
}

/// Without the points that are nearer than `least` to the one before them.
fn thinned(ring: Ring, least: f64) -> Ring {
    let mut out = Ring::new();
    for p in ring {
        if out.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) >= least) {
            out.push(p);
        }
    }
    out
}

fn frame_of<'a>(rings: impl Iterator<Item = &'a Ring>) -> RectPtBaseline {
    let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for p in rings.flatten() {
        (a, b) = ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)));
    }
    RectPtBaseline { left: a.0, top: a.1, width: b.0 - a.0, height: b.1 - a.1 }
}

type Sized = Rc<Vec<(f64, Point)>>;
/// The map, whether it has circles, and the size of every area.
type Asked = (String, bool, Vec<(usize, u64)>);

/// As [`place::sized`], which takes too long for a chart that is laid out again with every click.
fn sized(model: &SequenceChartModel, atlas: &Atlas, sizes: &[(usize, f64)]) -> Sized {
    thread_local!(static KEPT: RefCell<Vec<(Asked, Sized)>> = const { RefCell::new(Vec::new()) });
    let asked: Asked = (model.map.place.clone(), model.map.has_circles(), sizes.iter().map(|(a, v)| (*a, v.to_bits())).collect());
    KEPT.with_borrow_mut(|kept| {
        let hit = kept.iter().position(|k| k.0 == asked).map(|i| kept.remove(i));
        let now = hit.unwrap_or_else(|| (asked, Rc::new(place::sized(atlas, sizes, model.map.has_circles()))));
        let out = now.1.clone();
        kept.push(now);
        if kept.len() > 8 {
            kept.remove(0);
        }
        out
    })
}

/// Every area that is drawn, and the frame they stand in.
fn marks(model: &SequenceChartModel, atlas: &'static Atlas, read: &Reading) -> (Vec<Mark>, RectPtBaseline) {
    let entry = |area: usize| read.found.iter().position(|e| e.area == area);
    let mark = |area: usize, form: Form| Mark { area, entry: entry(area), form };
    match read.view {
        MapView::Map => {
            let out: Vec<Mark> = atlas.order().into_iter().map(|a| mark(a, Form::Shape(1.0, (0.0, 0.0)))).collect();
            let corners = atlas.boxes.iter().map(|b| vec![(b[0], b[1]), (b[0] + b[2], b[1] + b[3])]);
            let land: Vec<Ring> = atlas.areas.iter().flat_map(|a| &a.rings).filter_map(|r| Some(cut(r, atlas.size)?.into_owned())).chain(corners).collect();
            let frame = frame_of(land.iter());
            (out, frame)
        }
        MapView::Tiles => {
            let entered: Vec<usize> = read.found.iter().map(|e| e.area).collect();
            let at = place::tiles(atlas, &entered);
            let ends = |i: usize| at.values().map(|p| f64::from(p[i])).fold((f64::MAX, f64::MIN), |m, v| (m.0.min(v), m.1.max(v)));
            let (x, y) = (ends(0), ends(1));
            let tiles = at.iter().map(|(a, p)| mark(*a, Form::Tile(0.475, (f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5)))).collect();
            (tiles, RectPtBaseline { left: x.0, top: y.0, width: x.1 - x.0 + 1.0, height: y.1 - y.0 + 1.0 })
        }
        MapView::Size => {
            let sizes = read.sizes();
            let is_round = model.map.has_circles();
            let out: Vec<Mark> = sizes.iter().zip(sized(model, atlas, &sizes).iter()).map(|((a, _), (k, p))| mark(*a, if is_round { Form::Circle(*k, *p) } else { Form::Shape(*k, *p) })).collect();
            let rings: Vec<Vec<Ring>> = out.iter().map(|m| m.form.rings(atlas, m.area, true)).collect();
            let frame = frame_of(rings.iter().flatten());
            (out, frame)
        }
    }
}

/// What the sizes mean: two or three round numbers as shapes that stand in each other.
struct SizeKey {
    head: String,
    /// The numbers and how wide their shapes are, the largest first.
    shapes: Vec<(f64, f64)>,
    is_round: bool,
}

impl SizeKey {
    /// `per` is how many square points one stands for.
    fn new(head: String, most: f64, per: f64, is_round: bool) -> Self {
        if !(per.is_finite() && per > 0.0 && most.is_finite() && most > 0.0) {
            return SizeKey { head, shapes: Vec::new(), is_round };
        }
        let side = |v: f64| if is_round { 2.0 * (v * per / PI).sqrt() } else { (v * per).sqrt() };
        let mut shapes: Vec<(f64, f64)> = Vec::new();
        let mut v = most;
        for _ in 0..64 {
            if shapes.len() >= 3 || !(v.is_finite() && v > 0.0) {
                break;
            }
            let e = 10f64.powi(v.log10().floor() as i32);
            v = [5.0, 2.0, 1.0].iter().map(|m| m * e).find(|r| *r <= v * 1.000_001).unwrap_or(e);
            if !(side(v) >= 14.0) || !(v.is_finite() && v > 0.0) {
                break;
            }
            // Each number has to stand over the shape inside of its own.
            if side(v) <= 74.0 && shapes.last().is_none_or(|l| l.1 - side(v) >= 12.0) {
                shapes.push((v, side(v)));
            }
            v *= 0.55;
        }
        SizeKey { head, shapes, is_round }
    }

    fn size(&self) -> (f64, f64) {
        let side = self.shapes.first().map_or(0.0, |s| s.1);
        if side == 0.0 { (0.0, 0.0) } else { (side.max(text_width(&self.head, FONT_PT) + 4.0), side + 23.0) }
    }

    fn draw(&self, model: &SequenceChartModel, (left, top): Point, keys: &mut Vec<CompiledShape>, names: &mut Vec<CompiledShape>) {
        let (cid, style) = (&model.chart_id, model.style());
        let Some((_, most)) = self.shapes.first() else { return };
        let word = |id: String, bounds: RectPtBaseline, text: String, rgb: u32, bold: bool, align: i32| make_text_shape(id, "chart_legend_head", bounds, text, rgb, FONT_PT, bold, align, None, None);
        names.push(word(format!("{cid}_legend_size"), RectPtBaseline { left, top: top + 6.0, width: self.size().0, height: 11.0 }, self.head.clone(), style.ink, true, 1));
        let foot = top + 21.0 + most;
        for (i, (v, side)) in self.shapes.iter().enumerate() {
            let x = if self.is_round { left + (most - side) / 2.0 } else { left };
            keys.push(CompiledShape {
                cc_shape_id: format!("{cid}_legend_size_{i}"),
                role: "chart_legend_size".into(),
                kind: if self.is_round { CompiledShapeKind::Oval } else { CompiledShapeKind::Rect },
                bounds_pt: RectPtBaseline { left: x, top: foot - side, width: *side, height: *side },
                line_rgb: Some(style.thin),
                line_weight_pt: 0.75,
                ..Default::default()
            });
            let (x, align) = if self.is_round { (x, 2) } else { (x + 3.0, 1) };
            names.push(word(format!("{cid}_legend_size_{i}_txt"), RectPtBaseline { left: x, top: foot - side + 1.5, width: *side, height: 10.0 }, limit_text(model, *v), style.soft, false, align));
        }
    }
}

/// Where a legend lies on nothing: far down, and close to the left edge of the map.
fn free_spot(raster: &Raster, frame: RectPtBaseline, map_left: f64, taken: &[Box4], (w, h): Point) -> Option<Point> {
    let f = box4(frame);
    let steps = |from: f64, to: f64| (0..=((to - from) / 4.0).max(0.0) as i32).map(move |i| from + f64::from(i) * 4.0);
    let mut spots: Vec<Point> = steps(4.0, f[3] - f[1] - h).flat_map(|up| steps(8.0, f[2] - f[0] - w).map(move |x| (f[0] + x, f[3] - h - up))).collect();
    let want = (map_left - BESIDE_MAP - w).max(f[0] + 8.0);
    let off = |p: &Point| (p.0 - want).abs() - 0.6 * p.1;
    spots.sort_by(|a, b| off(a).total_cmp(&off(b)));
    spots.into_iter().find(|p| {
        let b = [p.0, p.1, p.0 + w, p.1 + h];
        raster.is_free([b[0] - 6.0, b[1] - 6.0, b[2] + 6.0, b[3] + 6.0]) && !taken.iter().any(|t| overlap(*t, b, 6.0))
    })
}

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    drawn(model, data).0
}

/// How many areas have a number that stands nowhere on the map, because there is no room for it.
pub fn without_label(model: &SequenceChartModel, data: &SequenceData) -> usize {
    drawn(&model.laid_out(), data).1
}

fn drawn(model: &SequenceChartModel, data: &SequenceData) -> (CompiledSequenceChart, usize) {
    let (atlas, cid, bounds, style, ground) = (model.map.atlas(), &model.chart_id, model.bounds_pt, model.style(), model.ground());
    // A damaged deck can say any size, and the map is searched for room point by point.
    let frame = RectPtBaseline { width: bounds.width.min(MOST_PT), height: bounds.height.min(MOST_PT), ..bounds };
    let read = Reading::of(model, data);
    let (marks, whole) = marks(model, atlas, &read);
    let fill = |m: &Mark| m.entry.map_or(read.gray, |e| read.fill(model, e));
    let is_known = |m: &Mark| m.entry.is_some_and(|e| read.step_of(e).is_some());

    let title = title_shape(model);
    let title_w = if model.title.trim().is_empty() { 0.0 } else { labels::width(&model.title, title.font_size_pt) * 1.05 + 20.0 };
    let title_h = if title_w > 0.0 { TITLE_H } else { 0.0 };
    let title_box = [frame.left, frame.top, frame.left + title_w, frame.top + title_h];

    let column = |i: usize| data.categories.get(i).map_or("", |c| c.trim());
    let entries = read.legend(model, !marks.iter().all(is_known));
    let is_two = read.view == MapView::Size && read.has_sizes;
    let is_row = model.legend.is_some_and(|l| l.row);
    let head = match (column(0), is_two) {
        ("", _) => String::new(),
        (c, true) if is_row => format!("Color: {c}. Size: {}", column(1)),
        (c, true) => format!("Color: {c}"),
        (c, false) => c.to_string(),
    };
    let head = if is_row { head } else { two_lines(&head, 110.0, FONT_PT) };

    // The map stands beside its title where that makes it larger, else under it.
    let is_free = model.legend.is_some_and(|l| l.at.is_none() && l.place == Place::Inside);
    let names = || entries.iter().map(|e| e.name.as_str());
    let right = frame.left + frame.width - legend::room_with(model, &Around { head: &head, foot: (0.0, 0.0) }, names());
    let bottom = frame.top + frame.height - legend::below(model);
    let is_country = has_countries(&model.map.place);
    // The names of small regions stand around the country.
    let (pad_x, pad_y) = match read.view {
        MapView::Size => (8.0, 3.0),
        MapView::Map if !is_country => (36.0, 12.0),
        _ => (0.0, 0.0),
    };
    let is_top = model.legend.is_some_and(|l| l.at.is_none() && l.place == Place::Top);
    let rooms = [[frame.left + title_w, frame.top, right, bottom], [frame.left, frame.top + title_h + if is_top { legend::ROW_H + 6.0 } else { 0.0 }, right, bottom]];
    let scale_in = |r: &Box4| ((r[2] - r[0] - 2.0 * pad_x) / whole.width).min((r[3] - r[1] - 2.0 * pad_y) / whole.height);
    let room = if !is_top && scale_in(&rooms[0]) > scale_in(&rooms[1]) { rooms[0] } else { rooms[1] };
    let mut k = scale_in(&room).max(1e-3);

    let mut tries = 0;
    let (forms, outlines, raster, boxes, key, plot) = loop {
        let (w, h) = (whole.width * k, whole.height * k);
        let left = if is_free { room[2] - pad_x - w } else { (room[0] + room[2] - w) / 2.0 };
        let top = (room[1] + room[3] - h) / 2.0;
        let by = (left - whole.left * k, top - whole.top * k);
        let forms: Vec<Form> = marks.iter().map(|m| m.form.on(k, by)).collect();
        let outlines: Vec<Vec<Ring>> = marks.iter().zip(&forms).map(|(m, f)| f.rings(atlas, m.area, read.view == MapView::Size)).collect();
        let raster = Raster::new(frame, &outlines);
        let boxes: Vec<Box4> = atlas.boxes.iter().filter(|_| read.view == MapView::Map).map(|b| [b[0] * k + by.0, b[1] * k + by.1, (b[0] + b[2]) * k + by.0, (b[1] + b[3]) * k + by.1]).collect();
        let key = is_two.then(|| {
            let per = forms.iter().zip(&marks).find_map(|(f, m)| {
                let v = read.number(m.entry?)?;
                Some(match *f {
                    Form::Circle(r, _) => PI * r * r,
                    Form::Shape(s, _) => area_of(near(&atlas.areas[m.area])) * s * s,
                    Form::Tile(h, _) => 4.0 * h * h,
                } / v)
            });
            SizeKey::new(format!("Size: {}", column(1)), read.sizes().iter().map(|s| s.1).fold(0.0, f64::max), per.unwrap_or(1.0), model.map.has_circles())
        });
        let key = key.filter(|_| !is_row && model.legend.is_some());
        let around = Around { head: &head, foot: key.as_ref().map_or((0.0, 0.0), SizeKey::size) };
        let mut plot = RectPtBaseline { left, top: if is_top { room[1] } else { top.max(room[1] + 4.0) }, width: w, height: h };
        if is_free && !entries.is_empty() {
            let taken: Vec<Box4> = boxes.iter().copied().chain([title_box]).collect();
            let spot = free_spot(&raster, frame, left, &taken, legend::size_with(model, &around, &names().collect::<Vec<_>>(), is_row));
            tries += 1;
            if spot.is_none() && tries < 14 {
                k *= 0.95;
                continue;
            }
            let spot = spot.unwrap_or((frame.left + 8.0, frame.top + title_h));
            (plot.left, plot.top) = spot;
        }
        break (forms, outlines, raster, boxes, key, plot);
    };

    let mut overlay = vec![title];
    let mut drawn: Vec<CompiledShape> = boxes
        .iter()
        .enumerate()
        .map(|(i, b)| CompiledShape {
            cc_shape_id: format!("{cid}_fb_box{i}"),
            role: "chart_fb_box".into(),
            bounds_pt: RectPtBaseline { left: b[0], top: b[1], width: b[2] - b[0], height: b[3] - b[1] },
            line_rgb: Some(style.axis),
            line_weight_pt: 0.75,
            ..Default::default()
        })
        .collect();
    let around = Around { head: &head, foot: key.as_ref().map_or((0.0, 0.0), SizeKey::size) };
    let mut keys = Vec::new();
    let legend = legend::draw_with(model, &around, &entries, plot, false, &mut keys, &mut overlay);
    if let (Some(at), Some(key)) = (legend, &key) {
        key.draw(model, (at.left, at.top + at.height - key.size().1), &mut keys, &mut overlay);
    }

    // The edge of a box in which far islands stand is as much in the way as a word.
    let edges = |b: &Box4| [[b[0] - 1.0, b[1], b[0] + 1.0, b[3]], [b[2] - 1.0, b[1], b[2] + 1.0, b[3]], [b[0], b[1] - 1.0, b[2], b[1] + 1.0], [b[0], b[3] - 1.0, b[2], b[3] + 1.0]];
    let taken: Vec<Box4> = boxes.iter().flat_map(edges).chain([title_box]).chain(legend.map(box4)).collect();
    let missing = write_labels(model, data, atlas, &read, &marks, &forms, &outlines, &raster, &taken, &mut overlay);

    let has_border = |area: usize| read.view == MapView::Map && atlas.neighbors.iter().any(|n| n.0 == area || n.1 == area);
    for ((m, form), rings) in marks.iter().zip(&forms).zip(outlines) {
        if rings.is_empty() {
            continue;
        }
        // Every ring is a shape of its own on the slide. Nobody sees the smallest ones, but each area keeps one.
        let mut rings = rings;
        let largest = rings.iter().map(|r| turn(r).abs()).fold(0.0, f64::max);
        rings.retain(|r| {
            let b = frame_of([r].into_iter());
            turn(r).abs() == largest || b.width.max(b.height) >= 0.3
        });
        let has_border = has_border(m.area);
        let bounds_pt = match *form {
            Form::Circle(r, (x, y)) | Form::Tile(r, (x, y)) => RectPtBaseline { left: x - r, top: y - r, width: 2.0 * r, height: 2.0 * r },
            Form::Shape(..) => frame_of(rings.iter()),
        };
        drawn.push(CompiledShape {
            cc_shape_id: format!("{cid}_fb_a{}", atlas.areas[m.area].code),
            role: "chart_fb_area".into(),
            kind: form.kind(),
            bounds_pt,
            fill_rgb: Some(fill(m)),
            line_rgb: has_border.then_some(ground),
            line_weight_pt: if has_border { 0.6 } else { 0.0 },
            series_idx: m.entry.map(|e| read.found[e].series),
            rings: if form.kind() == CompiledShapeKind::Area { rings } else { Vec::new() },
            ..Default::default()
        });
    }
    drawn.extend(keys);
    let chart = CompiledSequenceChart { legend, legend_entries: if legend.is_some() { entries } else { Vec::new() }, ..free_chart(model, frame, overlay, drawn, Vec::new()) };
    (chart, missing)
}

/// The code as it is written on a map: everybody writes UK.
fn short(area: &Area) -> &str {
    if area.code == "GB" { "UK" } else { &area.code }
}

/// A long name on two lines, about equally long.
fn broken(name: &str) -> Option<[&str; 2]> {
    let at = name.match_indices([' ', '-']).map(|(i, m)| i + usize::from(m == "-"));
    let cut = at.filter(|i| *i > 0 && *i < name.len()).min_by_key(|i| (*i).max(name.len() - i))?;
    (name.chars().count() > 9).then(|| [name[..cut].trim_end(), name[cut..].trim_start()])
}

/// Writes the labels and returns how many numbers found no room.
#[allow(clippy::too_many_arguments)]
fn write_labels(
    model: &SequenceChartModel, data: &SequenceData, atlas: &Atlas, read: &Reading, marks: &[Mark], forms: &[Form], outlines: &[Vec<Ring>], raster: &Raster, taken: &[Box4],
    overlay: &mut Vec<CompiledShape>,
) -> usize {
    let mode = model.label_content;
    if mode == LabelContentMode::None {
        return 0;
    }
    let (style, frame, cid) = (model.style(), model.bounds_pt, &model.chart_id);
    let is_tiles = read.view == MapView::Tiles;
    let total: f64 = (0..read.found.len()).filter_map(|e| read.number(e)).sum();
    let numbers: Vec<f64> = (0..read.found.len()).filter_map(|e| read.number(e)).collect();
    let written = SequenceChartModel { decimals: decimals_for(model, &numbers), ..model.clone() };
    let number = |e: usize| -> Option<String> {
        let v = read.number(e)?;
        let share = || model.format_pct(if total.abs() > 0.0 { v / total * 100.0 } else { 0.0 });
        Some(match mode {
            LabelContentMode::Percent => share(),
            LabelContentMode::Both => format!("{} ({})", written.format_value(v), share()),
            LabelContentMode::SeriesName | LabelContentMode::None => String::new(),
            LabelContentMode::Value => written.format_value(v),
        })
    };
    let is_country = has_countries(&model.map.place);
    let has_names = mode == LabelContentMode::SeriesName || !KNOWN_BY_CODE.contains(&&*model.map.place);
    let has_codes = is_country || !has_names || model.map.place == "united_states";
    // A name as it was typed, unless that was a code.
    let name = |e: usize| {
        let (typed, area) = (data.series[read.found[e].series].name.trim(), &atlas.areas[read.found[e].area]);
        if typed.chars().count() <= 3 || plain(typed) == plain(&area.code) { area.names[0].clone() } else { typed.to_string() }
    };
    // Lines from a hundred countries are no map any more: with so many only the largest numbers may stand beside.
    let mut large: Vec<usize> = (0..read.found.len()).collect();
    large.sort_by(|a, b| read.number(*b).unwrap_or(f64::MIN).total_cmp(&read.number(*a).unwrap_or(f64::MIN)));
    let may_stand_beside = |e: usize| large.len() <= 60 || large[..24].contains(&e);

    // On tiles all labels have one size.
    let tile = forms.first().map_or(0.0, |f| if let Form::Tile(h, _) = f { 2.0 * h } else { 0.0 });
    let on_tile = |e: usize, size: f64| Some(Fit::new(size, &[short(&atlas.areas[read.found[e].area])], &number(e).or(read.word_of[e].map(|_| String::new()))?, false));
    let fits = |f: &Fit| f.w <= tile && f.h <= tile * 0.86;
    let tile_size = (11..=26).rev().map(|s| f64::from(s) / 2.0).find(|s| (0..read.found.len()).filter_map(|e| on_tile(e, *s)).all(|f| fits(&f))).unwrap_or(5.5);

    let mut missing = 0;
    let mut said: Vec<Option<usize>> = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    for (shape, (mark, form)) in marks.iter().zip(forms).enumerate() {
        let area = &atlas.areas[mark.area];
        if outlines[shape].is_empty() {
            missing += usize::from(mark.entry.is_some_and(|e| read.number(e).is_some()));
            continue;
        }
        let own = mark.entry.and_then(|e| Some((e, number(e).or(read.word_of[e].map(|_| String::new()))?)));
        let (mut inside, mut beside) = (Vec::new(), Vec::new());
        let mut round = None;
        match (own, *form) {
            (own, Form::Tile(half, at)) => {
                // Every tile says who it is, also one without a number.
                round = Some((at, half * 2.0));
                inside.extend(own.and_then(|(e, _)| on_tile(e, tile_size)).filter(fits));
                inside.push(Fit::new(tile_size, &[short(area)], "", false));
            }
            (None, _) => continue,
            (Some((e, number)), form) => {
                let name = name(e);
                if let Form::Circle(r, at) = form {
                    round = Some((at, r));
                }
                let sizes = [11.0, 10.0, 9.0, FONT_PT];
                let mut say = |lines: &[&str], also_in_one: bool| {
                    for size in sizes {
                        inside.push(Fit::new(size, lines, &number, false));
                        if also_in_one && size < 10.0 && !number.is_empty() {
                            inside.push(Fit::new(size, lines, &number, true));
                        }
                    }
                };
                if has_names {
                    say(&[&name], false);
                    if let Some(two) = broken(&name) {
                        say(&two, false);
                    }
                }
                if has_codes {
                    say(&[short(area)], true);
                }
                if may_stand_beside(e) {
                    let who = if has_names && !(is_country && has_codes && mode != LabelContentMode::SeriesName) { &*name } else { short(area) };
                    beside.push(Fit::new(FONT_PT, &[who], &number, true));
                }
            }
        }
        said.push(mark.entry);
        items.push(Item { shape, rings: &outlines[shape], inside, beside, round });
    }
    let bounds = box4(frame);
    // Far away only where nothing is nearer.
    let gray: Vec<bool> = marks.iter().map(|m| m.entry.is_none()).collect();
    let mut placed = labels::place(&items, raster, &gray, bounds, taken, 60.0);
    let count = |l: &[Option<labels::Label>]| l.iter().flatten().count();
    if count(&placed) < items.len() && large.len() <= 60 {
        let wider = labels::place(&items, raster, &gray, bounds, taken, 95.0);
        if count(&wider) > count(&placed) {
            placed = wider;
        }
    }
    let fill = |shape: usize| marks[shape].entry.map_or(read.gray, |e| read.fill(model, e));
    // Each view has its own names for its labels, so that one that was moved in one of them is not moved in the others.
    let of_view = match read.view {
        MapView::Map => 'a',
        MapView::Tiles => 't',
        MapView::Size => 'z',
    };
    let mut words = Vec::new();
    for ((item, label), entry) in items.iter().zip(placed).zip(said) {
        let has_number = entry.is_some_and(|e| read.number(e).is_some());
        let Some(l) = label else {
            missing += usize::from(has_number);
            continue;
        };
        missing += usize::from(is_tiles && has_number && !matches!(mode, LabelContentMode::SeriesName) && l.fit.lines.len() == 1);
        let id = format!("{cid}_lbl_{of_view}{}", atlas.areas[marks[item.shape].area].code);
        let (w, h) = (l.fit.w, l.fit.lines.len() as f64 * l.fit.size * 1.2);
        let rect = RectPtBaseline { left: l.at.0 - w / 2.0, top: l.at.1 - h / 2.0, width: w, height: h };
        let anchor = l.line.map_or(l.at, |line| line.0);
        let is_moved = model.manual_label_offsets.get(&id).copied().and_then(ManualLabelOffset::normalized).is_some();
        let mut lines = Vec::new();
        let rect = if is_moved {
            apply_manual_offset(model, &id, rect, anchor, true, None, &mut lines)
        } else {
            rect
        };
        let is_tiny = area_of(item.rings) < 14.0;
        if let Some((from, to)) = l.line.filter(|_| !is_moved) {
            // Next to a circle or a speck no line is needed.
            if (from.0 - to.0).hypot(from.1 - to.1) > 9.0 || !(is_tiny || item.round.is_some()) {
                lines.push(CompiledShape {
                    cc_shape_id: format!("{id}_ldr"),
                    role: "chart_leader_line".into(),
                    kind: CompiledShapeKind::LeaderLine,
                    bounds_pt: RectPtBaseline { left: from.0.min(to.0), top: from.1.min(to.1), width: (from.0 - to.0).abs(), height: (from.1 - to.1).abs() },
                    line_endpoints: Some((from.0, from.1, to.0, to.1)),
                    line_rgb: Some(style.thin),
                    line_weight_pt: 0.75,
                    ..Default::default()
                });
            }
        }
        if let Some(line) = lines.pop() {
            // The edge in the color of the slide keeps the line visible over any color.
            overlay.push(CompiledShape { cc_shape_id: format!("{id}_edge"), line_rgb: Some(model.ground()), line_weight_pt: 2.25, ..line.clone() });
            overlay.push(line);
            if l.line.is_some() && !is_tiny {
                overlay.push(CompiledShape {
                    cc_shape_id: format!("{id}_dot"),
                    role: "chart_leader_dot".into(),
                    kind: CompiledShapeKind::Oval,
                    bounds_pt: RectPtBaseline { left: anchor.0 - 1.1, top: anchor.1 - 1.1, width: 2.2, height: 2.2 },
                    fill_rgb: Some(text_on(fill(item.shape))),
                    ..Default::default()
                });
            }
        }
        let series = entry.map(|e| read.found[e].series);
        let middle = (rect.left + rect.width / 2.0, rect.top + rect.height / 2.0);
        // A label that was moved away stands on whatever is there.
        let rgb = match raster.at(middle) {
            Some(s) if marks[s].entry.is_none() => readable_on(if entry.is_some() { style.ink } else { style.soft }, fill(s)),
            Some(s) => text_on(fill(s)),
            None => series.and_then(|s| model.lit_text(s, None, false)).unwrap_or(style.ink),
        };
        let align = match l.line {
            Some((from, _)) if from.0 < rect.left => 1,
            Some((from, _)) if from.0 > rect.left + rect.width => 3,
            _ => 2,
        };
        let text = l.fit.lines.join("\r");
        let has_more = text.encode_utf16().count() > l.fit.strong;
        words.push(CompiledShape {
            quiet_from: has_more.then_some((l.fit.strong, rgb)),
            ..make_text_shape(id, "chart_seg_label", rect, text, rgb, l.fit.size, true, align, series, Some(anchor))
        });
    }
    overlay.extend(words);
    missing
}

/// The outlines of a map with example numbers for a small picture of `w` × `h`, each with its color: 0 has no number,
/// 1 is the palest step and 5 the strongest.
pub fn preview(place: &str, view: MapView, circles: bool, w: f64, h: f64) -> Vec<(Vec<Ring>, u8)> {
    let mut model = SequenceChartModel::new("p", SequenceChartKind::Map, RectPtBaseline { left: 0.0, top: 0.0, width: w, height: h });
    model.map = MapSettings { place: place.into(), view, circles: Some(circles), ..Default::default() };
    let atlas = model.map.atlas();
    let read = Reading::of(&model, &crate::sequence::extract_series_from_datasheet(&starter(place)));
    let (marks, whole) = marks(&model, atlas, &read);
    let k = (w / whole.width).min(h / whole.height);
    let full: Vec<(Vec<Ring>, u8)> = marks
        .iter()
        .map(|m| (m.form.on(k, (0.0, 0.0)).rings(atlas, m.area, read.view == MapView::Size), m.entry.and_then(|e| read.step_of(e)).map_or(0, |s| s as u8 + 1)))
        .collect();
    let small = |least: f64| -> Vec<(Vec<Ring>, u8)> {
        let rough = |rings: &[Ring]| rings.iter().filter(|r| area_of(std::slice::from_ref(r)) > least * least).map(|r| thinned(r.clone(), least)).filter(|r| r.len() > 2).collect::<Vec<_>>();
        full.iter().map(|(rings, step)| (rough(rings), *step)).filter(|p| !p.0.is_empty()).collect()
    };
    let mut least = 0.3;
    let mut out = small(least);
    while out.iter().flat_map(|p| &p.0).map(Vec::len).sum::<usize>() > 3000 {
        least *= 1.25;
        out = small(least);
    }
    // Without the specks in the sea the rest has more room.
    let f = frame_of(out.iter().flat_map(|p| &p.0));
    let k = (w / f.width).min(h / f.height);
    let by = ((w - f.width * k) / 2.0 - f.left * k, (h - f.height * k) / 2.0 - f.top * k);
    out.iter_mut().flat_map(|p| &mut p.0).flatten().for_each(|p| *p = (p.0 * k + by.0, p.1 * k + by.1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::Highlight;
    use crate::palette::contrast_ratio;
    use crate::sequence::{extract_series_from_datasheet, SequenceSeriesData};
    use crate::style::Look;

    fn chart(place: &str, rows: &[(&str, f64)]) -> (SequenceChartModel, SequenceData) {
        let frame = RectPtBaseline { left: 36.0, top: 96.0, width: 888.0, height: 400.0 };
        let mut model = SequenceChartModel::new("m", SequenceChartKind::Map, frame);
        model.map.place = place.into();
        let series = rows.iter().map(|(name, v)| SequenceSeriesData { name: name.to_string(), values: vec![*v] }).collect();
        (model, SequenceData { categories: vec!["Sales".into()], series, ..Default::default() })
    }

    #[test]
    fn rows_find_their_areas_and_the_rest_is_asked_about_until_it_is_left_out() {
        let (mut model, data) = chart("europe", &[("Germany", 5.0), ("Switzerlnd", 3.0), ("Nordics", 9.0), ("DE", 7.0)]);
        let found = entries(&model, &data);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].series, found[0].value), (3, Some(7.0)), "the last row of a country counts");
        let asked = |m: &SequenceChartModel| unknown(m, &data).into_iter().map(|u| (u.row, u.typed, u.meant)).collect::<Vec<_>>();
        assert_eq!(asked(&model), [(2, "Switzerlnd".into(), Some("Switzerland".into())), (3, "Nordics".into(), None)]);
        model.map.left_out.insert(plain("NORDICS"));
        assert_eq!(asked(&model).len(), 1);
    }

    const KINDS: [(MapView, bool); 4] = [(MapView::Map, false), (MapView::Tiles, false), (MapView::Size, false), (MapView::Size, true)];

    /// A new map with its example numbers, laid out without the zoom, so that points can be measured.
    fn started(place: &str, (view, circles): (MapView, bool), size: (f64, f64)) -> (SequenceChartModel, SequenceData) {
        let mut model = SequenceChartModel::new("m", SequenceChartKind::Map, RectPtBaseline { left: 36.0, top: 96.0, width: size.0, height: size.1 });
        model.start_in(Look::HOUSE);
        model.label_pt = None;
        model.map = MapSettings { place: place.into(), view, circles: Some(circles), ..Default::default() };
        (model, extract_series_from_datasheet(&starter(place)))
    }

    fn areas(c: &CompiledSequenceChart) -> Vec<&CompiledShape> {
        c.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_area").collect()
    }

    fn middle(s: &CompiledShape) -> Point {
        (s.bounds_pt.left + s.bounds_pt.width / 2.0, s.bounds_pt.top + s.bounds_pt.height / 2.0)
    }

    /// How deep a point lies inside of the outlines.
    fn depth(p: Point, rings: &[Ring]) -> f64 {
        let sides = || rings.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
        let is_in = sides().filter(|(a, b)| (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0).count() % 2 == 1;
        let far = |(a, b): (&Point, &Point)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
        };
        if is_in { sides().map(far).fold(f64::MAX, f64::min) } else { 0.0 }
    }

    #[test]
    fn areas_are_as_large_as_their_numbers_and_keep_apart_and_on_their_side() {
        for (place, circles) in PLACES.iter().flat_map(|p| [(p.0, false), (p.0, true)]) {
            let (model, data) = started(place, (MapView::Size, circles), (888.0, 400.0));
            let c = compile(&model, &data);
            let (drawn, atlas) = (areas(&c), model.map.atlas());
            assert_eq!(drawn.len(), data.series.len(), "{place}");
            let outline = |s: &CompiledShape| if circles { Form::Circle(s.bounds_pt.width / 2.0, middle(s)).rings(atlas, 0, true) } else { s.rings.clone() };
            let outlines: Vec<Vec<Ring>> = drawn.iter().map(|s| outline(s)).collect();
            let value = |s: &CompiledShape| data.series[s.series_idx.unwrap()].values[0];
            let per: Vec<f64> = drawn.iter().zip(&outlines).map(|(s, o)| area_of(o) / value(s)).collect();
            let usual = per.iter().sum::<f64>() / per.len() as f64;
            for ((s, per), own) in drawn.iter().zip(&per).zip(&outlines) {
                assert!((per / usual - 1.0).abs() < 0.015, "{place} {}: {per} of {usual}", s.cc_shape_id);
                for (other, rings) in drawn.iter().zip(&outlines).filter(|(o, _)| o.cc_shape_id != s.cc_shape_id && overlap(box4(o.bounds_pt), box4(s.bounds_pt), 0.0)) {
                    let deep = own.iter().flatten().map(|p| depth(*p, rings)).fold(0.0, f64::max);
                    assert!(deep <= 0.3, "{place} {} lies {deep} in {}", s.cc_shape_id, other.cc_shape_id);
                }
            }
            let at = |a: usize| drawn.iter().find(|s| s.cc_shape_id == format!("m_fb_a{}", atlas.areas[a].code)).map(|s| middle(s));
            let real = |a: usize| place::centroid(near(&atlas.areas[a]));
            let pairs: Vec<bool> = atlas.neighbors.iter().filter_map(|(a, b)| {
                let (p, q, m, n) = (at(*a)?, at(*b)?, real(*a), real(*b));
                Some((q.0 - p.0) * (n.0 - m.0) + (q.1 - p.1) * (n.1 - m.1) > 0.0)
            }).collect();
            let right = pairs.iter().filter(|p| **p).count();
            assert!(right * 20 >= pairs.len() * 19, "{place} {circles}: {right} of {} neighbors on their side", pairs.len());
        }
    }

    #[test]
    fn labels_keep_out_of_each_others_way_and_of_the_legend() {
        for ((place, ..), kind, size) in PLACES.iter().flat_map(|p| KINDS.iter().flat_map(move |k| [(888.0, 400.0), (432.0, 360.0), (710.0, 320.0), (346.0, 288.0)].map(|s| (*p, *k, s)))) {
            let (model, data) = started(place, kind, size);
            let c = compile(&model, &data);
            let which = format!("{place} {kind:?} {size:?}");
            let labels: Vec<&CompiledShape> = c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label").collect();
            let lines: Vec<(String, (Point, Point))> = c.overlay_shapes.iter().filter(|s| s.role == "chart_leader_line" && s.cc_shape_id.ends_with("_ldr")).map(|s| (s, s.line_endpoints.unwrap())).map(|(s, l)| (s.cc_shape_id.replace("_ldr", ""), ((l.0, l.1), (l.2, l.3)))).collect();
            let missing = without_label(&model, &data);
            // Small tiles only say who they are, and half a slide is small for 51 states.
            assert!(missing * 3 <= data.series.len() || kind.0 == MapView::Tiles && missing == data.series.len(), "{which}: {missing} without a label");
            // The words alone: a text box is higher than its letters.
            let words = |s: &CompiledShape| {
                let ([l, t, r, b], e) = (box4(s.bounds_pt), s.font_size_pt * 0.2);
                [l + 1.0, t + e, r - 1.0, b - e]
            };
            let legend = box4(c.legend.expect("a map starts with a legend"));
            for (i, s) in labels.iter().enumerate() {
                let b = words(s);
                assert!(b[0] >= 35.9 && b[1] >= 95.9 && b[2] <= 36.1 + size.0 && b[3] <= 96.1 + size.1, "{which}: {} leaves the frame", s.cc_shape_id);
                assert!(!overlap(b, legend, 0.0), "{which}: {} on the legend", s.cc_shape_id);
                if let Some(o) = labels[..i].iter().find(|o| overlap(b, words(o), 0.0)) {
                    panic!("{which}: {} {b:?} on {} {:?}", s.cc_shape_id, o.cc_shape_id, words(o));
                }
                assert!(lines.iter().filter(|l| l.0 != s.cc_shape_id).all(|l| !labels::runs_through(l.1, labels::grown(b, 2.0))), "{which}: a line runs through {}", s.cc_shape_id);
            }
            for (i, (one, a)) in lines.iter().enumerate() {
                for (other, b) in &lines[..i] {
                    assert!(labels::between(*a, *b) >= 2.9 && (a.1 .0 - b.1 .0).hypot(a.1 .1 - b.1 .1) >= 9.9, "{which}: the lines of {one} and {other} cross or end together");
                }
            }
            // One without a line stands inside of its area, or right beside one that is tiny or round.
            if kind.0 == MapView::Map {
                let raster = Raster::new(model.bounds_pt, &areas(&c).iter().map(|s| s.rings.clone()).collect::<Vec<_>>());
                for s in labels.iter().filter(|s| !c.overlay_shapes.iter().any(|l| l.cc_shape_id == format!("{}_ldr", s.cc_shape_id))) {
                    let [l, t, r, b] = words(s);
                    let own = areas(&c).iter().position(|a| a.series_idx == s.series_idx);
                    let spots = (0..100).map(|i| (l + (r - l) * f64::from(i % 10) / 9.0, t + (b - t) * f64::from(i / 10) / 9.0)).filter(|p| raster.at(*p) == own).count();
                    assert!(spots >= 93 || raster.is_free([l, t, r, b]), "{which}: {} hangs over a border", s.cc_shape_id);
                }
            }
        }
    }

    #[test]
    fn enlarged_islands_do_not_look_like_a_part_of_somebody_else() {
        let (model, data) = started("spain", (MapView::Size, false), (888.0, 360.0));
        let c = compile(&model, &data);
        let drawn = areas(&c);
        let canary = drawn.iter().find(|s| s.cc_shape_id == "m_fb_aCN").unwrap();
        for other in drawn.iter().filter(|s| s.cc_shape_id != canary.cc_shape_id) {
            let far = canary.rings.iter().flatten().flat_map(|p| other.rings.iter().flatten().map(move |q| (p.0 - q.0).hypot(p.1 - q.1))).fold(f64::MAX, f64::min);
            assert!(far > 18.0, "an island stands {far} beside {}", other.cc_shape_id);
        }
    }

    #[test]
    fn a_line_runs_over_somebody_else_only_when_nothing_else_is_free() {
        for (kind, size) in [(KINDS[0], (888.0, 360.0)), (KINDS[3], (888.0, 360.0)), (KINDS[3], (888.0, 400.0))] {
            let (model, data) = started("spain", kind, size);
            let c = compile(&model, &data);
            let drawn = areas(&c);
            let outline = |s: &CompiledShape| if kind.1 { Form::Circle(s.bounds_pt.width / 2.0, middle(s)).rings(model.map.atlas(), 0, true) } else { s.rings.clone() };
            for l in c.overlay_shapes.iter().filter(|s| s.role == "chart_leader_line" && s.cc_shape_id.ends_with("_ldr")) {
                let (own, (x1, y1, x2, y2)) = (format!("m_fb_a{}", l.cc_shape_id["m_lbl_a".len()..].trim_end_matches("_ldr")), l.line_endpoints.unwrap());
                let over = |s: &&&CompiledShape| s.cc_shape_id != own && (0..=40).map(|i| f64::from(i) / 40.0).any(|t| depth((x1 + (x2 - x1) * t, y1 + (y2 - y1) * t), &outline(s)) > 1.0);
                let crossed = drawn.iter().filter(over).count();
                // Madrid and La Rioja have others on every side.
                assert!(crossed == 0 || !kind.1 && ["MD", "RI"].iter().any(|c| own.ends_with(c)), "{kind:?} {size:?}: the line of {own} runs over {crossed} others");
            }
        }
    }

    #[test]
    fn words_on_a_tile_keep_off_its_edge() {
        for (place, size) in PLACES.iter().flat_map(|p| [(p.0, (888.0, 400.0)), (p.0, (888.0, 360.0)), (p.0, (432.0, 360.0))]) {
            let (model, data) = started(place, KINDS[1], size);
            let c = compile(&model, &data);
            let tile = areas(&c)[0].bounds_pt.height;
            for s in c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label") {
                let words = s.font_size_pt * (1.2 * s.text.as_ref().unwrap().split('\r').count() as f64 - 0.5);
                assert!(words <= tile * 0.84, "{place} {size:?}: {:?} is {words} high on a tile of {tile}", s.text);
            }
        }
    }

    #[test]
    fn words_can_be_read_in_every_look_and_the_same_map_comes_out_every_time() {
        for (look, kind) in Look::ALL.into_iter().flat_map(|l| KINDS.map(|k| (l, k))) {
            let (mut model, data) = started("europe", kind, (888.0, 400.0));
            model.change_look(look);
            for lit in [None, Some(Highlight::Series(3))] {
                model.highlight = lit;
                let c = compile(&model, &data);
                assert_eq!(c, compile(&model, &data));
                let drawn = areas(&c);
                for s in c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label") {
                    let has_line = c.overlay_shapes.iter().any(|l| l.cc_shape_id == format!("{}_dot", s.cc_shape_id));
                    let own = drawn.iter().find(|a| a.series_idx == s.series_idx && !has_line).and_then(|a| a.fill_rgb);
                    let under = own.filter(|_| s.anchor_pt.is_some_and(|p| (p.0 - middle(s).0).abs() < 0.1)).unwrap_or(model.ground());
                    assert!(contrast_ratio(s.text_rgb.unwrap(), under) >= 4.5, "{look:?} {kind:?} {}", s.cc_shape_id);
                }
            }
        }
    }

    #[test]
    fn the_legend_says_what_the_colors_mean() {
        let names = |model: &SequenceChartModel, data: &SequenceData| compile(model, data).legend_entries.into_iter().map(|e| e.name).collect::<Vec<_>>();
        let (mut model, mut data) = chart("spain", &[("Madrid", 29.6), ("Galicia", 12.0), ("Aragon", 5.0), ("Murcia", 41.0)]);
        model.legend = Some(legend::start(SequenceChartKind::Map));
        model.map.limits = vec![30.0, 10.0];
        assert_eq!(names(&model, &data), ["30 and more", "10–30", "under 10", "no number"]);
        let fill = |c: &CompiledSequenceChart, code: &str| areas(c).iter().find(|s| s.cc_shape_id == format!("m_fb_a{code}")).unwrap().fill_rgb;
        let c = compile(&model, &data);
        assert_eq!(fill(&c, "MD"), fill(&c, "MC"), "29.6 is written as 30, so it is 30");
        model.part_colors.insert(0, 0x00AA_5500);
        assert_eq!(fill(&compile(&model, &data), "MD"), Some(0x00AA_5500));
        model.map.limits = vec![-5.0, 5.0];
        assert_eq!(names(&model, &data)[1], "-5 to 5");
        // Words in place of numbers: one color for each.
        data.rows = ["Open", "Closed", "open", "Planned"].map(|w| vec![EvalValue::Empty, EvalValue::Text(w.into())]).into();
        data.series_rows = vec![0, 1, 2, 3];
        data.series.iter_mut().for_each(|s| s.values = vec![0.0]);
        assert_eq!(names(&model, &data), ["Open", "Closed", "Planned", "none"]);
        // Nothing to size by: the map, not an empty slide.
        model.map.view = MapView::Size;
        assert_eq!(areas(&compile(&model, &data)).len(), 17);
    }

    #[test]
    fn labels_say_what_was_asked_for_and_stay_where_they_were_put() {
        let (mut model, data) = started("europe", KINDS[0], (888.0, 400.0));
        let find = |c: &CompiledSequenceChart, id: &str| c.overlay_shapes.iter().find(|s| s.cc_shape_id == id).cloned();
        let text = |m: &SequenceChartModel| find(&compile(m, &data), "m_lbl_aFR").and_then(|s| s.text);
        assert_eq!(text(&model).as_deref(), Some("FR\r70"));
        let before = find(&compile(&model, &data), "m_lbl_aFR").unwrap();
        assert_eq!((before.series_idx, before.quiet_from.map(|q| q.0)), (Some(1), Some(2)));
        model.manual_label_offsets.insert("m_lbl_aFR".into(), ManualLabelOffset { dx_pt: -100.0, dy_pt: -10.0 });
        let c = compile(&model, &data);
        let after = find(&c, "m_lbl_aFR").unwrap();
        assert!((middle(&after).0 - middle(&before).0 + 100.0).abs() < 0.01 && (middle(&after).1 - middle(&before).1 + 10.0).abs() < 0.01);
        assert!(find(&c, "m_lbl_aFR_ldr").is_some() && after.text_rgb == Some(model.style().ink));
        model.label_content = LabelContentMode::Percent;
        assert!(text(&model).unwrap().ends_with('%'));
        model.label_content = LabelContentMode::SeriesName;
        assert_eq!(text(&model).as_deref(), Some("France"));
        model.label_content = LabelContentMode::None;
        assert_eq!((text(&model), without_label(&model, &data)), (None, 0));
    }

    #[test]
    fn a_moved_label_is_moved_only_in_the_view_it_was_moved_in() {
        let (mut model, data) = started("europe", KINDS[0], (888.0, 400.0));
        let at = |m: &SequenceChartModel| compile(m, &data).overlay_shapes.iter().find(|s| s.role == "chart_seg_label" && s.series_idx == Some(1)).map(|s| (s.cc_shape_id.clone(), s.bounds_pt)).unwrap();
        for (view, circles) in KINDS {
            (model.map.view, model.map.circles) = (view, Some(circles));
            let (id, before) = at(&model);
            model.manual_label_offsets = [(id, ManualLabelOffset { dx_pt: 40.0, dy_pt: 0.0 })].into();
            assert_eq!(at(&model).1.left, before.left + 40.0, "{view:?}");
            for (other, circles) in KINDS.into_iter().filter(|k| k.0 != view) {
                (model.map.view, model.map.circles) = (other, Some(circles));
                let there = at(&model);
                assert_eq!(there, at(&SequenceChartModel { manual_label_offsets: Default::default(), ..model.clone() }), "{view:?} to {other:?}");
            }
            model.manual_label_offsets.clear();
        }
    }

    #[test]
    fn a_color_picked_in_the_legend_is_taken_and_stands_back_behind_a_highlight() {
        let (mut model, data) = started("europe", KINDS[0], (888.0, 400.0));
        let fill = |m: &SequenceChartModel, code: &str| areas(&compile(m, &data)).iter().find(|s| s.cc_shape_id == format!("m_fb_a{code}")).unwrap().fill_rgb;
        let (red, blue) = (0xC0_1010, 0xCC_DDFF);
        model.set_part_color(NO_NUMBER, blue);
        assert_eq!((fill(&model, "IS"), compile(&model, &data).legend_entries.last().map(|e| e.rgb)), (Some(blue), Some(blue)));
        let calm = |m: &SequenceChartModel| fill(&SequenceChartModel { highlight: Some(Highlight::Series(4)), ..m.clone() }, "DE");
        let before = calm(&model);
        let step = compile(&model, &data).legend_entries.iter().find(|e| Some(e.rgb) == fill(&model, "DE")).unwrap().part;
        model.set_part_color(step, red);
        assert_eq!((fill(&model, "DE"), calm(&model)), (Some(red), before));
    }

    #[test]
    fn numbers_that_would_all_be_written_alike_still_get_their_own_colors() {
        let colors = |rows: &[(&str, f64)]| {
            let (model, data) = chart("europe", rows);
            areas(&compile(&model, &data)).iter().filter(|s| s.series_idx.is_some()).map(|s| s.fill_rgb).collect::<BTreeSet<_>>().len()
        };
        assert_eq!(colors(&[("Germany", 0.12), ("France", 0.31), ("Spain", 0.48)]), 3);
        assert_eq!(colors(&[("Germany", 0.0012), ("France", 0.0048)]), 2);
        assert_eq!(colors(&[("Germany", 0.2), ("France", 0.2)]), 1);
        assert_eq!(colors(&[("Germany", 29.6), ("France", 30.0), ("Spain", 12.0)]), 2, "written alike");
    }

    #[test]
    fn numbers_below_one_are_written_so_that_none_looks_like_a_zero() {
        let (mut model, data) = chart("europe", &[("Germany", 0.9), ("France", 0.8), ("Spain", 0.62), ("Italy", 0.44), ("Poland", 0.25), ("Sweden", 0.1), ("Norway", 0.04)]);
        model.legend = Some(legend::start(SequenceChartKind::Map));
        for view in [MapView::Map, MapView::Tiles, MapView::Size] {
            model.map.view = view;
            let c = compile(&model, &data);
            let labels: Vec<&str> = c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label").filter_map(|s| s.text.as_deref()).collect();
            for text in ["0.90", "0.44", "0.04"] {
                assert!(labels.iter().any(|label| label.contains(text)), "{view:?}: {text} in {labels:?}");
            }
            let names: Vec<&str> = c.legend_entries.iter().map(|e| e.name.as_str()).filter(|name| *name != "no number").collect();
            assert!(names.len() > 2 && names.iter().all(|name| name.contains("0.") && !name.contains("0.000")), "{view:?}: {names:?}");
        }
        assert_eq!([&[0.4][..], &[0.2, 0.2], &[45.0, 0.44], &[0.9, 0.000_004], &[0.0, 0.0], &[]].map(|values| decimals_for(&model, values)), [1, 1, 0, 3, 0, 0]);
    }

    #[test]
    fn it_is_said_what_the_map_does_not_show() {
        let said = |view: MapView, rows: &[(&str, f64)]| {
            let (mut model, data) = chart("europe", rows);
            model.map.view = view;
            note(&model, &data)
        };
        assert_eq!(said(MapView::Map, &[("Germany", 5.0), ("Italy", -12.0)]), None);
        assert_eq!(said(MapView::Map, &[("UK", 40.0), ("Italy", 5.0), ("United Kingdom", 12.0)]).as_deref(), Some("United Kingdom has more than one row. The last one counts."));
        assert_eq!(said(MapView::Map, &[("UK", 40.0), ("DE", 5.0), ("DE", 1.0), ("GB", 12.0), ("UK", 1.0)]).as_deref(), Some("2 names have more than one row. The last ones count."));
        assert_eq!(said(MapView::Size, &[("Germany", 5.0), ("Italy", -12.0)]).as_deref(), Some("Italy has no size above zero, so it is not drawn."));
        assert_eq!(said(MapView::Size, &[("Germany", 5.0), ("Italy", -12.0), ("Spain", 0.0)]).as_deref(), Some("2 names have no size above zero, so they are not drawn."));
        assert_eq!(said(MapView::Size, &[("Germany", -5.0), ("Italy", -12.0)]), None, "then the map is shown instead");
        let (model, mut data) = chart("europe", &[("Italy", 5.0)]);
        data.rows = vec![vec![EvalValue::Text("Germany".into()), EvalValue::Number(62.0)], vec![EvalValue::Text("Italy".into()), EvalValue::Number(5.0)]];
        data.series_rows = vec![1];
        assert_eq!(note(&model, &data).as_deref(), Some("Germany stands in the first row, which is for the headings."));
    }

    #[test]
    fn a_frame_without_measure_is_drawn_like_a_large_one() {
        for size in [(1e300, 400.0), (888.0, 1e300)] {
            let (model, data) = started("spain", KINDS[0], size);
            let c = compile(&model, &data);
            assert_eq!(areas(&c).len(), 17, "{size:?}");
            assert!(areas(&c).iter().all(|s| s.bounds_pt.left + s.bounds_pt.width < 36.0 + MOST_PT), "{size:?}");
        }
    }

    #[test]
    fn small_pictures_are_small_and_maps_are_quick() {
        for (place, kind) in PLACES.iter().flat_map(|p| KINDS.map(|k| (p.0, k))) {
            let points = preview(place, kind.0, kind.1, 220.0, 140.0);
            assert!(points.len() > 14 && points.iter().flat_map(|p| &p.0).map(Vec::len).sum::<usize>() <= 3000, "{place} {kind:?}");
            assert!(points.iter().any(|p| p.1 > 1), "{place} {kind:?}");
            let b = frame_of(points.iter().flat_map(|p| &p.0));
            let is_filled = b.width > 219.0 || b.height > 139.0;
            assert!(is_filled && b.left > -0.1 && b.top > -0.1 && b.left + b.width < 220.1 && b.top + b.height < 140.1, "{place} {kind:?}: {b:?}");
            let (model, data) = started(place, kind, (888.0, 400.0));
            let time = std::time::Instant::now();
            compile(&model, &data);
            // Ten times what it takes, for a busy Mac.
            assert!(time.elapsed().as_millis() < 2500, "{place} {kind:?}: {:?}", time.elapsed());
        }
    }

    #[test]
    fn size_key_handles_infinite_or_tiny_positive_values_without_hanging() {
        assert!(SizeKey::new("Size".into(), 1e-308, f64::INFINITY, true).shapes.is_empty());
        assert!(SizeKey::new("Size".into(), 1e-308, 1.0, false).shapes.is_empty());
        let (mut model, data) = chart("europe", &[("Germany", 1e-308), ("France", 2e-308)]);
        model.map.view = MapView::Size;
        let compiled = compile(&model, &data);
        assert!(!compiled.fallback_geometry_shapes.is_empty() || !compiled.overlay_shapes.is_empty());
    }

    #[test]
    fn huge_map_canvas_caps_raster_cell_size_and_compiles_quickly() {
        let big = RectPtBaseline { left: 0.0, top: 0.0, width: MOST_PT, height: MOST_PT };
        assert!(Raster::new(big, &[]).cell_size() >= 2.5);
        let normal = RectPtBaseline { left: 0.0, top: 0.0, width: 960.0, height: 540.0 };
        assert_eq!(Raster::new(normal, &[]).cell_size(), 0.5);
        let (model, data) = started("europe", KINDS[0], (MOST_PT, MOST_PT));
        let start = std::time::Instant::now();
        let compiled = compile(&model, &data);
        assert!(!compiled.fallback_geometry_shapes.is_empty());
        assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
    }
}
