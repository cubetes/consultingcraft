//! Arrows, lines, brackets and axis breaks that sit on a chart and follow its data.

use crate::geometry::{BreakSpan, Geometry};
use crate::pull::HeldAxis;
use crate::style::Style;
use crate::sequence::{text_rect, CompiledShape, CompiledShapeKind, LabelContentMode, NumberFormatKind, SequenceChartKind, SequenceChartModel, SequenceData, SeriesPlotType, PART_UP};
use cc_core::decimals::{swap_dot_comma, switch_numbers, DecimalMode};
use cc_core::math::{compute_cagr, compute_pct_delta, format_metric, FormatMetricOptions};
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

pub(crate) const DASH: i32 = 4; // msoLineDash
const BUBBLE_H: f64 = 15.0;
/// Room for one growth arrow or category bracket past the high end of the values: height over columns, width beside bars.
const HIGH_LANE: (f64, f64) = (22.0, 64.0);
/// Room for one difference arrow past the last category: width beside columns, height under bars.
const DIFFERENCE_LANE: (f64, f64) = (56.0, 22.0);
const SERIES_BRACKET_LANE: (f64, f64) = (78.0, 24.0);
/// How far a wavy and a slanted edge of a break leave its straight line.
const WAVE: f64 = 1.6;
const SLANT: f64 = 3.0;
/// The handles of an axis break sit this far outside its edges, to be apart from each other.
const BREAK_HANDLE_GAP: f64 = 5.0;

/// Everything [`add`] understands.
pub const KINDS: [&str; 7] = ["cagr", "difference", "series_difference", "value_line", "bracket", "series_bracket", "axis_break"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffUnit {
    Abs,
    Pct,
    Pp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakStyle {
    Straight,
    Wavy,
    Diagonal,
}

/// `from` and `to` are category positions, except in a series bracket, where they are series.
/// `series: None` means the column totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecorationKind {
    Cagr { from: usize, to: usize, series: Option<usize> },
    Difference { from: usize, to: usize, series: Option<usize>, unit: DiffUnit, curved: bool },
    ValueLine { value: f64, label: String },
    /// An empty text shows the automatic one, here and in a series bracket.
    Bracket { from: usize, to: usize, text: String },
    SeriesBracket { from: usize, to: usize, text: String },
    AxisBreak { lo: f64, hi: f64, keep: f64, style: BreakStyle },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decoration {
    pub id: u32,
    #[serde(flatten)]
    pub kind: DecorationKind,
}

/// One bar or point as drawn: its place along the categories and its values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub series: usize,
    pub start: f64,
    pub end: f64,
    /// Value-axis values where the part begins and ends.
    pub base: f64,
    pub tip: f64,
    pub value: f64,
    pub shown: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub start: f64,
    pub end: f64,
    pub tip: f64,
    pub value: f64,
    pub shown: f64,
    pub parts: Vec<Part>,
}

/// The drawn chart, as far as decorations and dragging need to know it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotMap {
    pub geo: Geometry,
    pub columns: Vec<Column>,
    /// The value axis runs in percent, so differences are percentage points.
    pub percent: bool,
    /// What the scale was made for. `None` where it cannot be held.
    pub held: Option<HeldAxis>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecorationHandle {
    pub deco_id: u32,
    pub handle: String,
    pub bounds_pt: RectPtBaseline,
    pub dot_x_pt: f64,
    pub dot_y_pt: f64,
}

/// `cc_chart_1_deco_3_txt` belongs to decoration 3.
pub fn decoration_of_shape(shape_id: &str) -> Option<u32> {
    shape_id.rsplit_once("_deco_")?.1.split('_').next()?.parse().ok()
}

pub fn text_shape_id(chart_id: &str, id: u32) -> String {
    format!("{chart_id}_deco_{id}_txt")
}

/// Extra room `(past the high end of the values, past the last category)`.
pub fn margins(model: &SequenceChartModel) -> (f64, f64) {
    let is_h = model.kind.is_horizontal();
    let (mut high, mut along) = lane_starts(model);
    let none = (high, along);
    for d in &model.decorations {
        let (h, a) = lane_size(&d.kind, is_h);
        high += h;
        along += a;
    }
    (if high > none.0 { high } else { 0.0 }, if along > none.1 { along } else { 0.0 })
}

/// Lanes begin past the totals that stick out of the plot, and past the axis numbers under bars.
fn lane_starts(model: &SequenceChartModel) -> (f64, f64) {
    let (high, along) = match model.kind {
        k if k.is_horizontal() => (50.0, 20.0),
        SequenceChartKind::Mekko => (32.0, 4.0),
        k if k.is_mekko() || k.is_100_pct() => (20.0, 4.0),
        _ => (8.0, 4.0),
    };
    // Past the numbers of an axis that stands on the far side.
    (high, along + crate::axes::far_labels_w(model))
}

fn lane_size(kind: &DecorationKind, is_h: bool) -> (f64, f64) {
    let pick = |(columns, bars): (f64, f64)| if is_h { bars } else { columns };
    match kind {
        DecorationKind::Cagr { .. } | DecorationKind::Bracket { .. } => (pick(HIGH_LANE), 0.0),
        DecorationKind::Difference { curved: false, .. } => (0.0, pick(DIFFERENCE_LANE)),
        DecorationKind::SeriesBracket { .. } => (0.0, pick(SERIES_BRACKET_LANE)),
        _ => (0.0, 0.0),
    }
}

/// The year a plain year label stands for: `2024`, `FY24`, `FY26E`, `'25`. Quarters and names give `None`.
pub(crate) fn year_of(name: &str) -> Option<i32> {
    let name = name.trim().to_ascii_uppercase();
    let (rest, marked) = ["FY", "CY", "'"]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .map_or((name.as_str(), false), |r| (r.trim_start(), true));
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, tail) = rest.split_at(digits);
    if tail.len() > 2 || !tail.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    match (digits, marked) {
        (4, _) => number.parse().ok().filter(|y| (1900..2200).contains(y)),
        (2, true) => number.parse::<i32>().ok().map(|y| 2000 + y),
        _ => None,
    }
}

/// Years between two categories. Without year labels every column counts as one period.
fn periods(from: &str, to: &str, columns: usize) -> f64 {
    match (year_of(from), year_of(to)) {
        (Some(a), Some(b)) if b > a => (b - a) as f64,
        _ => columns as f64,
    }
}

fn signed(v: f64, suffix: &str, decimals: i32, decimal_comma: bool) -> String {
    let opts = FormatMetricOptions { prefix: None, suffix: Some(suffix.into()), decimals: Some(decimals), show_sign: Some(true), decimal_comma };
    format_metric(Some(v), &opts)
}

pub fn cagr_text(start: f64, end: f64, periods: f64, decimal_comma: bool) -> String {
    match compute_cagr(start, end, periods) {
        Some(rate) => format!("CAGR {}", signed(rate * 100.0, "%", 1, decimal_comma)),
        None => "CAGR n/a".into(),
    }
}

/// The same in the words of a slide, and without a digit nobody needs.
pub fn growth_text(start: f64, end: f64, periods: f64, are_years: bool, decimal_comma: bool) -> String {
    let Some(pct) = compute_cagr(start, end, periods).map(|rate| rate * 100.0) else { return "n/a".into() };
    let rate = signed(pct, "%", if pct.abs() < 9.95 { 1 } else { 0 }, decimal_comma);
    if are_years { format!("{rate} a year") } else { format!("CAGR {rate}") }
}

/// `from` and `to` are `(exact, shown)`; `base` is what 100% means for percentage points.
fn difference_text(model: &SequenceChartModel, unit: DiffUnit, percent: bool, base: f64, from: (f64, f64), to: (f64, f64)) -> String {
    match unit {
        // Growth from a loss has no meaningful percentage.
        DiffUnit::Pct if from.0 < 0.0 => "n/a".into(),
        DiffUnit::Pct => compute_pct_delta(from.0, to.0).map_or_else(|| "n/a".into(), |d| signed(d * 100.0, "%", 1, model.decimal_comma)),
        _ if percent => signed(to.0 - from.0, "pp", 1, model.decimal_comma),
        DiffUnit::Pp if base <= 0.0 => "n/a".into(),
        DiffUnit::Pp => signed((to.0 - from.0) / base * 100.0, "pp", 1, model.decimal_comma),
        DiffUnit::Abs => model.format_signed(to.1 - from.1),
    }
}

/// What a kind of chart can carry. The first ones are the most useful.
pub fn can_add(model: &SequenceChartModel, map: &PlotMap) -> Vec<&'static str> {
    let Some(last) = map.columns.last() else { return Vec::new() };
    let (categories, series) = (map.columns.len(), last.parts.len());
    let kind = model.kind;
    let waterfall = kind.is_waterfall();
    let mut out = Vec::new();
    // Every column of a 100% chart is equally high, so there is no total to compare.
    if categories >= 2 && !kind.is_100_pct() {
        out.extend(["cagr", "difference"]);
    }
    if categories >= 2 && !waterfall {
        out.push("series_difference");
    }
    out.push("value_line");
    out.push("bracket");
    if (kind.is_stacked() && !waterfall && !kind.is_horizontal()) && series >= 2 {
        out.push("series_bracket");
    }
    if !kind.is_100_pct() && kind != SequenceChartKind::Area && map.geo.scale.brk.is_none() && !has_foot_mark(model, &map.geo) {
        out.push("axis_break");
    }
    out
}

/// A scale set by hand that leaves zero out, on a chart with a break: the foot of the axis shows that something is
/// missing, also when the break itself lies outside the scale.
fn has_foot_mark(model: &SequenceChartModel, geo: &Geometry) -> bool {
    let scale = geo.scale;
    scale.brk.is_none() && (scale.min > 0.0 || scale.max < 0.0) && axis_break(model).is_some()
}

/// False when the data left nothing to draw: the series is gone, or a break is off the axis.
fn is_drawn(model: &SequenceChartModel, map: &PlotMap, d: &Decoration) -> bool {
    match &d.kind {
        DecorationKind::Cagr { series: Some(s), .. } | DecorationKind::Difference { series: Some(s), .. } => spot(map, 0, Some(*s)).is_some(),
        DecorationKind::AxisBreak { .. } => axis_break(model).is_none() || map.geo.scale.brk.is_some() || has_foot_mark(model, &map.geo),
        _ => true,
    }
}

