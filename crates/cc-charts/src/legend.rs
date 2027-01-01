//! The legend: the names and colors of a chart in one place, which can be moved.

use crate::maps::data::{Point, Ring};
use crate::sequence::{compile_sequence_chart, fit_text, make_text_shape, text_width, CompiledSequenceChart, CompiledShape, CompiledShapeKind, SequenceChartKind, SequenceChartModel, SequenceData};
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

pub const NO_LEGEND: &str = "This chart has no names and colors that a legend could list.";

const FONT_PT: f64 = 8.0;
pub(crate) const ROW_H: f64 = 13.0;
/// From the left edge of the legend to its names.
pub(crate) const NAME_X: f64 = 14.0;
/// Between two names of a row.
const GAP: f64 = 8.0;

/// Where a legend can stand without being put there by hand. It follows the chart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// A column beside the plot.
    #[default]
    Right,
    /// A column in a corner of the plot.
    Inside,
    /// A row on the line of the heading.
    Top,
    /// A row under the plot.
    Bottom,
}

impl Place {
    pub const ALL: [Self; 4] = [Self::Right, Self::Inside, Self::Top, Self::Bottom];

    pub fn id(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Inside => "inside",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn is_row(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// A legend that is on the chart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LegendSettings {
    /// Left and top as shares of the chart, where it was dropped by hand; `None` is its place.
    pub at: Option<(f64, f64)>,
    /// The names side by side, not under each other.
    pub row: bool,
    pub place: Place,
    /// From the last name to the first, as in the key it was taken over from.
    // lean: a key in any other order than ours or its reverse keeps ours.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
}

/// One line of the legend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegendEntry {
    /// The series, slice or group it names.
    pub part: usize,
    pub name: String,
    pub rgb: u32,
    pub is_line: bool,
}

/// Adds the legend or takes it away. One that is there keeps its place.
pub fn set(model: &mut SequenceChartModel, on: bool) -> Result<(), &'static str> {
    if model.kind.is_clinical() || model.kind == SequenceChartKind::Gantt {
        return Err(NO_LEGEND);
    }
    model.legend = on.then(|| model.legend.unwrap_or_else(|| start(model.kind)));
    Ok(())
}

/// The first legend of a chart. That of a map stands on the sea.
pub(crate) fn start(kind: SequenceChartKind) -> LegendSettings {
    LegendSettings { place: if kind == SequenceChartKind::Map { Place::Inside } else { Place::Right }, ..Default::default() }
}

/// Puts the upper left corner of the legend where it was dropped, as far as it stays on the chart.
pub fn move_to(model: &mut SequenceChartModel, data: &SequenceData, x: f64, y: f64) {
    let Some(set) = model.legend else { return };
    // Measured as a legend that was moved: it reserves no room of its own.
    let mut free = model.clone();
    free.legend = Some(LegendSettings { at: Some((0.0, 0.0)), ..set });
    let Some(size) = compile_sequence_chart(&free, data, None).legend else { return };
    let frame = model.bounds_pt;
    let share = |at: f64, from: f64, span: f64, own: f64| (at - from).clamp(0.0, (span - own).max(0.0)) / span.max(1.0);
    let at = (share(x, frame.left, frame.width, size.width), share(y, frame.top, frame.height, size.height));
    if at.0.is_finite() && at.1.is_finite() {
        model.legend = Some(LegendSettings { at: Some(at), ..set });
    }
}

/// Puts the legend in one of its places, in the form that belongs there.
pub fn set_place(model: &mut SequenceChartModel, place: Place) {
    if let Some(set) = &mut model.legend {
        *set = LegendSettings { at: None, row: place.is_row(), place, ..*set };
    }
}

/// Makes the legend a row or a column. One that stands in a place goes to a place for that form.
pub fn set_row(model: &mut SequenceChartModel, row: bool) {
    match model.legend {
        Some(LegendSettings { at: None, .. }) => set_place(model, if row { Place::Bottom } else { Place::Right }),
        Some(set) => model.legend = Some(LegendSettings { row, ..set }),
        None => {}
    }
}