/// Adds a decoration with sensible starting points. `series` is the selected one, if any.
pub fn add(model: &mut SequenceChartModel, map: &PlotMap, kind: &str, series: Option<usize>) -> Option<u32> {
    let last = map.columns.len().checked_sub(1)?;
    let known = |s: &usize| map.columns.iter().any(|c| c.parts.iter().any(|p| p.series == *s));
    let picked = || series.filter(known).or_else(|| map.columns.iter().find_map(|c| c.parts.first()).map(|p| p.series));
    // Side-by-side charts have no total to compare, only their series.
    let compared = if model.kind.is_stacked() { None } else { picked() };
    let kind = match kind {
        "cagr" => DecorationKind::Cagr { from: 0, to: last, series: compared },
        "difference" => DecorationKind::Difference { from: 0, to: last, series: compared, unit: DiffUnit::Pct, curved: false },
        "series_difference" => DecorationKind::Difference {
            from: last.saturating_sub(1),
            to: last,
            series: Some(picked()?),
            unit: if map.percent { DiffUnit::Pp } else { DiffUnit::Pct },
            curved: true,
        },
        "value_line" => {
            let values: Vec<f64> = (0..=last).filter_map(|c| spot(map, c, compared)).map(|p| p.tip).collect();
            let average = values.iter().sum::<f64>() / values.len().max(1) as f64;
            DecorationKind::ValueLine { value: tidy(average, map), label: "Target".into() }
        }
        "bracket" => DecorationKind::Bracket { from: 0, to: last, text: String::new() },
        "series_bracket" => {
            let parts = &map.columns[last].parts;
            DecorationKind::SeriesBracket { from: parts.first()?.series, to: parts.get(1)?.series, text: String::new() }
        }
        "axis_break" => {
            let (lo, hi) = default_break(map)?;
            let mut scale = map.geo.scale;
            scale.brk = Some(BreakSpan { lo, hi, keep: 0.1 });
            let keep = scale.keep_for_band(9.0, map.geo.axis_len())?;
            DecorationKind::AxisBreak { lo, hi, keep, style: BreakStyle::Wavy }
        }
        _ => return None,
    };
    let id = model.decorations.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    // Nobody can select what is not drawn, so this is the moment to clear it away.
    let gone: Vec<u32> = model.decorations.iter().filter(|d| !is_drawn(model, map, d)).map(|d| d.id).collect();
    model.decorations.retain(|d| !gone.contains(&d.id));
    model.decorations.push(Decoration { id, kind });
    Some(id)
}

/// The middle of the longest stretch without a bar end, so that a new break never hides one.
fn default_break(map: &PlotMap) -> Option<(f64, f64)> {
    let mut ends: Vec<f64> = map.columns.iter().flat_map(|c| c.parts.iter().flat_map(|p| [p.base, p.tip])).collect();
    ends.sort_by(f64::total_cmp);
    let (a, b) = ends.windows(2).map(|w| (w[0], w[1])).max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))?;
    let gap = b - a;
    (gap > 0.0).then(|| (tidy(a + gap * 0.25, map), tidy(b - gap * 0.25, map)))
}

/// Rounds a dragged value to a step that is just visible on this axis.
fn tidy(v: f64, map: &PlotMap) -> f64 {
    let step = 10f64.powf(((map.geo.scale.max - map.geo.scale.min) / 100.0).log10().floor());
    (v / step).round() * step
}

/// Moves one handle of a decoration to a point on the slide.
pub fn drag(model: &mut SequenceChartModel, map: &PlotMap, id: u32, handle: &str, x: f64, y: f64) -> bool {
    let slot = map.geo.slot_at(x, y);
    let value = tidy(map.geo.value_at(x, y), map);
    let edge = |gap: f64| tidy(map.geo.value_across(map.geo.out(map.geo.local(x, y).1, gap)), map);
    let Some(d) = model.decorations.iter_mut().find(|d| d.id == id) else { return false };
    match (&mut d.kind, handle) {
        (DecorationKind::Cagr { from, to, .. } | DecorationKind::Difference { from, to, .. }, "from" | "to") => {
            let (moved, other) = if handle == "from" { (from, *to) } else { (to, *from) };
            // Both ends on one column would leave nothing to compare.
            if slot != other {
                *moved = slot;
            }
        }
        (DecorationKind::Bracket { from, to, .. }, "from" | "to") => *(if handle == "from" { from } else { to }) = slot,
        (DecorationKind::SeriesBracket { from, to, .. }, "from" | "to") => {
            let nearest = map.columns.last().and_then(|c| {
                let off = |p: &Part| (value - p.base).abs().min((value - p.tip).abs()).min(((p.base + p.tip) / 2.0 - value).abs());
                c.parts.iter().min_by(|a, b| off(a).total_cmp(&off(b)))
            });
            if let Some(p) = nearest {
                *(if handle == "from" { from } else { to }) = p.series;
            }
        }
        (DecorationKind::ValueLine { value: v, .. }, "value") => *v = value,
        (DecorationKind::AxisBreak { lo, hi, .. }, "lo") if edge(BREAK_HANDLE_GAP) < *hi => *lo = edge(BREAK_HANDLE_GAP),
        (DecorationKind::AxisBreak { lo, hi, .. }, "hi") if edge(-BREAK_HANDLE_GAP) > *lo => *hi = edge(-BREAK_HANDLE_GAP),
        (DecorationKind::AxisBreak { keep, .. }, "keep") => {
            let Some(b) = map.geo.scale.brk else { return false };
            // The handle sits on the edge of the break, so its distance from the middle is half the height.
            let middle = (map.geo.pos(b.lo) + map.geo.pos(b.hi)) / 2.0;
            let band = 2.0 * (map.geo.local(x, y).1 - middle).abs();
            match map.geo.scale.keep_for_band(band.max(4.0), map.geo.axis_len()) {
                Some(k) => *keep = k,
                None => return false,
            }
        }
        _ => return false,
    }
    true
}

/// Takes over a text the user typed straight into a label on the slide.
pub fn adopt_text(model: &mut SequenceChartModel, id: u32, typed: &str) {
    let typed = typed.trim().to_string();
    let Some(at) = model.decorations.iter().position(|d| d.id == id) else { return };
    // A year at the end belongs to the name; any other number is where the line goes.
    let (name, end) = typed.rsplit_once(char::is_whitespace).unwrap_or(("", &typed));
    let moved = typed_number(model, end).filter(|_| year_of(end).is_none());
    let shown = match model.decorations[at].kind {
        DecorationKind::ValueLine { value, .. } => value_text(model, value),
        _ => String::new(),
    };
    match &mut model.decorations[at].kind {
        DecorationKind::ValueLine { value, label } => {
            // An untouched number keeps the decimals that are not shown.
            *value = moved.filter(|_| end != shown).unwrap_or(*value);
            *label = if moved.is_some() { name.trim_end().into() } else { typed };
        }
        DecorationKind::Bracket { text, .. } | DecorationKind::SeriesBracket { text, .. } => *text = typed,
        _ => {}
    }
}

/// Switches a chart to the other decimal symbol, with the numbers in what was typed into it.
pub fn switch_decimals(model: &mut SequenceChartModel, mode: DecimalMode) {
    model.decimal_comma = mode == DecimalMode::DotToComma;
    let typed = model.decorations.iter_mut().filter_map(|d| match &mut d.kind {
        DecorationKind::ValueLine { label, .. } => Some(label),
        DecorationKind::Bracket { text, .. } | DecorationKind::SeriesBracket { text, .. } => Some(text),
        _ => None,
    });
    typed.chain([&mut model.title]).for_each(|text| *text = switch_numbers(text, mode));
}

/// Reads `$700M`, `-1,050` or `35%` the way this chart writes its numbers.
fn typed_number(model: &SequenceChartModel, text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let digits = digits.strip_prefix(model.prefix.as_str()).unwrap_or(digits).trim_start_matches('$');
    let digits = digits.strip_suffix(model.suffix.as_str()).unwrap_or(digits).trim_end_matches('%');
    let digits = if model.decimal_comma { swap_dot_comma(digits) } else { digits.into() };
    let number: f64 = digits.replace(',', "").parse().ok().filter(|v: &f64| v.is_finite())?;
    // It is read as it is shown: in thousands on a chart in thousands.
    let number = Some(number * model.unit()).filter(|v| v.is_finite())?;
    Some(if text.starts_with('-') { -number } else { number })
}

pub fn set_style(model: &mut SequenceChartModel, id: u32, new_unit: Option<DiffUnit>, new_style: Option<&str>) {
    for d in model.decorations.iter_mut().filter(|d| d.id == id) {
        match &mut d.kind {
            DecorationKind::Difference { unit, curved, .. } => {
                *unit = new_unit.unwrap_or(*unit);
                *curved = new_style.map_or(*curved, |s| s == "curve");
            }
            DecorationKind::AxisBreak { style, .. } => {
                *style = match new_style {
                    Some("straight") => BreakStyle::Straight,
                    Some("wavy") => BreakStyle::Wavy,
                    Some("diagonal") => BreakStyle::Diagonal,
                    _ => *style,
                }
            }
            _ => {}
        }
    }
}

/// `(kind, unit, style, styles to choose from)` for the toolbar.
pub fn describe(d: &Decoration) -> (&'static str, Option<DiffUnit>, Option<&'static str>, &'static [&'static str]) {
    match &d.kind {
        DecorationKind::Cagr { .. } => ("cagr", None, None, &[]),
        DecorationKind::Difference { unit, curved, series, .. } => {
            let style = if *curved { "curve" } else { "arms" };
            // Only the parts of a chart can be joined by a curve; totals are compared beside the chart.
            let choice = series.is_some().then_some(style);
            ("difference", Some(*unit), choice, if choice.is_some() { &["curve", "arms"] } else { &[] })
        }
        DecorationKind::ValueLine { .. } => ("value_line", None, None, &[]),
        DecorationKind::Bracket { .. } => ("bracket", None, None, &[]),
        DecorationKind::SeriesBracket { .. } => ("series_bracket", None, None, &[]),
        DecorationKind::AxisBreak { style, .. } => {
            let style = match style {
                BreakStyle::Straight => "straight",
                BreakStyle::Wavy => "wavy",
                BreakStyle::Diagonal => "diagonal",
            };
            ("axis_break", None, Some(style), &["straight", "wavy", "diagonal"])
        }
    }
}

pub fn axis_break(model: &SequenceChartModel) -> Option<BreakSpan> {
    if model.kind.is_100_pct() || model.kind == SequenceChartKind::Area {
        return None;
    }
    model.decorations.iter().find_map(|d| match d.kind {
        DecorationKind::AxisBreak { lo, hi, keep, .. } => Some(BreakSpan { lo, hi, keep }),
        _ => None,
    })
}

/// Where a value line is drawn. An amount means nothing on an axis in percent, so it stops at the edge there.
pub fn line_value(model: &SequenceChartModel, value: f64) -> f64 {
    if model.kind.is_100_pct() { value.clamp(0.0, 100.0) } else { value }
}

/// The text of a value line: its name and its number.
pub fn line_text(model: &SequenceChartModel, value: f64, label: &str) -> String {
    format!("{label} {}", value_text(model, line_value(model, value))).trim_start().to_string()
}

pub fn value_text(model: &SequenceChartModel, value: f64) -> String {
    if model.kind.is_100_pct() {
        model.format_pct(value)
    } else {
        model.format_value(value)
    }
}

/// Where an entry of a list went when rows or columns were added or removed. `None` when it is gone.
pub(crate) fn moved_to(old: &[String], new: &[String], at: usize) -> Option<usize> {
    let name = old.get(at)?;
    if new.get(at) == Some(name) {
        return Some(at);
    }
    let mut hits = new.iter().enumerate().filter(|(_, n)| *n == name).map(|(i, _)| i);
    match (hits.next(), hits.next()) {
        (Some(i), None) => Some(i),
        // Only the name changed, when what stands here now is new. A name from before is something else that moved here.
        _ => (new.len() >= old.len() && new.get(at).is_some_and(|n| !old.contains(n))).then_some(at),
    }
}