/// Where the legend of this chart would be in each of its places.
pub fn places(model: &SequenceChartModel, data: &SequenceData) -> Vec<(Place, RectPtBaseline)> {
    let mut with = model.clone();
    if set(&mut with, true).is_err() {
        return Vec::new();
    }
    // Inside a pie lies on its slices.
    let offered = Place::ALL.into_iter().filter(|p| !(model.kind.is_pie() && *p == Place::Inside));
    offered
        .filter_map(|place| {
            set_place(&mut with, place);
            Some((place, compile_sequence_chart(&with, data, None).legend?))
        })
        .collect()
}

/// Whether something that is to be read lies under `at`: a bar, a slice, a point, a text or the heading.
pub fn lies_on(chart: &CompiledSequenceChart, at: RectPtBaseline) -> bool {
    const FILLED: [&str; 5] = ["chart_fb_bar", "chart_fb_point", "chart_fb_marker", "chart_fb_slice", "chart_fb_area"];
    let meets = |b: RectPtBaseline| b.left < at.left + at.width && at.left < b.left + b.width && b.top < at.top + at.height && at.top < b.top + b.height;
    // The box around a country is mostly sea and other countries.
    let meets_rings = |rings: &[Ring]| {
        let is_in = |p: &Point| p.0 > at.left && p.0 < at.left + at.width && p.1 > at.top && p.1 < at.top + at.height;
        let corners = [(at.left, at.top), (at.left + at.width, at.top), (at.left, at.top + at.height), (at.left + at.width, at.top + at.height)];
        rings.iter().flatten().any(is_in) || corners.iter().any(|c| holds(rings, *c))
    };
    let is_under = |s: &CompiledShape| meets(s.bounds_pt) && (s.rings.is_empty() || meets_rings(&s.rings));
    let drawn = chart.fallback_geometry_shapes.iter().any(|s| FILLED.contains(&s.role.as_str()) && is_under(s));
    drawn
        || chart.overlay_shapes.iter().filter(|s| !s.role.starts_with("chart_legend")).any(|s| {
            let Some(text) = s.text.as_deref().filter(|t| !t.is_empty()) else { return false };
            let mut b = s.bounds_pt;
            // The box of the heading is as wide as the chart; only its words count.
            if s.role == "chart_title" {
                b.width = b.width.min(text_width(text, s.font_size_pt) + 4.0);
            }
            meets(b)
        })
}

/// Whether the point lies in the area of these outlines, by the even-odd rule.
fn holds(rings: &[Ring], (x, y): Point) -> bool {
    let sides = rings.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
    sides.filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0).count() % 2 == 1
}

/// The legend was let go here.
pub fn drop_at(model: &mut SequenceChartModel, data: &SequenceData, x: f64, y: f64) {
    move_to(model, data, x, y);
    settle(model, data);
}

/// A legend stays where it is, unless it lies on something; then it goes to the nearest free place.
pub fn settle(model: &mut SequenceChartModel, data: &SequenceData) {
    let chart = compile_sequence_chart(model, data, None);
    let Some(dropped) = chart.legend.filter(|at| lies_on(&chart, *at)) else { return };
    let middle = |r: &RectPtBaseline| (r.left + r.width / 2.0, r.top + r.height / 2.0);
    let far = |r: &RectPtBaseline| (middle(r).0 - middle(&dropped).0).hypot(middle(r).1 - middle(&dropped).1);
    let free = places(model, data).into_iter().filter(|(place, at)| {
        let mut there = model.clone();
        set_place(&mut there, *place);
        !lies_on(&compile_sequence_chart(&there, data, None), *at)
    });
    if let Some((place, _)) = free.min_by(|a, b| far(&a.1).total_cmp(&far(&b.1))) {
        set_place(model, place);
    }
}