/// Where each entry went of a list that was only put in another order. Entries go by their names, and among equal names
/// first by their numbers. `None` when nothing changed places, or when it is another list.
fn new_places<V: PartialEq>(old: &[(String, V)], new: &[(String, V)]) -> Option<Vec<usize>> {
    let mut free = vec![true; new.len()];
    let mut places = vec![usize::MAX; old.len()];
    // First those that are as they were, so that twins do not take each other's place.
    for same_numbers in [true, false] {
        for (at, (name, numbers)) in old.iter().enumerate() {
            let fits = |i: &usize| free.get(*i) == Some(&true) && new[*i].0 == *name && (!same_numbers || new[*i].1 == *numbers);
            if places[at] != usize::MAX {
                continue;
            }
            if let Some(i) = Some(at).filter(fits).or_else(|| (0..new.len()).find(fits)) {
                (places[at], free[i]) = (i, false);
            }
        }
    }
    let is_new_order = old.len() == new.len() && !places.contains(&usize::MAX) && places.iter().enumerate().any(|(at, to)| at != *to);
    is_new_order.then_some(places)
}

/// The series and the columns of a chart, each with its numbers in an order that does not depend on the other.
fn lines(d: &SequenceData) -> [Vec<(String, Vec<f64>)>; 2] {
    // The numbers of a row change places with its columns, and those of a column with the rows.
    let sorted = |mut numbers: Vec<f64>| {
        numbers.sort_by(f64::total_cmp);
        numbers
    };
    let column = |c: usize| sorted(d.series.iter().filter_map(|s| s.values.get(c).copied()).collect());
    [
        d.series.iter().map(|s| (s.name.clone(), sorted(s.values.clone()))).collect(),
        d.categories.iter().enumerate().map(|(c, name)| (name.clone(), column(c))).collect(),
    ]
}

/// [`new_places`] for the series and for the columns of a chart.
pub fn line_moves(old: &SequenceData, new: &SequenceData) -> [Option<Vec<usize>>; 2] {
    let ([old_series, old_columns], [new_series, new_columns]) = (lines(old), lines(new));
    [new_places(&old_series, &new_series), new_places(&old_columns, &new_columns)]
}

/// Where each entry of a list is now, and `None` for one that is gone. No list at all when each is in its place, or when
/// it is another table.
fn moves<V: PartialEq>(old: &[(String, V)], new: &[(String, V)]) -> Option<Vec<Option<usize>>> {
    if let Some(places) = new_places(old, new) {
        return Some(places.into_iter().map(Some).collect());
    }
    let names = |list: &[(String, V)]| list.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    let (old, new) = (names(old), names(new));
    if !old.iter().any(|name| new.contains(name)) {
        return None;
    }
    let mut is_free = vec![true; new.len()];
    let to: Vec<_> = (0..old.len()).map(|at| moved_to(&old, &new, at).filter(|to| std::mem::take(&mut is_free[*to]))).collect();
    to.iter().enumerate().any(|(at, to)| *to != Some(at)).then_some(to)
}

/// Takes the colors and what was set by hand along when rows or columns are moved, inserted or deleted. What was set by
/// hand goes with a deleted row, as an arrow does.
fn follow_moves(model: &mut SequenceChartModel, old: &SequenceData, new: &SequenceData) {
    // The arms of a survival curve are no rows, and a forest plot has one color.
    if matches!(model.kind, SequenceChartKind::ForestPlot | SequenceChartKind::KaplanMeier) {
        return;
    }
    let is_xy = model.kind.is_xy();
    // In a scatter the colors belong to the groups and the labels to the points, which are rows.
    let [parts, across] = if is_xy {
        let groups = |d: &SequenceData| crate::scatter::groups(model, d).into_iter().map(|name| (name, ())).collect::<Vec<_>>();
        let points = |d: &SequenceData| {
            let text = |cells: &[cc_datasheet::EvalValue]| cells.iter().map(|v| v.display_string(None)).collect::<Vec<_>>();
            d.rows.iter().skip(1).map(|row| (text(row).first().cloned().unwrap_or_default(), text(row))).collect::<Vec<_>>()
        };
        [moves(&groups(old), &groups(new)), moves(&points(old), &points(new))]
    } else {
        let ([old_series, old_columns], [new_series, new_columns]) = (lines(old), lines(new));
        [moves(&old_series, &new_series), moves(&old_columns, &new_columns)]
    };
    if parts.is_none() && across.is_none() {
        return;
    }
    let to = |places: &Option<Vec<Option<usize>>>, at: usize| match places {
        Some(places) => places.get(at).copied().unwrap_or((at >= PART_UP).then_some(at)),
        None => Some(at),
    };
    let has_types = !is_xy && (model.kind == SequenceChartKind::Combo || !model.series_plot_types.is_empty());
    if let Some(places) = parts.as_ref().filter(|_| has_types) {
        // Without a type of its own, the series drawn last is the line of a combo. That has to be written down now.
        let count = places.len();
        let last = model.series_order.last().copied().filter(|_| model.series_order.len() == count).unwrap_or(count - 1);
        let usual = |s: usize| if s == last && count > 1 { SeriesPlotType::Line } else { SeriesPlotType::Column };
        let was: Vec<_> = (0..count).map(|s| model.series_plot_types.get(s).copied().unwrap_or_else(|| usual(s))).collect();
        let mut types = vec![SeriesPlotType::Column; new.series.len()];
        for (s, to) in places.iter().enumerate() {
            to.iter().for_each(|to| types[*to] = was[s]);
        }
        let is_line_gone = was.contains(&SeriesPlotType::Line) && !types.contains(&SeriesPlotType::Line);
        model.series_plot_types = if is_line_gone { Vec::new() } else { types };
    }
    if let Some(places) = &parts {
        let was = |s: usize| model.color_places.get(s).copied().unwrap_or(s);
        let count = places.iter().flatten().map(|to| to + 1).max().unwrap_or(0).max(places.len()).max(model.color_places.len());
        let mut now = vec![None; count];
        for (s, to) in places.iter().enumerate() {
            to.iter().for_each(|to| now[*to] = Some(was(s)));
        }
        // What nobody has now stays in the list: a new row gets a color of its own, and undo finds the one from before.
        let mut free = (0..count).filter(|s| places.get(*s).copied().flatten().is_none()).map(was);
        let now: Vec<usize> = now.into_iter().filter_map(|place| place.or_else(|| free.next())).collect();
        model.color_places = if now.iter().enumerate().all(|(s, place)| s == *place) { Vec::new() } else { now };
    }
    model.part_colors = std::mem::take(&mut model.part_colors).into_iter().filter_map(|(part, rgb)| Some((to(&parts, part)?, rgb))).collect();
    model.tints = std::mem::take(&mut model.tints).into_iter().filter_map(|(part, tint)| Some((to(&parts, part)?, tint))).collect();
    model.pie.pulled_out = std::mem::take(&mut model.pie.pulled_out).into_iter().filter_map(|(part, by)| Some((to(&parts, part)?, by))).collect();
    model.their_labels = std::mem::take(&mut model.their_labels).into_iter().filter_map(|(part, column)| to(&parts, part).zip(to(&across, column))).collect();
    let prefix = format!("{}_", model.chart_id);
    let is_pie = model.kind.is_pie();
    // The outer `None` is for a label that belongs to no row and no column, the inner one for a label that is gone.
    let renamed = |part: &str| -> Option<Option<String>> {
        let number = |text: &str| text.parse::<usize>().ok();
        if let Some(point) = part.strip_prefix("lbl_p") {
            return Some(to(&across, number(point)?).map(|point| format!("lbl_p{point}")));
        }
        if let Some((series, column)) = part.strip_prefix("lbl_s").and_then(|p| p.split_once("_c")) {
            // A pie has one column of its own, whichever that is in the sheet.
            let column = if is_pie { Some(number(column)?) } else { to(&across, number(column)?) };
            return Some(to(&parts, number(series)?).zip(column).map(|(series, column)| format!("lbl_s{series}_c{column}")));
        }
        if let Some(series) = part.strip_prefix("ser_") {
            return Some(to(&parts, number(series)?).map(|series| format!("ser_{series}")));
        }
        let (kind, column) = part.split_once('_').filter(|(kind, _)| !is_pie && matches!(*kind, "tot" | "cat"))?;
        Some(to(&across, number(column)?).map(|column| format!("{kind}_{column}")))
    };
    model.manual_label_offsets = std::mem::take(&mut model.manual_label_offsets)
        .into_iter()
        .filter_map(|(id, offset)| match id.strip_prefix(&prefix).and_then(renamed) {
            Some(part) => Some((format!("{prefix}{}", part?), offset)),
            None => Some((id, offset)),
        })
        .collect();
}

/// Keeps every arrow and bracket on its own columns and series when the sheet changes shape.
/// Goes by names, so it also holds after an undo or a pasted table.
pub fn follow_sheet(model: &mut SequenceChartModel, old: &SequenceData, new: &SequenceData) {
    if model.kind == SequenceChartKind::Gantt {
        return crate::gantt::follow_sheet(model, old, new);
    }
    crate::highlight::follow_sheet(model, old, new);
    follow_moves(model, old, new);
    let [series_to, column_to] = if model.kind.is_xy() { [None, None] } else { line_moves(old, new) };
    if old.series.iter().map(|s| &s.values).ne(new.series.iter().map(|s| &s.values)) {
        model.held_axis = None;
    }
    let names = |d: &SequenceData| -> Vec<String> { d.series.iter().map(|s| s.name.clone()).collect() };
    let (old_series, new_series) = (names(old), names(new));
    let last = new.categories.len().saturating_sub(1);
    let column = |i: usize| column_to.as_ref().and_then(|to| to.get(i).copied()).or_else(|| moved_to(&old.categories, &new.categories, i)).unwrap_or(i).min(last);
    let series_at = |s: usize| series_to.as_ref().and_then(|to| to.get(s).copied()).or_else(|| moved_to(&old_series, &new_series, s));
    model.decorations.retain_mut(|d| match &mut d.kind {
        DecorationKind::Cagr { from, to, series } | DecorationKind::Difference { from, to, series, .. } => {
            (*from, *to) = (column(*from), column(*to));
            if from == to {
                (*from, *to) = (to.saturating_sub(1), (*to).max(1).min(last));
            }
            series.as_mut().is_none_or(|s| series_at(*s).map(|i| *s = i).is_some())
        }
        DecorationKind::Bracket { from, to, .. } => {
            (*from, *to) = (column(*from), column(*to));
            true
        }
        DecorationKind::SeriesBracket { from, to, .. } => {
            let ends = (series_at(*from), series_at(*to));
            let Some(kept) = ends.0.or(ends.1) else { return false };
            (*from, *to) = (kept, ends.1.unwrap_or(kept));
            true
        }
        _ => true,
    });
}

struct Spot {
    start: f64,
    end: f64,
    tip: f64,
    /// `(exact, shown)`
    number: (f64, f64),
}

fn spot(map: &PlotMap, category: usize, series: Option<usize>) -> Option<Spot> {
    let col = map.columns.get(category)?;
    Some(match series {
        None => Spot { start: col.start, end: col.end, tip: col.tip, number: (col.value, col.shown) },
        Some(s) => {
            let p = col.parts.iter().find(|p| p.series == s)?;
            Spot { start: p.start, end: p.end, tip: p.tip, number: (p.value, p.shown) }
        }
    })
}

pub(crate) fn bezier(from: (f64, f64), via: (f64, f64), to: (f64, f64)) -> impl Iterator<Item = (f64, f64)> {
    (1..=5).map(move |i| {
        let t = i as f64 / 5.0;
        let mix = |a: f64, b: f64, c: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
        (mix(from.0, via.0, to.0), mix(from.1, via.1, to.1))
    })
}

/// A curly brace over `u0..u1`, open at `w0` and pointed at `w1`.
fn brace(u0: f64, u1: f64, w0: f64, w1: f64) -> Vec<(f64, f64)> {
    let (um, wm) = ((u0 + u1) / 2.0, (w0 + w1) / 2.0);
    let r = ((u1 - u0).abs() / 4.0).min(6.0) * (u1 - u0).signum();
    let mut pts = vec![(u0, w0)];
    pts.extend(bezier((u0, w0), (u0, wm), (u0 + r, wm)));
    pts.push((um - r, wm));
    pts.extend(bezier((um - r, wm), (um, wm), (um, w1)));
    pts.extend(bezier((um, w1), (um, wm), (um + r, wm)));
    pts.push((u1 - r, wm));
    pts.extend(bezier((u1 - r, wm), (u1, wm), (u1, w0)));
    pts
}

pub(crate) fn bounds_of(points: &[(f64, f64)]) -> RectPtBaseline {
    let fold = |f: fn(f64, f64) -> f64, start: f64, axis: fn(&(f64, f64)) -> f64| points.iter().map(axis).fold(start, f);
    let (left, top) = (fold(f64::min, f64::INFINITY, |p| p.0), fold(f64::min, f64::INFINITY, |p| p.1));
    let (right, bottom) = (fold(f64::max, f64::NEG_INFINITY, |p| p.0), fold(f64::max, f64::NEG_INFINITY, |p| p.1));
    RectPtBaseline { left, top, width: right - left, height: bottom - top }
}

/// An open curve or, with a fill, a closed area through `points` on the slide.
pub fn freeform(cc_shape_id: String, role: &str, points: Vec<(f64, f64)>, fill_rgb: Option<u32>) -> CompiledShape {
    CompiledShape {
        cc_shape_id,
        role: role.into(),
        kind: if fill_rgb.is_some() { CompiledShapeKind::Polygon } else { CompiledShapeKind::Curve },
        bounds_pt: bounds_of(&points),
        points,
        fill_rgb,
        ..Default::default()
    }
}

/// Draws one decoration in chart directions, whether the chart stands or lies.
struct Pen<'a> {
    geo: &'a Geometry,
    prefix: String,
    /// Lines go under the numbers of the chart, labels over them.
    lines: &'a mut Vec<CompiledShape>,
    labels: &'a mut Vec<CompiledShape>,
    handles: &'a mut Vec<DecorationHandle>,
    id: u32,
    style: &'a Style,
    has_look: bool,
}

impl Pen<'_> {
    fn line(&mut self, name: &str, a: (f64, f64), b: (f64, f64), dashed: bool, arrow: bool) {
        let (p, q) = (self.geo.point(a.0, a.1), self.geo.point(b.0, b.1));
        self.lines.push(CompiledShape {
            cc_shape_id: format!("{}_{name}", self.prefix),
            role: "chart_deco_line".into(),
            kind: CompiledShapeKind::Line,
            bounds_pt: bounds_of(&[p, q]),
            line_endpoints: Some((p.0, p.1, q.0, q.1)),
            line_rgb: Some(if dashed { self.style.thin } else { self.style.mark }),
            line_weight_pt: if dashed { 0.75 } else { 1.25 },
            dash_style: dashed.then_some(DASH),
            arrow,
            ..Default::default()
        });
    }

    fn curve(&mut self, name: &str, points: &[(f64, f64)], arrow: bool) {
        let on_slide = points.iter().map(|p| self.geo.point(p.0, p.1)).collect();
        self.lines.push(CompiledShape {
            line_rgb: Some(self.style.mark),
            line_weight_pt: 1.25,
            arrow,
            ..freeform(format!("{}_{name}", self.prefix), "chart_deco_line", on_slide, None)
        });
    }

    /// A label centered on a point, with a white bubble when it covers a line.
    fn text(&mut self, at: (f64, f64), text: String, bubble: bool) {
        let (x, y) = self.geo.point(at.0, at.1);
        let w = text.chars().count() as f64 * 4.4 + if bubble { 14.0 } else { 2.0 };
        self.labels.push(CompiledShape {
            cc_shape_id: format!("{}_txt", self.prefix),
            role: "chart_deco_label".into(),
            kind: match (bubble, self.has_look) {
                (true, true) => CompiledShapeKind::Pill,
                (true, false) => CompiledShapeKind::Oval,
                _ => CompiledShapeKind::TextLabel,
            },
            bounds_pt: RectPtBaseline { left: x - w / 2.0, top: y - BUBBLE_H / 2.0, width: w, height: BUBBLE_H },
            text: Some(text),
            text_rgb: Some(if bubble { self.style.pill.1 } else { self.style.ink }),
            fill_rgb: bubble.then_some(self.style.pill.0),
            line_rgb: (bubble && !self.has_look).then_some(self.style.pill.1),
            line_weight_pt: if bubble && !self.has_look { 0.75 } else { 0.0 },
            font_size_pt: 8.0,
            bold: true,
            align: 2,
            ..Default::default()
        });
    }

    fn dot(&mut self, name: &str, at: (f64, f64)) {
        let (x, y) = self.geo.point(at.0, at.1);
        const R: f64 = 2.4;
        self.lines.push(CompiledShape {
            cc_shape_id: format!("{}_{name}", self.prefix),
            role: "chart_deco_dot".into(),
            kind: CompiledShapeKind::Oval,
            bounds_pt: RectPtBaseline { left: x - R, top: y - R, width: 2.0 * R, height: 2.0 * R },
            fill_rgb: Some(self.style.mark),
            ..Default::default()
        });
    }

    fn handle(&mut self, name: &str, at: (f64, f64)) {
        let (x, y) = self.geo.point(at.0, at.1);
        self.handle_over(name, RectPtBaseline { left: x - 7.0, top: y - 7.0, width: 14.0, height: 14.0 }, (x, y));
    }

    fn handle_over(&mut self, name: &str, bounds_pt: RectPtBaseline, dot: (f64, f64)) {
        self.handles.push(DecorationHandle { deco_id: self.id, handle: name.into(), bounds_pt, dot_x_pt: dot.0, dot_y_pt: dot.1 });
    }
}

/// A growth line over the columns of a standing chart: from over its first column to beside the number of its last one.
struct Rising {
    from: (f64, f64),
    to: (f64, f64),
    /// Room taken by the arrows before this one.
    lift: f64,
    /// Always free, but flat and far above low columns.
    lane: f64,
}

impl Rising {
    /// Both ends of the line and the middle of its number, over every column and number between them.
    fn place(&self, map: &PlotMap, labels: &[CompiledShape], text: &str) -> ((f64, f64), (f64, f64), (f64, f64)) {
        let top_of = |c: &Column| c.parts.iter().map(|p| map.geo.pos(p.tip).min(map.geo.pos(p.base))).fold(map.geo.pos(c.tip), f64::min);
        // Left, top and right. What stands above the lane is no hindrance: the title and the key.
        let mut below: Vec<(f64, f64, f64)> = map.columns.iter().map(|c| (c.start, top_of(c), c.end)).collect();
        below.extend(labels.iter().filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())).map(text_rect).filter(|r| r.3 > self.lane).map(|r| (r.0, r.1, r.2)));
        let over = |x: f64| below.iter().filter(|b| b.0 <= x && x <= b.2).map(|b| b.1).fold(f64::INFINITY, f64::min);
        let last = below.iter().filter(|b| b.0 <= self.to.0 && self.to.0 <= b.2).min_by(|a, b| a.1.total_cmp(&b.1)).copied();
        let (left, top) = last.map_or((self.to.0, self.to.1), |b| (b.0, b.1));
        let near = self.to.0 - (self.to.0 - self.from.0) * 0.25;
        let a = (self.from.0, over(self.from.0).min(self.from.1) - 6.0);
        // Beside a number, over anything wider.
        let b = if left - 6.0 > near { (left - 6.0, top) } else { (self.to.0, top - 6.0) };

        let half = (text.chars().count() as f64 * 4.4 + 14.0) / 2.0;
        let line = |x: f64| a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0);
        // How far the line must go up to clear everything between `l` and `r`, `room` above and below it.
        let need = |l: f64, r: f64, room: f64, y: &dyn Fn(f64) -> f64| {
            let hit = below.iter().filter(|o| o.2 > l && o.0 < r);
            hit.flat_map(|o| [o.0.max(l), o.2.min(r)].map(|x| y(x) + room - o.1)).fold(0.0, f64::max)
        };
        let up = need(a.0, b.0, 2.0, &line) + self.lift;
        let spots = [0.42, 0.5, 0.34, 0.58, 0.26, 0.66].map(|t| a.0 + (b.0 - a.0) * t);
        let missing = |x: f64| need(x - half, x + half, BUBBLE_H / 2.0 + 1.0, &|_| line(x) - up);
        let x = spots.into_iter().find(|&x| missing(x) <= 0.0).unwrap_or(spots[1]);
        let up = up + missing(x);
        if a.1.min(b.1) - up < self.lane - BUBBLE_H / 2.0 {
            return ((a.0, self.lane), (self.to.0, self.lane), ((a.0 + self.to.0) / 2.0, self.lane));
        }
        ((a.0, a.1 - up), (b.0, b.1 - up), (x, line(x) - up))
    }
}