/// What a legend of this chart lists, from its top.
pub fn entries(model: &SequenceChartModel, data: &SequenceData) -> Vec<LegendEntry> {
    let mut with = model.clone();
    if set(&mut with, true).is_err() {
        return Vec::new();
    }
    compile_sequence_chart(&with, data, None).legend_entries
}

/// The series, slice or group a shape of the legend stands for.
pub fn part_of(shape_id: &str) -> Option<usize> {
    let (head, part) = shape_id.rsplit_once('_')?;
    (head.ends_with("_legend_key") || head.ends_with("_legend_name")).then(|| part.parse().ok())?
}

/// What a map has around the lines of its legend.
#[derive(Default)]
pub(crate) struct Around<'a> {
    /// What the colors count, over the names or before them.
    pub head: &'a str,
    /// Width and height that are left free under a column.
    pub foot: (f64, f64),
}

const HEAD_LINE: f64 = 10.0;

impl Around<'_> {
    fn head_h(&self) -> f64 {
        if self.head.is_empty() { 0.0 } else { (self.head.matches('\r').count() + 1) as f64 * HEAD_LINE + 3.0 }
    }

    fn head_w(&self) -> f64 {
        if self.head.is_empty() { 0.0 } else { text_width(self.head, FONT_PT) * 1.08 + GAP }
    }
}

/// Width and height of a legend with these names.
pub(crate) fn size_with(model: &SequenceChartModel, around: &Around, names: &[&str], row: bool) -> (f64, f64) {
    let (frame, name_x) = (model.bounds_pt, key_of(model).2);
    if row {
        let width: f64 = names.iter().map(|n| item_w(n, name_x)).sum::<f64>() - GAP + around.head_w();
        return (width.min(frame.width - 8.0), ROW_H);
    }
    let widest = names.iter().map(|n| text_width(n, FONT_PT)).fold(16.0, f64::max);
    // lean: very many names are squeezed into the height of the chart and would touch; about 20 fit the starting one.
    let line = ROW_H.min((frame.height - 8.0) / names.len().max(1) as f64);
    let width = (widest + name_x + 8.0).max(around.head_w()).max(around.foot.0);
    (width.min(frame.width * 0.3), around.head_h() + line * names.len() as f64 + around.foot.1)
}

/// Width and height of a key, and from its left edge to the name. Pale steps of one color need more of it to be told apart.
fn key_of(model: &SequenceChartModel) -> (f64, f64, f64) {
    if model.kind == SequenceChartKind::Map { (12.0, 9.0, 18.0) } else { (6.0, 6.0, NAME_X) }
}

fn item_w(name: &str, name_x: f64) -> f64 {
    name_x + text_width(name, FONT_PT) + GAP
}

/// The width that the plot has to leave beside it: only for a column in its place on the right.
pub(crate) fn room<'a>(model: &SequenceChartModel, names: impl Iterator<Item = &'a str>) -> f64 {
    room_with(model, &Around::default(), names)
}

pub(crate) fn room_with<'a>(model: &SequenceChartModel, around: &Around, names: impl Iterator<Item = &'a str>) -> f64 {
    let names: Vec<&str> = names.filter(|n| !n.is_empty()).collect();
    match model.legend {
        Some(LegendSettings { at: None, row: false, place: Place::Right, .. }) if !names.is_empty() => size_with(model, around, &names, false).0 + 8.0,
        _ => 0.0,
    }
}

/// The height that the plot has to leave under it: for a row in its place there.
pub(crate) fn below(model: &SequenceChartModel) -> f64 {
    match model.legend {
        Some(LegendSettings { at: None, place: Place::Bottom, .. }) => ROW_H + 4.0,
        _ => 0.0,
    }
}

/// Draws the legend, if the chart has one, around `plot`. `on_left`: the bars run leftwards, so "beside" is left.
pub(crate) fn draw(
    model: &SequenceChartModel,
    entries: &[LegendEntry],
    plot: RectPtBaseline,
    on_left: bool,
    keys: &mut Vec<CompiledShape>,
    names: &mut Vec<CompiledShape>,
) -> Option<RectPtBaseline> {
    draw_with(model, &Around::default(), entries, plot, on_left, keys, names)
}