/// Draws everything but axis breaks, which belong under the labels (see [`draw_break`]).
/// The label of a value line is already in `labels`, stacked with the series names.
pub fn draw(
    model: &SequenceChartModel,
    map: &PlotMap,
    categories: &[String],
    lines: &mut Vec<CompiledShape>,
    labels: &mut Vec<CompiledShape>,
) -> Vec<DecorationHandle> {
    let geo = &map.geo;
    let is_h = geo.is_h;
    let mut handles = Vec::new();
    let Some(last) = map.columns.len().checked_sub(1) else { return handles };
    let (u_start, u_end) = geo.along_range();
    let high_end = geo.pos(geo.scale.max);
    let (mut high, mut along) = lane_starts(model);
    for d in &model.decorations {
        let lane = lane_size(&d.kind, is_h);
        // Middle of this decoration's own lane.
        let w_lane = geo.out(high_end, high + lane.0 / 2.0);
        let u_lane = u_end + along + lane.1 / 2.0;
        high += lane.0;
        along += lane.1;
        let prefix = format!("{}_deco_{}", model.chart_id, d.id);
        let mut pen = Pen { geo, prefix, lines, labels, handles: &mut handles, id: d.id, style: model.style(), has_look: model.look.is_some() };
        match &d.kind {
            DecorationKind::Cagr { from, to, series } => {
                let (from, to) = ((*from).min(last), (*to).min(last));
                let (from, to) = (from.min(to), from.max(to));
                let (Some(p), Some(q)) = (spot(map, from, *series), spot(map, to, *series)) else { continue };
                let (up, uq) = ((p.start + p.end) / 2.0, (q.start + q.end) / 2.0);
                // The legs stop short of the number over each column, or over a neighbour close by.
                let clear = |column: &Column, u: f64, tip: f64| {
                    let near = column.parts.iter().filter(|p| p.start - 16.0 < u && u < p.end + 16.0);
                    let top = near.map(|p| p.base.max(p.tip)).fold(tip, f64::max);
                    let two_lines = model.kind.is_mekko() || (model.kind.is_waterfall() && model.label_content == LabelContentMode::Both);
                    match (is_h, two_lines) {
                        // Totals of stacked bars stand in one row beside the plot.
                        (true, _) if model.kind.is_stacked() && !model.kind.is_waterfall() => geo.out(high_end, 48.0),
                        (true, true) => geo.out(geo.pos(top), 70.0),
                        (true, false) => geo.out(geo.pos(top), 44.0),
                        (false, true) => geo.out(geo.pos(top), 30.0),
                        (false, false) => geo.out(geo.pos(top), 20.0),
                    }
                };
                let years = periods(&categories[from], &categories[to], to - from);
                let are_years = year_of(&categories[from]).is_some() && year_of(&categories[to]).is_some();
                let text = match model.look {
                    Some(_) => growth_text(p.number.0, q.number.0, years, are_years, model.decimal_comma),
                    None => cagr_text(p.number.0, q.number.0, years, model.decimal_comma),
                };
                if model.look.is_some() && !is_h {
                    let at = Rising { from: (up, geo.pos(p.tip)), to: (uq, geo.pos(q.tip)), lift: high - lane.0 - lane_starts(model).0, lane: w_lane };
                    let (a, b, mid) = at.place(map, pen.labels, &text);
                    pen.line("b", a, b, false, false);
                    pen.dot("p", a);
                    pen.dot("q", b);
                    pen.text(mid, text, true);
                    pen.handle("from", a);
                    pen.handle("to", b);
                    continue;
                }
                pen.line("a", (up, clear(&map.columns[from], up, p.tip)), (up, w_lane), false, false);
                pen.line("b", (up, w_lane), (uq, w_lane), false, false);
                pen.line("c", (uq, w_lane), (uq, clear(&map.columns[to], uq, q.tip)), false, true);
                pen.text(((up + uq) / 2.0, w_lane), text, true);
                pen.handle("from", (up, w_lane));
                pen.handle("to", (uq, w_lane));
            }
            DecorationKind::Difference { from, to, series, unit, curved } => {
                let (from, to) = ((*from).min(last), (*to).min(last));
                let (Some(p), Some(q)) = (spot(map, from, *series), spot(map, to, *series)) else { continue };
                let (wp, wq) = (geo.pos(p.tip), geo.pos(q.tip));
                // The totals of a 100% chart are amounts, only its parts are shares.
                let percent = map.percent && (series.is_some() || !model.kind.is_100_pct());
                let text = difference_text(model, *unit, percent, map.columns[0].value, p.number, q.number);
                if *curved {
                    let (a, b) = if from <= to { (p.end, q.start) } else { (p.start, q.end) };
                    let um = (a + b) / 2.0;
                    let mut pts = vec![(a, wp)];
                    pts.extend(bezier((a, wp), (um, wp), (um, (wp + wq) / 2.0)));
                    pts.extend(bezier((um, (wp + wq) / 2.0), (um, wq), (b, wq)));
                    pen.curve("curve", &pts, true);
                    // Over the curve, out of the way of the numbers inside the bars.
                    let lift = if is_h { geo.out(wp.max(wq), 24.0) } else { geo.out(wp.min(wq), 10.0) };
                    pen.text((um, lift), text, true);
                    pen.handle("from", (a, wp));
                    pen.handle("to", (b, wq));
                } else {
                    pen.line("a", (p.end, wp), (u_lane, wp), true, false);
                    pen.line("b", (q.end, wq), (u_lane, wq), true, false);
                    pen.line("c", (u_lane, wp), (u_lane, wq), false, true);
                    // A short arrow would vanish behind its own number.
                    let room = if is_h { text.chars().count() as f64 * 4.4 + 22.0 } else { BUBBLE_H + 12.0 };
                    let far = if is_h { wp.max(wq) } else { wp.min(wq) };
                    let at = if (wp - wq).abs() >= room { (wp + wq) / 2.0 } else { geo.out(far, room / 2.0) };
                    pen.text((u_lane, at), text, true);
                    pen.handle("from", (p.end, wp));
                    pen.handle("to", (q.end, wq));
                }
            }
            DecorationKind::ValueLine { value, .. } => {
                let w = geo.pos(line_value(model, *value));
                pen.line("a", (u_start, w), (u_end + margins(model).1, w), false, false);
                if let Some(line) = pen.lines.last_mut() {
                    line.dash_style = Some(DASH);
                }
                let (x, y) = geo.point(u_start, w);
                let strip = if is_h {
                    RectPtBaseline { left: x - 4.0, top: y, width: 8.0, height: u_end - u_start }
                } else {
                    RectPtBaseline { left: x, top: y - 4.0, width: u_end - u_start, height: 8.0 }
                };
                pen.handle_over("value", strip, (x, y));
                let label_id = text_shape_id(&model.chart_id, d.id);
                if let Some(rect) = pen.labels.iter().find(|s| s.cc_shape_id == label_id).map(|s| s.bounds_pt) {
                    pen.handle_over("value", rect, (x, y));
                }
            }
            DecorationKind::Bracket { from, to, text } => {
                let (from, to) = ((*from).min(last), (*to).min(last));
                let (from, to) = (from.min(to), from.max(to));
                let (a, b) = (map.columns[from].start, map.columns[to].end);
                let (open, tip) = (geo.out(w_lane, -lane.0 / 2.0), geo.out(w_lane, -lane.0 / 2.0 + 8.0));
                pen.curve("a", &brace(a, b, open, tip), false);
                let auto = if from == to { categories[from].clone() } else { format!("{} – {}", categories[from], categories[to]) };
                let text = if text.is_empty() { auto } else { text.clone() };
                let gap = if is_h { text.chars().count() as f64 * 2.2 + 3.0 } else { 6.5 };
                pen.text(((a + b) / 2.0, geo.out(tip, gap)), text, false);
                pen.handle("from", (a, open));
                pen.handle("to", (b, open));
            }
            DecorationKind::SeriesBracket { from, to, text } => {
                let col = &map.columns[last];
                let place = |s: &usize| col.parts.iter().position(|p| p.series == *s);
                let (Some(i), Some(j)) = (place(from), place(to)) else { continue };
                let parts = &col.parts[i.min(j)..=i.max(j)];
                let (lo, hi) = (geo.pos(parts[0].base), geo.pos(parts[parts.len() - 1].tip));
                let u = u_lane - lane.1 / 2.0;
                let pts: Vec<_> = brace(lo, hi, u, u + 9.0).into_iter().map(|(w, u)| (u, w)).collect();
                pen.curve("a", &pts, false);
                let shown: f64 = parts.iter().map(|p| p.shown).sum();
                let text = if text.is_empty() { value_text(model, shown) } else { text.clone() };
                pen.text((u + 16.5, (lo + hi) / 2.0), text, false);
                if let Some(label) = pen.labels.last_mut().filter(|_| !is_h) {
                    label.bounds_pt.left = u + 12.0;
                    label.align = 1;
                }
                let (first, second) = if i <= j { ("from", "to") } else { ("to", "from") };
                pen.handle(first, (u, lo));
                pen.handle(second, (u, hi));
            }
            DecorationKind::AxisBreak { .. } => {
                let Some(b) = geo.scale.brk else { continue };
                pen.handle("lo", (u_start, geo.out(geo.pos(b.lo), -BREAK_HANDLE_GAP)));
                pen.handle("hi", (u_start, geo.out(geo.pos(b.hi), BREAK_HANDLE_GAP)));
                pen.handle("keep", (u_end, geo.pos(b.hi)));
            }
        }
    }
    handles
}

/// The values the gap of an axis break leaves out, where its two edges lie across the chart, and how far the wave
/// swings beyond them.
pub(crate) fn break_wave(model: &SequenceChartModel, geo: &Geometry) -> Option<((f64, f64), (f64, f64), f64)> {
    let (left_out, edges) = match geo.scale.brk {
        Some(b) => ((b.lo, b.hi), (geo.pos(b.lo), geo.pos(b.hi))),
        None if has_foot_mark(model, geo) => {
            let (end, inward) = if geo.scale.min > 0.0 { (geo.scale.min, 1.0) } else { (geo.scale.max, -1.0) };
            ((end, end), (geo.out(geo.pos(end), 5.0 * inward), geo.out(geo.pos(end), 10.0 * inward)))
        }
        None => return None,
    };
    let reach = model.decorations.iter().find_map(|d| match d.kind {
        DecorationKind::AxisBreak { style, .. } => Some(match style {
            BreakStyle::Straight => 0.0,
            BreakStyle::Wavy => WAVE,
            BreakStyle::Diagonal => SLANT,
        }),
        _ => None,
    })?;
    Some((left_out, edges, reach))
}

/// The white gap of an axis break, across every bar that runs through it and at the axis itself.
pub fn draw_break(model: &SequenceChartModel, map: &PlotMap, out: &mut Vec<CompiledShape>) {
    let geo = &map.geo;
    let Some((left_out, edges, _)) = break_wave(model, geo) else { return };
    let Some((id, style)) = model.decorations.iter().find_map(|d| match d.kind {
        DecorationKind::AxisBreak { style, .. } => Some((d.id, style)),
        _ => None,
    }) else {
        return;
    };
    let (u_start, u_end) = geo.along_range();
    let mut cuts: Vec<(String, f64, f64)> = vec![("axis".into(), u_start - 5.0, u_start + 5.0)];
    if matches!(model.kind, SequenceChartKind::Line | SequenceChartKind::Combo) && geo.scale.brk.is_some() {
        cuts = vec![("axis".into(), u_start - 5.0, u_end)];
    } else if model.kind != SequenceChartKind::Line {
        for (c, col) in map.columns.iter().enumerate() {
            if col.parts.iter().any(|p| p.base.min(p.tip) < left_out.1 && p.base.max(p.tip) > left_out.0) {
                cuts.push((c.to_string(), col.start - 3.0, col.end + 3.0));
            }
        }
    }
    for (name, u0, u1) in cuts {
        let edge = |across: f64| -> Vec<(f64, f64)> {
            // A step every 2 pt, and no more than a slide can show, whatever frame a deck holds.
            let steps = if style == BreakStyle::Wavy { ((u1 - u0) / 2.0).ceil().clamp(1.0, 2000.0) as usize } else { 1 };
            (0..=steps)
                .map(|i| {
                    let t = i as f64 / steps as f64;
                    let along = u0 + (u1 - u0) * t;
                    let shift = match style {
                        BreakStyle::Straight => 0.0,
                        BreakStyle::Wavy => WAVE * ((along - u0) * std::f64::consts::TAU / 14.0).sin(),
                        BreakStyle::Diagonal => SLANT * (1.0 - 2.0 * t),
                    };
                    geo.point(along, across + shift)
                })
                .collect()
        };
        let (low, high) = (edge(edges.0), edge(edges.1));
        let id = format!("{}_deco_{id}_{name}", model.chart_id);
        let gap = low.iter().chain(high.iter().rev()).copied().collect();
        out.push(freeform(format!("{id}_gap"), "chart_deco_break", gap, Some(model.ground())));
        for (side, pts) in [("lo", low), ("hi", high)] {
            out.push(CompiledShape {
                line_rgb: Some(model.style().thin),
                line_weight_pt: 1.0,
                ..freeform(format!("{id}_{side}"), "chart_deco_break", pts, None)
            });
        }
    }
}

/// True when the numbers of this chart are percentages already.
pub fn shows_percent(model: &SequenceChartModel) -> bool {
    model.kind.is_100_pct() || model.number_format == NumberFormatKind::Percent
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, CompiledSequenceChart, SequenceData};
    use cc_datasheet::EvalValue;
    use SequenceChartKind::*;

    fn chart_with(kind: SequenceChartKind, decorations: &[&str]) -> (SequenceChartModel, SequenceData) {
        let frame = RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 };
        let mut model = SequenceChartModel::new("c", kind, frame);
        let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
        for d in decorations {
            let map = compile_sequence_chart(&model, &data, None).map;
            add(&mut model, &map, d, None).unwrap();
        }
        (model, data)
    }

    fn label(chart: &CompiledSequenceChart, id: u32) -> String {
        let id = text_shape_id("c", id);
        chart.overlay_shapes.iter().find(|s| s.cc_shape_id == id).and_then(|s| s.text.clone()).unwrap()
    }

    #[test]
    fn growth_rates_count_years_from_the_labels() {
        assert_eq!(["2024", "FY24", "FY 26E", "'27", "2026e"].map(year_of), [Some(2024), Some(2024), Some(2026), Some(2027), Some(2026)]);
        assert_eq!(["Q1", "24", "Base", "Q1 24", "FY", "20245"].map(year_of), [None; 6]);
        assert_eq!(periods("FY20", "FY25", 1), 5.0);
        assert_eq!(periods("Q1", "Q4", 3), 3.0);
        assert_eq!(cagr_text(473.0, 918.0, 3.0, false), "CAGR +24.7%");
        assert_eq!(cagr_text(200.0, 100.0, 1.0, false), "CAGR -50.0%");
        assert_eq!(cagr_text(-5.0, 100.0, 2.0, false), "CAGR n/a");
    }

    #[test]
    fn differences_read_in_values_percent_and_points() {
        let (mut m, data) = chart_with(StackedColumn, &["difference"]);
        let mut read = |unit| {
            set_style(&mut m, 1, Some(unit), None);
            label(&compile_sequence_chart(&m, &data, None), 1)
        };
        // 473 to 918; points are shares of the first column.
        assert_eq!([DiffUnit::Abs, DiffUnit::Pct, DiffUnit::Pp].map(&mut read), ["+$445M", "+94.1%", "+94.1pp"]);

        let (mut m, data) = chart_with(Stacked100Column, &["series_difference"]);
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "+3.8pp");
        set_style(&mut m, 1, Some(DiffUnit::Pct), Some("arms"));
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "+8.7%");
    }

    #[test]
    fn an_arrow_follows_the_sheet() {
        let (m, mut data) = chart_with(Waterfall, &["difference"]);
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "+1.2%");
        data.series[0].values[2] = 77.0; // Price 35 -> 77
        let chart = compile_sequence_chart(&m, &data, None);
        assert_eq!(label(&chart, 1), "+11.2%");
        assert!(chart.overlay_shapes.iter().any(|s| s.cc_shape_id == "c_tot_5" && s.text.as_deref() == Some("$482M")));
    }

    #[test]
    fn ends_can_be_dragged_to_other_columns_but_not_onto_each_other() {
        let (mut m, data) = chart_with(StackedColumn, &["cagr"]);
        let map = compile_sequence_chart(&m, &data, None).map;
        let middle = |c: usize| (map.columns[c].start + map.columns[c].end) / 2.0;
        assert!(drag(&mut m, &map, 1, "to", middle(2), 200.0));
        assert_eq!(m.decorations[0].kind, DecorationKind::Cagr { from: 0, to: 2, series: None });
        assert!(drag(&mut m, &map, 1, "to", middle(0), 200.0));
        assert_eq!(m.decorations[0].kind, DecorationKind::Cagr { from: 0, to: 2, series: None });
        assert!(!drag(&mut m, &map, 1, "value", middle(1), 200.0) && !drag(&mut m, &map, 9, "to", middle(1), 200.0));
    }

    #[test]
    fn a_value_line_is_dropped_where_it_is_dragged_also_upside_down() {
        for upside_down in [false, true] {
            let (mut m, data) = chart_with(Waterfall, &["value_line"]);
            m.upside_down = upside_down;
            let map = compile_sequence_chart(&m, &data, None).map;
            let y = 300.0;
            assert!(drag(&mut m, &map, 1, "value", 200.0, y));
            let after = compile_sequence_chart(&m, &data, None);
            let at = after.handles.iter().find(|h| h.handle == "value").unwrap().dot_y_pt;
            assert!((at - y).abs() < 1.0, "{at} upside down: {upside_down}");
        }
    }

    #[test]
    fn a_break_hides_no_bar_end_and_its_handles_resize_it() {
        for kind in [StackedColumn, StackedBar, ClusteredColumn, Line, Combo, Waterfall, MekkoAbsolute] {
            let (mut m, data) = chart_with(kind, &["axis_break"]);
            let chart = compile_sequence_chart(&m, &data, None);
            let b = chart.map.geo.scale.brk.expect("broken");
            for p in chart.map.columns.iter().flat_map(|c| &c.parts) {
                assert!(p.tip <= b.lo || p.tip >= b.hi, "{kind:?}: {p:?} ends in the break {b:?}");
            }
            assert!(!can_add(&m, &chart.map).contains(&"axis_break"), "one break per chart");
            let top = chart.handles.iter().find(|h| h.handle == "keep").unwrap();
            let further = if chart.map.geo.is_h { (top.dot_x_pt + 3.0, top.dot_y_pt) } else { (top.dot_x_pt, top.dot_y_pt - 3.0) };
            assert!(drag(&mut m, &chart.map, 1, "keep", further.0, further.1));
            let wider = compile_sequence_chart(&m, &data, None).map.geo;
            let height = |g: &Geometry| (g.pos(b.hi) - g.pos(b.lo)).abs();
            assert!((height(&wider) - height(&chart.map.geo) - 6.0).abs() < 0.5, "{kind:?}");
        }
    }

    #[test]
    fn typed_text_is_kept_and_the_value_behind_a_line_stays_live() {
        let (mut m, data) = chart_with(StackedColumn, &["value_line", "bracket"]);
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "Target $690M");
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 2), "FY24 – FY27E");
        adopt_text(&mut m, 1, "Budget $690M");
        adopt_text(&mut m, 2, "Plan period ");
        let map = compile_sequence_chart(&m, &data, None).map;
        let y = map.geo.pos(500.0);
        drag(&mut m, &map, 1, "value", 100.0, y);
        let chart = compile_sequence_chart(&m, &data, None);
        assert_eq!((label(&chart, 1), label(&chart, 2)), ("Budget $500M".to_string(), "Plan period".to_string()));
    }

    #[test]
    fn decorations_survive_saving_and_a_shorter_sheet() {
        let kinds = ["cagr", "difference", "series_difference", "value_line", "bracket", "series_bracket", "axis_break"];
        let (m, mut data) = chart_with(StackedColumn, &kinds);
        let saved = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<SequenceChartModel>(&saved).unwrap(), m);
        data.categories.truncate(1);
        data.series.truncate(1);
        data.series[0].values.truncate(1);
        compile_sequence_chart(&m, &data, None);
        compile_sequence_chart(&m, &SequenceData::default(), None);
    }

    #[test]
    fn a_value_line_stays_in_the_plot_when_the_data_or_the_axis_changes() {
        for (kind, then, factor) in [(StackedColumn, StackedColumn, 0.1), (Waterfall, Waterfall, 0.1), (ClusteredBar, ClusteredBar, 0.1), (MekkoAbsolute, Mekko, 1.0)] {
            let (mut m, mut data) = chart_with(kind, &["value_line"]);
            m.kind = then;
            data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= factor);
            let chart = compile_sequence_chart(&m, &data, None);
            let (dot, plot) = (chart.handles[0].clone(), chart.plot_rect_pt);
            let inside = dot.dot_x_pt >= plot.left - 0.1 && dot.dot_x_pt <= plot.left + plot.width + 0.1 && dot.dot_y_pt >= plot.top - 0.1 && dot.dot_y_pt <= plot.top + plot.height + 0.1;
            assert!(inside, "{then:?}: {dot:?} is outside {plot:?}");
        }
    }

    #[test]
    fn totals_of_a_marimekko_are_never_percentage_points_of_money() {
        let (mut m, data) = chart_with(MekkoAbsolute, &["difference"]);
        m.kind = Mekko;
        let mut read = |unit| {
            set_style(&mut m, 1, Some(unit), None);
            label(&compile_sequence_chart(&m, &data, None), 1)
        };
        assert_eq!([DiffUnit::Abs, DiffUnit::Pct, DiffUnit::Pp].map(&mut read), ["-$330M", "-80.5%", "-80.5pp"]);
    }

    #[test]
    fn a_change_from_a_negative_number_has_no_percentage() {
        let (mut m, mut data) = chart_with(ClusteredColumn, &["difference"]);
        let end = data.categories.len() - 1;
        (data.series[0].values[0], data.series[0].values[end]) = (-50.0, 25.0);
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "n/a");
        set_style(&mut m, 1, Some(DiffUnit::Abs), None);
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "+$75M");
    }

    #[test]
    fn a_series_bracket_stays_beside_its_own_bars_after_a_flip() {
        let (mut m, data) = chart_with(StackedColumn, &["series_bracket"]);
        m.bounds_pt.left = 492.0;
        m.kind = StackedBar;
        let chart = compile_sequence_chart(&m, &data, None);
        let text = chart.overlay_shapes.iter().find(|s| s.cc_shape_id == text_shape_id("c", 1)).unwrap().bounds_pt;
        let (from, to) = (&chart.handles[0], &chart.handles[1]);
        let middle = text.left + text.width / 2.0;
        assert!(from.dot_x_pt.min(to.dot_x_pt) < middle && middle < from.dot_x_pt.max(to.dot_x_pt), "{text:?}");
        assert!(text.top + text.height <= m.bounds_pt.top + m.bounds_pt.height, "{text:?} is under the frame");
    }

    #[test]
    fn a_series_that_drops_to_zero_reads_minus_100_percent() {
        let (m, mut data) = chart_with(StackedColumn, &["series_difference"]);
        let end = data.categories.len() - 1;
        data.series[0].values[end] = 0.0;
        assert_eq!(label(&compile_sequence_chart(&m, &data, None), 1), "-100.0%");
    }

    #[test]
    fn a_break_that_fell_off_the_axis_can_be_replaced() {
        let (mut m, mut data) = chart_with(StackedColumn, &["axis_break"]);
        data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= 0.05);
        let map = compile_sequence_chart(&m, &data, None).map;
        assert_eq!(map.geo.scale.brk, None);
        assert!(can_add(&m, &map).contains(&"axis_break"));
        assert!(add(&mut m, &map, "axis_break", None).is_some());
        assert_eq!(m.decorations.len(), 1, "the old one is gone: {:?}", m.decorations);
        assert!(!compile_sequence_chart(&m, &data, None).handles.is_empty());
    }

    #[test]
    fn the_edges_of_a_break_move_the_way_they_are_dragged() {
        for upside_down in [false, true] {
            let (mut m, data) = chart_with(Waterfall, &["axis_break"]);
            m.upside_down = upside_down;
            let chart = compile_sequence_chart(&m, &data, None);
            let b = chart.map.geo.scale.brk.unwrap();
            let ends = |m: &SequenceChartModel| match m.decorations[0].kind {
                DecorationKind::AxisBreak { lo, hi, .. } => (lo, hi),
                _ => unreachable!(),
            };
            let spot = |name: &str| chart.handles.iter().find(|h| h.handle == name).map(|h| (h.dot_x_pt, h.dot_y_pt)).unwrap();
            let up = if upside_down { 1.0 } else { -1.0 };
            let ((lx, ly), (hx, hy)) = (spot("lo"), spot("hi"));
            assert!(drag(&mut m, &chart.map, 1, "lo", lx, ly) && drag(&mut m, &chart.map, 1, "hi", hx, hy));
            assert_eq!(ends(&m), (b.lo, b.hi), "picked up and put back");
            assert!(drag(&mut m, &chart.map, 1, "lo", lx, ly + 3.0 * up) && drag(&mut m, &chart.map, 1, "hi", hx, hy - 3.0 * up));
            assert!(ends(&m).0 > b.lo && ends(&m).1 < b.hi, "{:?} should be inside {b:?}", ends(&m));
        }
    }

    #[test]
    fn a_break_past_the_end_of_the_axis_grows_as_far_as_it_is_dragged() {
        let (mut m, mut data) = chart_with(StackedColumn, &["axis_break"]);
        data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= 0.15);
        let height = |g: &Geometry| g.scale.brk.map(|b| (g.pos(b.hi) - g.pos(b.lo)).abs()).unwrap();
        let chart = compile_sequence_chart(&m, &data, None);
        let top = chart.handles.iter().find(|h| h.handle == "keep").unwrap();
        assert!(drag(&mut m, &chart.map, 1, "keep", top.dot_x_pt, top.dot_y_pt - 3.0));
        let wider = compile_sequence_chart(&m, &data, None).map.geo;
        assert!((height(&wider) - height(&chart.map.geo) - 6.0).abs() < 0.5, "{} to {}", height(&chart.map.geo), height(&wider));
    }

    #[test]
    fn every_number_on_a_chart_follows_the_decimal_symbol() {
        let texts = |m: &SequenceChartModel, data: &SequenceData| -> Vec<String> {
            compile_sequence_chart(m, data, None).overlay_shapes.into_iter().filter_map(|s| s.text).collect()
        };
        for (kind, decorations) in [
            (StackedColumn, &["cagr", "value_line", "difference"][..]),
            (Stacked100Bar, &["series_difference"]),
            (Waterfall, &[]),
            (Mekko, &[]),
            (Pie, &[]),
            (Scatter, &[]),
            (Bubble, &[]),
            (Gantt, &[]),
        ] {
            let (mut m, mut data) = chart_with(kind, decorations);
            m.decimals = 1;
            for cell in data.rows.iter_mut().flatten().filter(|_| matches!(kind, Scatter | Bubble)) {
                if let EvalValue::Number(n) = cell {
                    *n /= 100.0;
                }
            }
            if kind == Gantt {
                *data.rows[1].last_mut().unwrap() = EvalValue::Number(1.5);
            }
            let dots = texts(&m, &data);
            m.decimal_comma = true;
            let commas: Vec<String> = dots.iter().map(|t| switch_numbers(t, DecimalMode::DotToComma)).collect();
            assert_ne!(dots, commas, "{kind:?} shows a number with a decimal point");
            assert_eq!(texts(&m, &data), commas, "{kind:?}");
        }
    }

    #[test]
    fn typed_words_of_a_chart_switch_too_and_its_numbers_are_read_the_new_way() {
        let (mut m, _) = chart_with(StackedColumn, &["value_line", "bracket"]);
        m.title = "Sales of $1,234.5bn".into();
        adopt_text(&mut m, 1, "Goal of 1.5% $690M");
        adopt_text(&mut m, 2, "Up 2.5x");
        switch_decimals(&mut m, DecimalMode::DotToComma);
        assert_eq!((m.title.as_str(), m.decimal_comma), ("Sales of $1.234,5bn", true));
        assert!(matches!(&m.decorations[0].kind, DecorationKind::ValueLine { label, .. } if label == "Goal of 1,5%"), "{:?}", m.decorations);
        assert!(matches!(&m.decorations[1].kind, DecorationKind::Bracket { text, .. } if text == "Up 2,5x"));
        for (typed, value) in [("Plan 1.500", 1500.0), ("$1.234,5M", 1234.5), ("-0,5", -0.5)] {
            adopt_text(&mut m, 1, typed);
            assert!(matches!(m.decorations[0].kind, DecorationKind::ValueLine { value: v, .. } if v == value), "{typed}: {:?}", m.decorations[0]);
        }
    }

    #[test]
    fn a_number_typed_into_a_value_line_moves_the_line() {
        let (mut m, data) = chart_with(StackedColumn, &["value_line"]);
        let mut after = |typed: &str| {
            adopt_text(&mut m, 1, typed);
            label(&compile_sequence_chart(&m, &data, None), 1)
        };
        assert_eq!(after("Budget $700M"), "Budget $700M");
        assert_eq!(after("Budget 1,050"), "Budget $1,050M");
        assert_eq!(after("Target 2027"), "Target 2027 $1,050M", "a year is part of the name");
        assert_eq!(after("$650M"), "$650M");
        assert_eq!(after("Goal"), "Goal $650M");
    }

    fn table(rows: &[&[&str]]) -> cc_datasheet::Datasheet {
        cc_datasheet::Datasheet::from_rows("", &rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect::<Vec<_>>())
    }

    /// The model after the rows or columns of its sheet changed places, and after that was undone.
    fn reordered(model: &SequenceChartModel, ds: &cc_datasheet::Datasheet, is_cols: bool, order: &[usize]) -> [SequenceChartModel; 2] {
        let (mut m, mut ds) = (model.clone(), ds.clone());
        let old = extract_series_from_datasheet(&ds);
        assert!(ds.reorder(is_cols, order));
        let new = extract_series_from_datasheet(&ds);
        follow_sheet(&mut m, &old, &new);
        let moved = m.clone();
        assert!(ds.undo());
        follow_sheet(&mut m, &new, &extract_series_from_datasheet(&ds));
        [moved, m]
    }

    #[test]
    fn what_was_set_by_hand_goes_along_when_rows_and_columns_change_places() {
        let ds = table(&[&["", "FY24", "FY25"], &["US", "1", "2"], &["EU", "3", "4"], &["JP", "5", "6"]]);
        let mut m = SequenceChartModel::new("c", Combo, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        let offset = |dx_pt| crate::labels::ManualLabelOffset { dx_pt, dy_pt: 0.0 };
        m.series_plot_types.clear();
        m.part_colors = [(0, 0x111111), (2, 0x333333), (crate::sequence::PART_OTHER, 0x999999)].into();
        m.set_tint(1, crate::tint::Tint { slot: 7, pct: 60 }, &[(7, 0x15803D)]);
        m.manual_label_offsets = [("c_lbl_s0_c1", 1.0), ("c_cat_0", 2.0), ("c_tot_1", 3.0), ("c_ser_2", 4.0)].map(|(id, dx)| (id.to_string(), offset(dx))).into();
        m.decorations = vec![Decoration { id: 1, kind: DecorationKind::SeriesBracket { from: 0, to: 1, text: String::new() } }];
        let ids = |m: &SequenceChartModel| m.manual_label_offsets.iter().map(|(id, o)| (id.clone(), o.dx_pt)).collect::<Vec<_>>();
        let named = |names: &[(&str, f64)]| names.iter().map(|(id, dx)| (id.to_string(), *dx)).collect::<Vec<_>>();

        // US goes below JP, and the line, which the last row is until somebody says otherwise, stays with JP.
        let [moved, back] = reordered(&m, &ds, false, &[0, 2, 3, 1]);
        assert_eq!(moved.part_colors.iter().map(|(k, v)| (*k, *v)).filter(|c| c.0 != 0).collect::<Vec<_>>(), [(1, 0x333333), (2, 0x111111), (1003, 0x999999)]);
        assert_eq!(moved.tints.keys().collect::<Vec<_>>(), [&0]);
        assert_eq!(ids(&moved), named(&[("c_cat_0", 2.0), ("c_lbl_s2_c1", 1.0), ("c_ser_1", 4.0), ("c_tot_1", 3.0)]));
        use crate::sequence::SeriesPlotType::{Column, Line};
        assert_eq!(moved.series_plot_types, [Column, Line, Column]);
        assert_eq!(moved.decorations[0].kind, DecorationKind::SeriesBracket { from: 2, to: 0, text: String::new() });
        assert_eq!((&back.part_colors, ids(&back), back.series_plot_types.as_slice()), (&m.part_colors, ids(&m), &[Column, Column, Line][..]));
        assert_eq!(back.decorations, m.decorations);

        // The columns change places.
        let [moved, back] = reordered(&m, &ds, true, &[0, 2, 1]);
        assert_eq!(ids(&moved), named(&[("c_cat_1", 2.0), ("c_lbl_s0_c0", 1.0), ("c_ser_2", 4.0), ("c_tot_0", 3.0)]));
        assert_eq!((&moved.part_colors, ids(&back)), (&m.part_colors, ids(&m)));

        // Two rows of the same name are told apart by their numbers.
        let twins = table(&[&["", "FY24"], &["US", "1"], &["US", "3"]]);
        let [moved, back] = reordered(&m, &twins, false, &[0, 2, 1]);
        assert_eq!((moved.part_colors.get(&1), back.part_colors.get(&0)), (Some(&0x111111), Some(&0x111111)));
    }

    #[test]
    fn the_colors_of_the_look_stay_with_their_names_when_rows_change_places() {
        let rows = table(&[&["", "FY24", "FY25"], &["US", "1", "2"], &["EU", "3", "4"], &["JP", "5", "6"]]);
        let points = table(&[&["", "X", "Y", "Group"], &["A", "1", "2", "US"], &["B", "3", "4", "EU"], &["C", "5", "6", "JP"]]);
        for (kind, ds) in [(StackedColumn, &rows), (Line, &rows), (Mekko, &rows), (Pie, &rows), (Waterfall, &rows), (Scatter, &points)] {
            let mut m = SequenceChartModel::new("c", kind, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
            m.start_in(crate::style::Look::HOUSE);
            let colors = |m: &SequenceChartModel| [0, 1, 2].map(|part| m.part_color(part));
            let [us, eu, jp] = colors(&m);
            let [moved, back] = reordered(&m, ds, false, &[0, 2, 3, 1]);
            assert_eq!((colors(&moved), &back), ([eu, jp, us], &m), "{kind:?}");
            // Another look still reaches them, and a row that is added has a color of its own.
            let [mut moved, mut plain] = [moved, m];
            moved.change_look(crate::style::Look::CRIMSON);
            plain.change_look(crate::style::Look::CRIMSON);
            let [us, eu, jp] = colors(&plain);
            assert_eq!((colors(&moved), moved.part_color(3)), ([eu, jp, us], plain.part_color(3)), "{kind:?}");
            assert!(moved.part_colors.is_empty(), "nobody picked one");
            // One more move adds to the first.
            let mut ds = ds.clone();
            ds.reorder(false, &[0, 2, 3, 1]);
            assert_eq!(colors(&reordered(&moved, &ds, false, &[0, 2, 1, 3])[0]), [jp, eu, us], "{kind:?}");
        }

        // A chart from before the looks has its colors in a list.
        let mut m = SequenceChartModel::new("c", StackedColumn, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        m.series_colors = vec![m.part_color(0), 0x654321];
        let [mut moved, _] = reordered(&m, &rows, false, &[0, 2, 3, 1]);
        assert_eq!(moved.part_color(0), 0x654321);
        moved.change_look(crate::style::Look::HOUSE);
        assert_eq!(moved.part_colors, [(0, 0x654321)].into(), "EU was picked, and is first now");
    }

    #[test]
    fn everything_stays_with_its_row_when_one_is_inserted_or_deleted() {
        let us = ["US", "1", "2"];
        let (eu, jp, cn) = (["EU", "3", "4"], ["JP", "5", "6"], ["CN", "7", "8"]);
        let sheet = |rows: &[[&str; 3]]| {
            let all: Vec<&[&str]> = std::iter::once(&["", "FY24", "FY25"][..]).chain(rows.iter().map(|row| &row[..])).collect();
            extract_series_from_datasheet(&table(&all))
        };
        let three = sheet(&[us, eu, jp]);
        let after = |m: &SequenceChartModel, old: &SequenceData, new: &SequenceData| {
            let mut m = m.clone();
            follow_sheet(&mut m, old, new);
            m
        };
        let offset = |dx_pt| crate::labels::ManualLabelOffset { dx_pt, dy_pt: 0.0 };
        let ids = |m: &SequenceChartModel| m.manual_label_offsets.iter().map(|(id, o)| (id.clone(), o.dx_pt)).collect::<Vec<_>>();
        let named = |names: &[(&str, f64)]| names.iter().map(|(id, dx)| (id.to_string(), *dx)).collect::<Vec<_>>();
        for kind in [StackedColumn, Pie, Waterfall, Line] {
            let mut m = SequenceChartModel::new("c", kind, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
            m.start_in(crate::style::Look::HOUSE);
            let [a, b, c, d] = [0, 1, 2, 3].map(|part| m.part_color(part));
            let colors = |m: &SequenceChartModel| [0, 1, 2, 3].map(|part| m.part_color(part));
            // The colors of the look: a new row gets one that nobody has, and undo brings all back.
            let four = sheet(&[us, cn, eu, jp]);
            let inserted = after(&m, &three, &four);
            assert_eq!(colors(&inserted), [a, d, b, c], "{kind:?}");
            assert_eq!(after(&inserted, &four, &three), m, "{kind:?}");
            let (two, one) = (sheet(&[eu, jp]), sheet(&[jp]));
            let deleted = after(&m, &three, &two);
            assert_eq!(colors(&deleted)[..2], [b, c], "{kind:?}");
            assert_eq!(after(&after(&after(&deleted, &two, &one), &one, &two), &two, &three), m, "{kind:?}: two undos");

            // What was set by hand goes along, and goes with its row.
            m.set_tint(2, crate::tint::Tint { slot: 7, pct: 60 }, &[(7, 0x15803D)]);
            m.set_part_color(0, 0x111111);
            m.set_part_color(crate::sequence::PART_OTHER, 0x999999);
            m.pie.pulled_out = [(0, 0.2)].into();
            m.their_labels = vec![(0, 0), (2, 1)];
            m.manual_label_offsets = [("c_lbl_s0_c0", 1.0), ("c_ser_2", 4.0), ("c_title", 5.0)].map(|(id, dx)| (id.to_string(), offset(dx))).into();
            let inserted = after(&m, &three, &sheet(&[cn, us, eu, jp]));
            assert_eq!(inserted.part_colors.keys().copied().collect::<Vec<_>>(), [1, 3, crate::sequence::PART_OTHER], "{kind:?}");
            assert_eq!((inserted.part_color(1), inserted.tints.keys().collect::<Vec<_>>()), (0x111111, vec![&3]));
            assert_eq!(inserted.pie.pulled_out, [(1, 0.2)].into());
            assert_eq!(inserted.their_labels, [(1, 0), (3, 1)]);
            assert_eq!(ids(&inserted), named(&[("c_lbl_s1_c0", 1.0), ("c_ser_3", 4.0), ("c_title", 5.0)]));
            let deleted = after(&m, &three, &two);
            assert_eq!((deleted.part_colors.keys().copied().collect::<Vec<_>>(), deleted.pie.pulled_out.len()), (vec![1, crate::sequence::PART_OTHER], 0));
            assert_eq!(ids(&deleted), named(&[("c_ser_1", 4.0), ("c_title", 5.0)]));
            assert_eq!(deleted.their_labels, [(1, 1)]);

            // A new name, a row at the end and another table change nothing.
            for new in [[us, cn, jp].as_slice(), &[us, eu, jp, cn], &[cn], &[["A", "1", "2"], ["B", "1", "2"]]] {
                assert_eq!(after(&m, &three, &sheet(new)), m, "{kind:?}: {new:?}");
            }
        }

        // The labels go with the columns as well, and the line of a combo stays the line until it is deleted.
        let mut m = SequenceChartModel::new("c", Combo, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        m.series_plot_types.clear();
        m.manual_label_offsets = [("c_lbl_s0_c1", 1.0), ("c_cat_0", 2.0), ("c_tot_1", 3.0)].map(|(id, dx)| (id.to_string(), offset(dx))).into();
        let wide = extract_series_from_datasheet(&table(&[&["", "FY23", "FY24", "FY25"], &["US", "9", "1", "2"], &["EU", "9", "3", "4"], &["JP", "9", "5", "6"]]));
        assert_eq!(ids(&after(&m, &three, &wide)), named(&[("c_cat_1", 2.0), ("c_lbl_s0_c2", 1.0), ("c_tot_2", 3.0)]));
        use crate::sequence::SeriesPlotType::{Column, Line as Drawn};
        let four = sheet(&[us, eu, cn, jp]);
        let inserted = after(&m, &three, &four);
        assert_eq!(inserted.series_plot_types, [Column, Column, Column, Drawn]);
        assert_eq!(after(&inserted, &four, &sheet(&[us, eu, cn])).series_plot_types, [], "the last one is the line again");
    }

    /// The arms of a survival curve are columns, and its rows are times.
    #[test]
    fn a_new_time_leaves_the_colors_of_the_arms() {
        let mut m = SequenceChartModel::new("c", KaplanMeier, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        m.set_part_color(1, 0x123456);
        let before = m.clone();
        let [old, new] = [vec!["0", "6", "12"], vec!["0", "3", "6", "12"]].map(|times| {
            let rows: Vec<[&str; 3]> = times.into_iter().map(|t| [t, "100", "90"]).collect();
            let all: Vec<&[&str]> = std::iter::once(&["Months", "Drug", "Control"][..]).chain(rows.iter().map(|row| &row[..])).collect();
            extract_series_from_datasheet(&table(&all))
        });
        follow_sheet(&mut m, &old, &new);
        assert_eq!(m, before);
    }

    #[test]
    fn the_groups_and_points_of_a_scatter_keep_what_was_set_by_hand() {
        let ds = table(&[&["", "X", "Y", "Group"], &["A", "1", "2", "Core"], &["B", "3", "4", "New"], &["C", "5", "6", "Core"]]);
        let mut m = SequenceChartModel::new("c", Scatter, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        m.part_colors = [(1, 0x123456)].into();
        m.manual_label_offsets = [("c_lbl_p0".to_string(), crate::labels::ManualLabelOffset { dx_pt: 9.0, dy_pt: 0.0 })].into();
        let [moved, back] = reordered(&m, &ds, false, &[0, 2, 3, 1]);
        assert_eq!(moved.part_colors, [(0, 0x123456)].into(), "New comes first now");
        assert_eq!(moved.manual_label_offsets.keys().collect::<Vec<_>>(), ["c_lbl_p2"]);
        assert_eq!((back.part_colors, back.manual_label_offsets), (m.part_colors, m.manual_label_offsets));
    }

    #[test]
    fn arrows_stay_on_their_columns_when_the_sheet_changes_shape() {
        let (m, old) = chart_with(StackedColumn, &["cagr", "bracket", "series_difference", "series_bracket"]);
        let changed = |change: &dyn Fn(&mut SequenceData)| {
            let (mut m, mut new) = (m.clone(), old.clone());
            change(&mut new);
            follow_sheet(&mut m, &old, &new);
            (compile_sequence_chart(&m, &new, None), m)
        };
        let before = compile_sequence_chart(&m, &old, None);
        let (more, moved) = changed(&|d| {
            d.categories.insert(0, "FY23".into());
            d.totals.insert(0, false);
            d.series.iter_mut().for_each(|s| s.values.insert(0, 10.0));
        });
        assert!((1..=4).all(|id| label(&more, id) == label(&before, id)));
        assert_eq!(moved.decorations[0].kind, DecorationKind::Cagr { from: 1, to: 4, series: None });

        // The last column goes: the arrow ends on the one before it, never with both ends on one column.
        let cut = |d: &mut SequenceData| {
            d.categories.pop();
            d.totals.pop();
            for s in &mut d.series {
                s.values.pop();
            }
        };
        let (_, m3) = changed(&cut);
        assert_eq!(m3.decorations[0].kind, DecorationKind::Cagr { from: 0, to: 2, series: None });
        assert!(matches!(m3.decorations[2].kind, DecorationKind::Difference { from: 1, to: 2, .. }), "{:?}", m3.decorations[2]);

        // Its series goes: the arrow has nothing left to say. The bracket keeps the series it still has.
        let (_, m4) = changed(&|d| drop(d.series.remove(0)));
        assert_eq!(m4.decorations.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2, 4]);
        // A new name for a column changes nothing.
        assert_eq!(changed(&|d| d.categories[3] = "FY27 plan".into()).1, m);
    }

    #[test]
    fn a_shape_on_the_slide_knows_its_decoration() {
        assert_eq!(decoration_of_shape("cc_chart_1_deco_12_txt"), Some(12));
        assert_eq!(decoration_of_shape("cc_chart_1_deco_3_axis_gap"), Some(3));
        assert_eq!(decoration_of_shape("cc_chart_1_lbl_s0_c1"), None);
    }
}