/// The same with more around it. In its place inside, the legend of a map begins at the upper left of `plot`.
pub(crate) fn draw_with(
    model: &SequenceChartModel,
    around: &Around,
    entries: &[LegendEntry],
    plot: RectPtBaseline,
    on_left: bool,
    keys: &mut Vec<CompiledShape>,
    names: &mut Vec<CompiledShape>,
) -> Option<RectPtBaseline> {
    let set = model.legend.filter(|_| !entries.is_empty())?;
    let (frame, cid) = (model.bounds_pt, &model.chart_id);
    let listed: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    let (key_w, key_h, name_x) = key_of(model);
    let (width, height) = size_with(model, around, &listed, set.row);
    let (right, bottom) = (frame.left + frame.width - width, frame.top + frame.height - height);
    // In a corner of the plot where the numbers leave room: at its foot when they rise from the left or hang.
    let at_foot = model.kind == SequenceChartKind::Line || model.value_axis.reversed;
    let (left, top) = match (set.at, set.place) {
        (Some((x, y)), _) => (frame.left + x * frame.width, frame.top + y * frame.height),
        (None, Place::Right) => (if on_left { frame.left + 4.0 } else { right - 4.0 }, plot.top),
        (None, Place::Inside) if model.kind == SequenceChartKind::Map => (plot.left, plot.top),
        (None, Place::Inside) => (plot.left + 18.0, if at_foot { plot.top + plot.height - height - 10.0 } else { plot.top + 2.0 }),
        // The middle of the line that the heading is written on.
        // The title of a map is long, so its legend has a line of its own.
        (None, Place::Top) if model.kind == SequenceChartKind::Map => (frame.left + 8.0, plot.top - ROW_H - 4.0),
        (None, Place::Top) => (plot.left + plot.width - width, frame.top + 9.0),
        (None, Place::Bottom) => (plot.left + (plot.width - width) / 2.0, bottom - 2.0),
    };
    let (left, top) = (left.min(right).max(frame.left), top.min(bottom).max(frame.top));
    let line = if set.row { ROW_H } else { (height - around.head_h() - around.foot.1) / entries.len() as f64 };
    // A row that is wider than the chart shortens every name alike.
    let squeeze = if set.row { (width + GAP - around.head_w()) / listed.iter().map(|n| item_w(n, name_x)).sum::<f64>() } else { 1.0 };
    let (mut x, mut y) = (left, top);
    if !around.head.is_empty() {
        let high = if set.row { ROW_H } else { around.head_h() - 3.0 };
        let rect = RectPtBaseline { left, top, width: if set.row { around.head_w() - GAP } else { width }, height: high };
        names.push(make_text_shape(format!("{cid}_legend_head"), "chart_legend_head", rect, around.head.into(), model.style().ink, FONT_PT, true, 1, None, None));
        if set.row {
            x += around.head_w();
        } else {
            y += around.head_h();
        }
    }
    for entry in entries {
        let mid = y + line / 2.0;
        let key = CompiledShape {
            cc_shape_id: format!("{cid}_legend_key_{}", entry.part),
            role: "chart_legend_key".into(),
            series_idx: Some(entry.part),
            ..Default::default()
        };
        keys.push(if entry.is_line {
            CompiledShape {
                kind: CompiledShapeKind::Line,
                bounds_pt: RectPtBaseline { left: x, top: mid, width: 10.0, height: 1.0 },
                line_endpoints: Some((x, mid, x + 10.0, mid)),
                line_rgb: Some(entry.rgb),
                line_weight_pt: 2.25,
                ..key
            }
        } else {
            CompiledShape { bounds_pt: RectPtBaseline { left: x + 2.0, top: mid - key_h / 2.0, width: key_w, height: key_h }, fill_rgb: Some(entry.rgb), ..key }
        });
        let own = if set.row { item_w(&entry.name, name_x) * squeeze - GAP } else { width };
        let rect = RectPtBaseline { left: x + name_x, top: y, width: (own - name_x).max(1.0), height: line };
        let text = fit_text(&entry.name, rect.width - 4.0, FONT_PT);
        // A name that fits to the letter keeps all of its letters.
        let text = if set.row && squeeze >= 1.0 { entry.name.clone() } else { text };
        let id = format!("{cid}_legend_name_{}", entry.part);
        let rgb = model.name_rgb(entry.part, model.style().ink);
        names.push(make_text_shape(id, "chart_legend_name", rect, text, rgb, FONT_PT, false, 1, Some(entry.part), None));
        if set.row {
            x += own + GAP;
        } else {
            y += line;
        }
    }
    Some(RectPtBaseline { left, top, width, height })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::axes::tests::{chart, draw};
    use crate::sequence::tests::ALL_KINDS;
    use crate::sequence::{CompiledSequenceChart, CompiledShape, SequenceChartKind};
    use cc_ooxml::persistence::RectPtBaseline;
    use SequenceChartKind::*;

    fn has_legend(kind: SequenceChartKind) -> bool {
        !(kind.is_clinical() || kind == Gantt)
    }

    fn all(c: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes)
    }

    #[test]
    fn after_a_flip_the_legend_lies_on_nothing() {
        let (mut columns, data) = chart(StackedColumn);
        columns.value_axis.far_side = true;
        set(&mut columns, true).unwrap();
        let frame = columns.bounds_pt;
        let is_covered = |m: &SequenceChartModel| {
            let drawn = draw(m, &data);
            drawn.legend.is_some_and(|at| lies_on(&drawn, at))
        };
        let mut covered = 0;
        for spot in 0..100 {
            let mut model = columns.clone();
            drop_at(&mut model, &data, frame.left + f64::from(spot % 10) * frame.width / 10.0, frame.top + f64::from(spot / 10) * frame.height / 10.0);
            model.kind = model.kind.flip();
            covered += usize::from(is_covered(&model));
            settle(&mut model, &data);
            assert!(!is_covered(&model), "{spot}");
        }
        assert!(covered > 0, "a flip did put it on something");
    }

    /// The names in the legend from top to bottom.
    fn shown(c: &CompiledSequenceChart) -> Vec<(usize, String)> {
        let mut names: Vec<&CompiledShape> = all(c).filter(|s| s.role == "chart_legend_name").collect();
        names.sort_by(|a, b| a.bounds_pt.top.total_cmp(&b.bounds_pt.top));
        names.iter().map(|s| (part_of(&s.cc_shape_id).unwrap(), s.text.clone().unwrap())).collect()
    }

    #[test]
    fn a_legend_names_every_part_in_the_order_and_color_of_the_chart() {
        for kind in ALL_KINDS {
            let (mut model, data) = chart(kind);
            if !has_legend(kind) {
                assert_eq!(set(&mut model, true), Err(NO_LEGEND), "{kind:?}");
                continue;
            }
            let without = draw(&model, &data);
            let before = model.clone();
            set(&mut model, true).unwrap();
            let c = draw(&model, &data);
            let entries = entries(&model, &data);
            assert_eq!(shown(&c), entries.iter().map(|e| (e.part, e.name.clone())).collect::<Vec<_>>(), "{kind:?}");
            assert!(!entries.is_empty() || kind == Scatter || kind == Bubble, "{kind:?}");
            for entry in &entries {
                let key = all(&c).find(|s| s.cc_shape_id == format!("c_legend_key_{}", entry.part)).unwrap_or_else(|| panic!("{kind:?}: no key"));
                assert_eq!(key.fill_rgb.or(key.line_rgb), Some(entry.rgb), "{kind:?} {}", entry.name);
                // The same color as on the chart.
                let drawn = all(&c).filter(|s| s.series_idx == Some(entry.part) && s.role.starts_with("chart_fb"));
                // The colors of a map are no rows of its sheet.
                let on_map = kind == Map && all(&c).any(|s| s.role == "chart_fb_area" && s.fill_rgb == Some(entry.rgb));
                assert!(drawn.filter_map(|s| s.fill_rgb.or(s.line_rgb)).any(|rgb| rgb == entry.rgb) || on_map || kind == Waterfall || kind == WaterfallBar, "{kind:?}: {} is drawn in another color", entry.name);
            }
            assert!(all(&c).all(|s| !matches!(&*s.role, "chart_series_label" | "chart_series_name" | "chart_series_key" | "chart_group_key")), "{kind:?}: a name stands twice");
            assert!(!lies_on(&c, c.legend.unwrap()), "{kind:?}");
            let frame = model.bounds_pt;
            for s in all(&c).filter(|s| s.role.starts_with("chart_legend")) {
                let b = s.bounds_pt;
                assert!(b.left >= frame.left && b.top >= frame.top && b.left + b.width <= frame.left + frame.width + 0.01 && b.top + b.height <= frame.top + frame.height + 0.01, "{kind:?}: {b:?}");
                for other in all(&c).filter(|o| o.rings.is_empty() && !o.role.starts_with("chart_legend") && o.role != "chart_title" && o.role != "chart_leader") {
                    let a = other.bounds_pt;
                    let is_apart = a.left + a.width <= b.left + 0.01 || b.left + b.width <= a.left + 0.01 || a.top + a.height <= b.top + 0.01 || b.top + b.height <= a.top + 0.01;
                    assert!(is_apart, "{kind:?}: {} covers {}", s.cc_shape_id, other.cc_shape_id);
                }
            }
            set(&mut model, false).unwrap();
            assert_eq!(model, before, "{kind:?}");
            assert_eq!(draw(&model, &data), without, "{kind:?}");
        }
    }

    #[test]
    fn a_legend_follows_the_chart_after_moving_sorting_and_recoloring() {
        let (mut model, mut data) = chart(ClusteredColumn);
        set(&mut model, true).unwrap();
        let first: Vec<(usize, String)> = shown(&draw(&model, &data));
        data.series.swap(0, 1);
        let moved = shown(&draw(&model, &data));
        assert_eq!(moved[0].1, first[1].1);
        model.series_order = vec![1, 0, 2];
        data.series.swap(0, 1);
        let sorted = shown(&draw(&model, &data));
        assert_eq!((&sorted[0].1, &sorted[1].1), (&first[1].1, &first[0].1));
        model.set_part_color(0, 0x123456);
        assert_eq!(entries(&model, &data).iter().find(|e| e.part == 0).unwrap().rgb, 0x123456);
        // A stack is read from the top.
        let (mut stacked, data) = chart(StackedColumn);
        set(&mut stacked, true).unwrap();
        assert_eq!(entries(&stacked, &data).iter().map(|e| e.part).collect::<Vec<_>>(), (0..data.series.len()).rev().collect::<Vec<_>>());
    }

    #[test]
    fn a_legend_stays_where_it_is_dropped_and_leaves_the_plot_its_room() {
        let (mut model, data) = chart(StackedColumn);
        set(&mut model, true).unwrap();
        let beside = draw(&model, &data);
        move_to(&mut model, &data, 80.0, 130.0);
        let moved = draw(&model, &data);
        let at = moved.legend.unwrap();
        assert!((at.left - 80.0).abs() < 0.01 && (at.top - 130.0).abs() < 0.01, "{at:?}");
        assert!(moved.plot_rect_pt.width > beside.plot_rect_pt.width, "a legend that was moved away leaves no hole");
        move_to(&mut model, &data, 10_000.0, -10_000.0);
        let (b, frame) = (draw(&model, &data).legend.unwrap(), model.bounds_pt);
        assert!((b.left + b.width - frame.left - frame.width).abs() < 0.01 && (b.top - frame.top).abs() < 0.01, "{b:?}");
        let loaded: SequenceChartModel = serde_json::from_str(&serde_json::to_string(&model).unwrap()).unwrap();
        assert_eq!(loaded, model);
    }

    fn names(c: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        all(c).filter(|s| s.role == "chart_legend_name")
    }

    #[test]
    fn a_legend_has_places_beside_in_over_and_under_the_plot() {
        for kind in ALL_KINDS.into_iter().filter(|k| has_legend(*k)) {
            let (mut model, data) = chart(kind);
            set(&mut model, true).unwrap();
            let count = entries(&model, &data).len();
            if count == 0 {
                continue;
            }
            let places = places(&model, &data);
            let ids: Vec<&str> = places.iter().map(|(p, _)| p.id()).collect();
            assert_eq!(ids, if kind.is_pie() { vec!["right", "top", "bottom"] } else { vec!["right", "inside", "top", "bottom"] }, "{kind:?}");
            let frame = model.bounds_pt;
            for (place, rect) in places {
                set_place(&mut model, place);
                let c = draw(&model, &data);
                assert_eq!(c.legend, Some(rect), "{kind:?} {}", place.id());
                assert_eq!(Place::from_id(place.id()), Some(place));
                let tops: std::collections::BTreeSet<u64> = names(&c).map(|s| s.bounds_pt.top.to_bits()).collect();
                assert_eq!(tops.len(), if place.is_row() { 1 } else { count }, "{kind:?} {}", place.id());
                assert!(rect.left >= frame.left && rect.top >= frame.top && rect.left + rect.width <= frame.left + frame.width + 0.01 && rect.top + rect.height <= frame.top + frame.height + 0.01, "{kind:?}: {rect:?}");
                // Inside lies in the plot, where it may meet a bar; the other places are free.
                assert!(place == Place::Inside || !lies_on(&c, rect), "{kind:?} {}: {rect:?}", place.id());
            }
        }
    }

    #[test]
    fn a_legend_is_a_row_or_a_column() {
        let (mut model, data) = chart(ClusteredColumn);
        set(&mut model, true).unwrap();
        set_row(&mut model, true);
        assert_eq!(model.legend, Some(LegendSettings { at: None, row: true, place: Place::Bottom, reversed: false }));
        set_row(&mut model, false);
        assert_eq!(model.legend, Some(LegendSettings::default()));
        move_to(&mut model, &data, 80.0, 130.0);
        set_row(&mut model, true);
        let l = model.legend.unwrap();
        assert!(l.at.is_some() && l.row, "a legend that was dropped somewhere stays there");
        let at = draw(&model, &data).legend.unwrap();
        assert!((at.left - 80.0).abs() < 0.01 && at.height < 20.0, "{at:?}");
    }

    #[test]
    fn a_legend_dropped_on_something_goes_to_the_nearest_place() {
        let (mut model, data) = chart(ClusteredColumn);
        set(&mut model, true).unwrap();
        let c = draw(&model, &data);
        let bar = all(&c).find(|s| s.role == "chart_fb_bar").unwrap().bounds_pt;
        assert!(lies_on(&c, bar));
        drop_at(&mut model, &data, bar.left, bar.top + bar.height / 2.0);
        assert_eq!(model.legend.unwrap().at, None, "not left on a bar");
        let dropped = draw(&model, &data);
        assert!(!lies_on(&dropped, dropped.legend.unwrap()));
        // On the line of the heading, past its words, there is room.
        let frame = model.bounds_pt;
        drop_at(&mut model, &data, frame.left + frame.width - 60.0, frame.top + 2.0);
        assert!(model.legend.unwrap().at.is_some());
        assert!(lies_on(&dropped, RectPtBaseline { left: frame.left + 10.0, top: frame.top + 8.0, width: 20.0, height: 10.0 }), "the title");
    }
}
