//! Scatter and bubble: two value axes, quadrants, a trendline, a key for the bubble sizes, and labels that keep clear of each other.

use crate::axes::{self, AxisMap, AxisSettings};
use crate::decorations::{bounds_of, freeform, DecorationHandle, DASH};
use crate::legend::{self, LegendEntry};
use crate::labels::{place_point_labels, PointLabel, LABEL_PAD};
use crate::sequence::{
    attach_label, fit_text, free_chart, make_text_shape, nice_ticks, text_width, title_shape, ChartOption, CompiledSequenceChart,
    CompiledShape, CompiledShapeKind, LabelContentMode, SequenceChartKind, SequenceChartModel, SequenceData,
};
use cc_core::decimals::swap_dot_comma;
use cc_core::math::{format_metric, FormatMetricOptions};
use cc_datasheet::EvalValue;
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quadrants {
    #[default]
    Off,
    Lines,
    Shaded,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trend {
    #[default]
    Off,
    Linear,
    Exponential,
    Power,
    Logarithmic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScatterSettings {
    pub log_x: bool,
    pub log_y: bool,
    pub invert_x: bool,
    pub invert_y: bool,
    pub quadrants: Quadrants,
    /// Where the quadrants meet, in values of the two axes; the middle of the plot when it was never moved.
    pub split: Option<(f64, f64)>,
    pub trend: Trend,
    pub show_r2: bool,
    pub show_size_key: bool,
}

impl Default for ScatterSettings {
    fn default() -> Self {
        Self {
            log_x: false,
            log_y: false,
            invert_x: false,
            invert_y: false,
            quadrants: Quadrants::Off,
            split: None,
            trend: Trend::Off,
            show_r2: false,
            show_size_key: true,
        }
    }
}

const FONT_PT: f64 = 9.0;
const SMALL_PT: f64 = 8.0;
const SMALL_H: f64 = 12.0;
/// Radius of a point, and of a bubble whose size is missing.
const POINT_R: f64 = 4.0;
const MAX_BUBBLE_R: f64 = 24.0;
/// Room for the names of the groups and the key to the sizes.
const KEY_W: f64 = 84.0;

/// One value axis: where a value sits on the slide, and back.
struct Axis {
    min: f64,
    max: f64,
    log: bool,
    ticks: Vec<f64>,
    /// Slide position of `min` and the way from there to `max`.
    start: f64,
    len: f64,
    /// Something was set by hand, and did not hold the numbers when `grown`.
    is_set: bool,
    grown: bool,
    /// What the automatic scale is made for.
    numbers: (f64, f64),
    /// The lowest and the highest number.
    need: (f64, f64),
    /// What one of the numbers written on the axis stands for.
    unit: f64,
}

impl Axis {
    fn new(values: &[f64], set: &AxisSettings, unit: f64, log: bool, invert: bool, from: f64, to: f64) -> Self {
        let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let (lo, hi) = match values.is_empty() {
            true if log => (1.0, 10.0),
            true => (0.0, 10.0),
            false => (lo, hi),
        };
        // From zero when that costs less than half of the axis.
        let numbers = (if lo > 0.0 && lo <= hi - lo { 0.0 } else { lo }, hi);
        let (mut min, mut max, mut ticks) = if log { log_ticks(lo, hi) } else { nice_ticks(numbers.0, hi, 5) };
        let mut grown = false;
        if set.has_scale() {
            if log {
                // Only the ends can be set here; one that cuts off a point grows to the automatic one.
                let low = set.min.filter(|m| *m > 0.0 && *m <= lo);
                let high = set.max.filter(|m| m.is_finite() && *m >= hi);
                grown = set.min.is_some() && low.is_none() || set.max.is_some() && high.is_none();
                (min, max) = (low.unwrap_or(min), high.unwrap_or(max));
                ticks = log_ticks(min, max).2;
                ticks.retain(|t| *t >= min * (1.0 - 1e-9) && *t <= max * (1.0 + 1e-9));
                if ticks.len() < 2 {
                    ticks = vec![min, max];
                }
            } else {
                let fitted = axes::fit(set, &axes::Numbers { start: numbers.0, end: hi, need_low: lo, need_high: hi });
                (min, max, ticks, grown) = (fitted.min, fitted.max, fitted.ticks, fitted.grown);
            }
        }
        let numbers = if log { (min, max) } else { numbers };
        let (start, end) = if invert { (to, from) } else { (from, to) };
        Self { min, max, log, ticks, start, len: end - start, is_set: set.has_scale(), grown, numbers, need: (lo, hi), unit }
    }

    /// 0 at `min` and 1 at `max`. A log axis has no place for zero and below.
    fn share(&self, v: f64) -> f64 {
        if self.log { (v / self.min).ln() / (self.max / self.min).ln() } else { (v - self.min) / (self.max - self.min) }
    }

    fn pos(&self, v: f64) -> f64 {
        let share = self.share(v);
        self.start + self.len * if share.is_nan() { 0.5 } else { share.clamp(0.0, 1.0) }
    }

    fn value(&self, pos: f64) -> f64 {
        let share = ((pos - self.start) / self.len).clamp(0.0, 1.0);
        if self.log { self.min * (self.max / self.min).powf(share) } else { self.min + share * (self.max - self.min) }
    }

    fn map(&self, axis: axes::Axis, at: f64, decimal_comma: bool) -> AxisMap {
        AxisMap {
            axis,
            min: self.min,
            max: self.max,
            ticks: self.ticks.clone(),
            brk: None,
            log: self.log,
            upright: axis == axes::Axis::Value,
            from: self.start,
            to: self.start + self.len,
            at,
            grown: self.grown,
            numbers: self.numbers,
            need: self.need,
            texts: self.ticks.iter().map(|t| self.tick_text(*t, decimal_comma)).collect(),
        }
    }

    fn tick_text(&self, v: f64, decimal_comma: bool) -> String {
        if (self.is_set || self.unit != 1.0) && !self.log {
            let ticks: Vec<f64> = self.ticks.iter().map(|t| t / self.unit).collect();
            return axes::tick_text(v / self.unit, &ticks, decimal_comma);
        }
        let v = v / self.unit;
        let step = if self.log { v } else { self.ticks.get(1).map_or(1.0, |t| t - self.ticks[0]) };
        let decimals = (-step.log10().floor()).clamp(0.0, 6.0) as i32;
        let options = FormatMetricOptions { prefix: None, suffix: None, decimals: Some(decimals), show_sign: Some(false), decimal_comma };
        format_metric(Some(v), &options)
    }
}

/// The largest of 1, 2, 5, 10, 20, 50 and so on that is not above `v`.
fn round_down(v: f64) -> f64 {
    let power = 10f64.powf(v.log10().floor());
    // A hair of slack, so that 5 stays 5.
    [5.0, 2.0, 1.0].map(|m| m * power).into_iter().find(|c| *c <= v * (1.0 + 1e-9)).unwrap_or(power)
}

fn log_ticks(lo: f64, hi: f64) -> (f64, f64, Vec<f64>) {
    if !lo.is_finite() || !hi.is_finite() || hi <= 0.0 {
        return (1.0, 10.0, vec![1.0, 10.0]);
    }
    let lo = lo.max(1e-300);
    let mut ticks = vec![round_down(lo)];
    for _ in 0..64 {
        let prev = ticks[ticks.len() - 1];
        if prev >= hi * (1.0 - 1e-9) && ticks.len() >= 2 {
            break;
        }
        let next = round_down(prev * 2.5);
        if !next.is_finite() || next <= prev {
            break;
        }
        ticks.push(next);
    }
    let (min, max) = (ticks[0], ticks[ticks.len() - 1]);
    if max / min > 1000.0 {
        ticks.retain(|t| (t.log10() - t.log10().round()).abs() < 1e-9);
    }
    (min, max, ticks)
}

struct Point {
    row: usize,
    name: String,
    x: f64,
    y: f64,
    size: Option<f64>,
    group: usize,
    /// Center and radius on the slide.
    at: (f64, f64),
    r: f64,
}

struct Layout {
    plot: RectPtBaseline,
    x: Axis,
    y: Axis,
    points: Vec<Point>,
    groups: Vec<String>,
    max_size: f64,
    max_r: f64,
}

/// The names of the groups, in the order their colors and series numbers follow.
pub(crate) fn groups(model: &SequenceChartModel, data: &SequenceData) -> Vec<String> {
    layout(model, data).groups
}

fn group_name(name: &str) -> &str {
    if name.is_empty() { "No group" } else { name }
}

fn layout(model: &SequenceChartModel, data: &SequenceData) -> Layout {
    let set = &model.scatter;
    let is_bubble = model.kind == SequenceChartKind::Bubble;
    let mut groups: Vec<String> = Vec::new();
    let mut points: Vec<Point> = Vec::new();
    for (row, cells) in data.rows.iter().skip(1).enumerate() {
        let number = |c: usize| match cells.get(c) {
            Some(EvalValue::Number(v)) if v.is_finite() => Some(*v),
            _ => None,
        };
        let text = |c: usize| cells.get(c).map(|v| v.display_string(None).trim().to_string()).unwrap_or_default();
        let (Some(x), Some(y)) = (number(1), number(2)) else { continue };
        if (set.log_x && x <= 0.0) || (set.log_y && y <= 0.0) {
            continue;
        }
        let name = text(if is_bubble { 4 } else { 3 });
        let group = groups.iter().position(|g| *g == name).unwrap_or_else(|| {
            groups.push(name);
            groups.len() - 1
        });
        let size = if is_bubble { number(3).filter(|s| *s > 0.0) } else { None };
        points.push(Point { row, name: text(0), x, y, size, group, at: (0.0, 0.0), r: POINT_R });
    }

    let frame = model.bounds_pt;
    let max_size = points.iter().filter_map(|p| p.size).fold(0.0, f64::max);
    // A legend names the groups; the key to the sizes stays.
    let has_key = (model.legend.is_none() && groups.len() > 1) || (set.show_size_key && max_size > 0.0);
    let legend_room = legend::room(model, groups.iter().map(|g| group_name(g)));
    let ys: Vec<f64> = points.iter().map(|p| p.y).collect();
    let xs: Vec<f64> = points.iter().map(|p| p.x).collect();
    let (top, height) = (frame.top + 46.0, (frame.height - 82.0).max(60.0));
    // The width of the numbers on the axis does not depend on where it is.
    let unit = model.unit();
    let y = Axis::new(&ys, &model.value_axis, unit, set.log_y, set.invert_y, 0.0, 1.0);
    let numbers_w = match model.value_axis.labels {
        Some(false) => 10.0,
        _ => y.ticks.iter().map(|t| text_width(&y.tick_text(*t, model.decimal_comma), SMALL_PT)).fold(0.0, f64::max) + 16.0,
    };
    let (up, along) = (&model.value_axis, &model.category_axis);
    let (y_labels, x_labels) = (up.labels != Some(false), along.labels != Some(false));
    // Numbers of an axis on the far side need their room there.
    let beyond = if up.far_side && y_labels { numbers_w - 10.0 } else { 0.0 };
    let above = if along.far_side && x_labels { SMALL_H + 2.0 } else { 0.0 };
    let width = (frame.width - numbers_w - if has_key { KEY_W } else { 14.0 } - legend_room).max(60.0);
    let plot = RectPtBaseline { left: frame.left + numbers_w - beyond, top: top + above, width, height: height - above };
    let height = plot.height - legend::below(model);
    let taken = model.taken_plot();
    let plot = taken.unwrap_or(RectPtBaseline { height, ..plot });
    let (top, width, height) = (plot.top, plot.width, plot.height);

    // All bubbles together cover about a sixth of the plot, however many there are.
    let sum: f64 = points.iter().filter_map(|p| p.size).map(|s| s / max_size).sum();
    let max_r = if sum > 0.0 {
        let wanted = (width * height * 0.16 / (std::f64::consts::PI * sum)).sqrt();
        wanted.min(width.min(height) * 0.1).clamp(5.0, MAX_BUBBLE_R)
    } else {
        POINT_R
    };
    // A converted chart had the ends of its axes at the edges of its plot.
    let inset = if taken.is_some() { 0.0 } else { max_r.max(POINT_R) + 2.0 };
    // Numbers over the plot keep the points off them.
    let y_inside = if up.labels_across && y_labels { numbers_w - 8.0 } else { 0.0 };
    let x_inside = if along.labels_across && x_labels { SMALL_H + 2.0 } else { 0.0 };
    let near = |is_far: bool, room: f64| if is_far { (0.0, room) } else { (room, 0.0) };
    let ((from_left, from_right), (from_bottom, from_top)) = (near(up.far_side, y_inside), near(along.far_side, x_inside));
    let x = Axis::new(&xs, along, unit, set.log_x, set.invert_x, plot.left + inset + from_left, plot.left + width - inset - from_right);
    let y = Axis::new(&ys, up, unit, set.log_y, set.invert_y, top + height - inset - from_bottom, top + inset + from_top);
    for p in &mut points {
        p.at = (x.pos(p.x), y.pos(p.y));
        p.r = p.size.map_or(POINT_R, |s| max_r * (s / max_size).sqrt());
    }
    Layout { plot, x, y, points, groups, max_size, max_r }
}

/// `(a, b, r2)` of the trendline. The curves are fitted where they are straight lines, the way spreadsheets do it.
pub fn fit(trend: Trend, points: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let (ln_x, ln_y) = match trend {
        Trend::Off => return None,
        Trend::Linear => (false, false),
        Trend::Exponential => (false, true),
        Trend::Power => (true, true),
        Trend::Logarithmic => (true, false),
    };
    let straight: Vec<(f64, f64)> = points
        .iter()
        .map(|&(x, y)| (if ln_x { x.ln() } else { x }, if ln_y { y.ln() } else { y }))
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    let n = straight.len() as f64;
    let (mx, my) = (straight.iter().map(|p| p.0).sum::<f64>() / n, straight.iter().map(|p| p.1).sum::<f64>() / n);
    let sum = |f: &dyn Fn(f64, f64) -> f64| straight.iter().map(|p| f(p.0 - mx, p.1 - my)).sum::<f64>();
    let (sxx, sxy, syy) = (sum(&|x, _| x * x), sum(&|x, y| x * y), sum(&|_, y| y * y));
    if straight.len() < 2 || sxx <= 1e-12 * mx.abs().max(1.0).powi(2) {
        return None;
    }
    let (b, r2) = (sxy / sxx, if syy > 0.0 { sxy * sxy / (sxx * syy) } else { 1.0 });
    let a = my - b * mx;
    Some((if ln_y { a.exp() } else { a }, b, r2))
}

/// The trendline over the points it was made from, cut off where it leaves the plot.
fn trend_points(chart: &Layout, trend: Trend) -> Option<(Vec<(f64, f64)>, f64)> {
    let values: Vec<(f64, f64)> = chart.points.iter().map(|p| (p.x, p.y)).collect();
    let (a, b, r2) = fit(trend, &values)?;
    let left = chart.points.iter().map(|p| p.at.0).fold(f64::INFINITY, f64::min);
    let right = chart.points.iter().map(|p| p.at.0).fold(f64::NEG_INFINITY, f64::max);
    let line: Vec<(f64, f64)> = (0..=64)
        .filter_map(|i| {
            let px = left + (right - left) * i as f64 / 64.0;
            let x = chart.x.value(px);
            let y = match trend {
                Trend::Exponential => a * (b * x).exp(),
                Trend::Power => a * x.powf(b),
                Trend::Logarithmic => a + b * x.ln(),
                _ => a + b * x,
            };
            (-1e-9..=1.0 + 1e-9).contains(&chart.y.share(y)).then(|| (px, chart.y.pos(y)))
        })
        .collect();
    (line.len() > 1).then_some((line, r2))
}

fn line(id: String, role: &str, from: (f64, f64), to: (f64, f64), rgb: u32, dash_style: Option<i32>) -> CompiledShape {
    CompiledShape {
        cc_shape_id: id,
        role: role.into(),
        kind: CompiledShapeKind::Line,
        bounds_pt: bounds_of(&[from, to]),
        line_endpoints: Some((from.0, from.1, to.0, to.1)),
        line_rgb: Some(rgb),
        line_weight_pt: 0.75,
        dash_style,
        ..Default::default()
    }
}

/// The points of a line, close enough together for the labels to see it.
fn dots(from: (f64, f64), to: (f64, f64)) -> impl Iterator<Item = RectPtBaseline> {
    let n = ((to.0 - from.0).hypot(to.1 - from.1) / 8.0).ceil().max(1.0);
    (0..=n as usize).map(move |i| i as f64 / n).map(move |t| RectPtBaseline {
        left: from.0 + (to.0 - from.0) * t,
        top: from.1 + (to.1 - from.1) * t,
        width: 0.0,
        height: 0.0,
    })
}

fn circle(model: &SequenceChartModel, id: String, role: &str, at: (f64, f64), r: f64, rgb: Option<u32>, group: Option<usize>) -> CompiledShape {
    CompiledShape {
        cc_shape_id: id,
        role: role.into(),
        kind: CompiledShapeKind::Oval,
        bounds_pt: RectPtBaseline { left: at.0 - r, top: at.1 - r, width: 2.0 * r, height: 2.0 * r },
        fill_rgb: rgb,
        line_rgb: Some(if rgb.is_some() { model.ground() } else { model.style().soft }),
        line_weight_pt: 0.75,
        series_idx: group,
        ..Default::default()
    }
}

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    let chart = layout(model, data);
    let (cid, frame, plot, set) = (&model.chart_id, model.bounds_pt, chart.plot, &model.scatter);
    let (right, bottom, style) = (plot.left + plot.width, plot.top + plot.height, model.style());
    let mut under: Vec<CompiledShape> = Vec::new();
    let mut over = vec![title_shape(model)];
    let mut handles = Vec::new();
    let small = |id: String, role: &str, left: f64, top: f64, width: f64, text: String, rgb: u32, align: i32, group: Option<usize>| {
        let rect = RectPtBaseline { left, top, width, height: SMALL_H };
        make_text_shape(id, role, rect, text, rgb, SMALL_PT, false, align, group, None)
    };

    let mut dashed: Vec<RectPtBaseline> = Vec::new();
    if set.quadrants != Quadrants::Off {
        let (sx, sy) = set.split.map_or((plot.left + plot.width / 2.0, plot.top + plot.height / 2.0), |(x, y)| (chart.x.pos(x), chart.y.pos(y)));
        if set.quadrants == Quadrants::Shaded {
            // Upper left, upper right, lower left, lower right.
            for (i, &rgb) in style.areas[4..].iter().enumerate() {
                let (l, r) = if i % 2 == 0 { (plot.left, sx) } else { (sx, right) };
                let (t, b) = if i < 2 { (plot.top, sy) } else { (sy, bottom) };
                under.push(CompiledShape {
                    cc_shape_id: format!("{cid}_quad_{i}"),
                    role: "chart_quadrant".into(),
                    bounds_pt: RectPtBaseline { left: l, top: t, width: r - l, height: b - t },
                    fill_rgb: Some(rgb),
                    ..Default::default()
                });
            }
        }
        under.push(line(format!("{cid}_quad_v"), "chart_quadrant_line", (sx, plot.top), (sx, bottom), style.soft, Some(DASH)));
        under.push(line(format!("{cid}_quad_h"), "chart_quadrant_line", (plot.left, sy), (right, sy), style.soft, Some(DASH)));
        dashed.extend(dots((sx, plot.top), (sx, bottom)).chain(dots((plot.left, sy), (right, sy))));
        let bounds_pt = RectPtBaseline { left: sx - 7.0, top: sy - 7.0, width: 14.0, height: 14.0 };
        handles.push(DecorationHandle { deco_id: 0, handle: "quadrants".into(), bounds_pt, dot_x_pt: sx, dot_y_pt: sy });
    }

    let has_grid = set.quadrants == Quadrants::Off;
    let (up, along) = (&model.value_axis, &model.category_axis);
    // Where the two axes stand.
    let y_at = if up.far_side { right } else { plot.left };
    let x_at = if along.far_side { plot.top } else { bottom };
    let (y_out, x_out) = (if up.far_side { 4.0 } else { -4.0 }, if along.far_side { -4.0 } else { 4.0 });
    // Numbers over the plot, for the names of the points to keep off.
    let mut inside: Vec<RectPtBaseline> = Vec::new();
    for (i, &t) in chart.x.ticks.iter().enumerate() {
        let x = chart.x.pos(t);
        if along.gridlines.unwrap_or(has_grid) {
            under.push(line(format!("{cid}_gx_{i}"), "chart_gridline", (x, plot.top), (x, bottom), style.grid, None));
        }
        if along.marks == Some(true) {
            under.push(line(format!("{cid}_caxis_mark_{i}"), "chart_axis_mark", (x, x_at), (x, x_at + x_out), style.axis, None));
        }
        if along.labels == Some(false) {
            continue;
        }
        let text = chart.x.tick_text(t, model.decimal_comma);
        let w = text_width(&text, SMALL_PT) + 4.0;
        let top = match (along.far_side, along.labels_across) {
            (false, false) => x_at + 3.0,
            (false, true) => x_at - SMALL_H - 2.0,
            (true, false) => x_at - SMALL_H - 2.0,
            (true, true) => x_at + 2.0,
        };
        if along.labels_across {
            inside.push(RectPtBaseline { left: x - w / 2.0, top, width: w, height: SMALL_H });
        }
        over.push(small(format!("{cid}_tx_{i}"), "chart_axis_tick", x - w / 2.0, top, w, text, style.soft, 2, None));
    }
    // Wide enough for the widest of them, over the plot or past its far edge.
    let beside = if up.labels == Some(false) {
        0.0
    } else {
        chart.y.ticks.iter().map(|t| text_width(&chart.y.tick_text(*t, model.decimal_comma), SMALL_PT)).fold(0.0, f64::max) + 8.0
    };
    for (i, &t) in chart.y.ticks.iter().enumerate() {
        let y = chart.y.pos(t);
        if up.gridlines.unwrap_or(has_grid) {
            under.push(line(format!("{cid}_gy_{i}"), "chart_gridline", (plot.left, y), (right, y), style.grid, None));
        }
        if up.marks == Some(true) {
            under.push(line(format!("{cid}_vaxis_mark_{i}"), "chart_axis_mark", (y_at, y), (y_at + y_out, y), style.axis, None));
        }
        if up.labels == Some(false) {
            continue;
        }
        let text = chart.y.tick_text(t, model.decimal_comma);
        let (left, w, align) = match (up.far_side, up.labels_across) {
            (false, false) => (frame.left + 4.0, plot.left - frame.left - 8.0, 3),
            (false, true) => (y_at + 4.0, beside, 1),
            (true, false) => (y_at + 4.0, beside, 1),
            (true, true) => (y_at - beside - 4.0, beside, 3),
        };
        if up.labels_across {
            inside.push(RectPtBaseline { left, top: y - SMALL_H / 2.0, width: w, height: SMALL_H });
        }
        over.push(small(format!("{cid}_ty_{i}"), "chart_axis_tick", left, y - SMALL_H / 2.0, w, text, style.soft, align, None));
    }
    if along.line != Some(false) {
        under.push(line(format!("{cid}_ax"), "chart_axis_line", (plot.left, x_at), (right, x_at), style.axis, None));
    }
    if up.line != Some(false) {
        under.push(line(format!("{cid}_ay"), "chart_axis_line", (y_at, plot.top), (y_at, bottom), style.axis, None));
    }
    let head = |c: usize| data.categories.get(c).cloned().unwrap_or_default();
    // Typed words of a title stand before the head of its column in the sheet.
    let title_of = |set: &AxisSettings, c: usize| {
        let text = if set.title_text.is_empty() { head(c) } else { set.title_text.clone() };
        set.title.unwrap_or(!text.is_empty()).then(|| if text.is_empty() { axes::TITLE_PLACEHOLDER.into() } else { text })
    };
    if let Some(text) = title_of(along, 0) {
        over.push(small(format!("{cid}_nx"), "chart_axis_title", plot.left, bottom + 17.0, plot.width, fit_text(&text, plot.width, SMALL_PT), style.ink, 2, None));
    }
    if let Some(text) = title_of(up, 1) {
        let (left, w) = (frame.left + 8.0, frame.width - 16.0);
        let above = 16.0 + if along.far_side && along.labels != Some(false) { SMALL_H + 2.0 } else { 0.0 };
        over.push(small(format!("{cid}_ny"), "chart_axis_title", left, plot.top - above, w, fit_text(&text, w, SMALL_PT), style.ink, if up.far_side { 3 } else { 1 }, None));
    }

    let trend = trend_points(&chart, set.trend);
    if let Some((points, _)) = &trend {
        dashed.extend(points.windows(2).flat_map(|w| dots(w[0], w[1])));
        under.push(CompiledShape {
            line_rgb: Some(style.soft),
            line_weight_pt: 1.5,
            dash_style: Some(DASH),
            ..freeform(format!("{cid}_trend"), "chart_trend", points.clone(), None)
        });
    }

    // Large bubbles first, so small ones stay in sight on top of them.
    let mut order: Vec<&Point> = chart.points.iter().collect();
    order.sort_by(|a, b| b.r.total_cmp(&a.r));
    for p in &order {
        under.push(circle(model, format!("{cid}_fb_p{}", p.row), "chart_fb_point", p.at, p.r, Some(model.mark_rgb(p.group, Some(p.row))), Some(p.group)));
    }

    let text_of = |p: &Point| {
        let name = fit_text(&p.name, 110.0, FONT_PT);
        let value = p.size.map(|s| model.format_value(s)).unwrap_or_default();
        match model.label_content {
            LabelContentMode::None => String::new(),
            LabelContentMode::SeriesName => name,
            LabelContentMode::Both if !value.is_empty() && !name.is_empty() => format!("{name} ({value})"),
            LabelContentMode::Both => name + &value,
            LabelContentMode::Value | LabelContentMode::Percent => value,
        }
    };
    let named: Vec<(&Point, String)> = chart.points.iter().map(|p| (p, text_of(p))).filter(|(_, t)| !t.is_empty()).collect();
    let mut wanted: Vec<PointLabel> = named
        .iter()
        .map(|(p, text)| PointLabel { anchor: p.at, radius: p.r, width: text_width(text, FONT_PT) + 4.0, height: SMALL_H, priority: p.r })
        .collect();
    let r2 = trend.filter(|_| set.show_r2).and_then(|(points, r2)| {
        let number = format!("{r2:.2}");
        Some((*points.last()?, format!("R² = {}", if model.decimal_comma { swap_dot_comma(&number) } else { number })))
    });
    if let Some((end, text)) = &r2 {
        wanted.push(PointLabel { anchor: *end, radius: 0.0, width: text_width(text, FONT_PT) + 4.0, height: SMALL_H, priority: f64::INFINITY });
    }
    // Smaller by the space the solver adds, so that a label may sit right at the rim.
    let bubbles: Vec<RectPtBaseline> = chart
        .points
        .iter()
        .map(|p| (p.at, (p.r - LABEL_PAD - 0.1).max(0.0)))
        .map(|((x, y), r)| RectPtBaseline { left: x - r, top: y - r, width: 2.0 * r, height: 2.0 * r })
        .chain(inside)
        .collect();
    let placed = place_point_labels(&wanted, &bubbles, &dashed, plot);
    for ((p, text), spot) in named.into_iter().zip(&placed) {
        let id = format!("{cid}_lbl_p{}", p.row);
        let rect = attach_label(model, &id, *spot, p.at, p.r, &mut over);
        let rgb = model.lit_text(p.group, Some(p.row), false).unwrap_or(style.ink);
        over.push(make_text_shape(id, "chart_seg_label", rect, text, rgb, FONT_PT, false, 2, Some(p.group), Some(p.at)));
    }
    if let (Some((_, text)), Some(spot)) = (r2, placed.last()) {
        over.push(make_text_shape(format!("{cid}_trend_r2"), "chart_trend_label", *spot, text, style.soft, FONT_PT, true, 2, None, None));
    }

    // The key, right of the plot: groups first, sizes under them.
    let beyond = chart.plot.left - frame.left;
    // Past the numbers of an axis on the far side.
    let key_x = right + 10.0 + if up.far_side && up.labels != Some(false) {
        chart.y.ticks.iter().map(|t| text_width(&chart.y.tick_text(*t, model.decimal_comma), SMALL_PT)).fold(0.0, f64::max) + 16.0 - beyond
    } else {
        0.0
    };
    let legend_room = legend::room(model, chart.groups.iter().map(|g| group_name(g)));
    let key_w = frame.left + frame.width - legend_room - key_x - 4.0;
    let mut y = plot.top;
    if model.legend.is_none() && chart.groups.len() > 1 {
        // lean: more groups than fit down the side run out of the frame; about 20 fit the starting one.
        for (g, name) in chart.groups.iter().enumerate() {
            let name = group_name(name);
            under.push(circle(model, format!("{cid}_key_g{g}"), "chart_group_key", (key_x + 4.0, y + SMALL_H / 2.0), 4.0, Some(model.mark_rgb(g, None)), Some(g)));
            let text = fit_text(name, key_w - 12.0, SMALL_PT);
            over.push(small(format!("{cid}_key_n{g}"), "chart_series_name", key_x + 12.0, y, key_w - 12.0, text, model.name_rgb(g, style.ink), 1, Some(g)));
            y += SMALL_H + 2.0;
        }
        y += 8.0;
    }
    if set.show_size_key && chart.max_size > 0.0 {
        if !head(2).is_empty() {
            over.push(small(format!("{cid}_size_n"), "chart_axis_title", key_x, y, key_w, fit_text(&head(2), key_w, SMALL_PT), style.ink, 1, None));
            y += SMALL_H + 2.0;
        }
        let first = round_down(chart.max_size);
        let second = round_down(first / 2.5);
        for (i, size) in [first, second, round_down(second / 2.5)].into_iter().enumerate() {
            let r = chart.max_r * (size / chart.max_size).sqrt();
            let row_h = (2.0 * r + 2.0).max(SMALL_H);
            under.push(circle(model, format!("{cid}_size_k{i}"), "chart_size_key", (key_x + chart.max_r, y + row_h / 2.0), r, None, None));
            let left = key_x + 2.0 * chart.max_r + 4.0;
            let decimals = model.decimals.max((-(size / model.unit()).log10().floor()).clamp(0.0, 6.0) as u8);
            let shown = SequenceChartModel { decimals, ..model.clone() };
            let (w, text) = (frame.left + frame.width - legend_room - left - 2.0, shown.format_value(size));
            over.push(small(format!("{cid}_size_t{i}"), "chart_size_text", left, y + (row_h - SMALL_H) / 2.0, w, text, style.soft, 1, None));
            y += row_h;
        }
    }
    // One group without a name is nothing to list.
    let entries: Vec<LegendEntry> = chart
        .groups
        .iter()
        .enumerate()
        .filter(|(_, name)| chart.groups.len() > 1 || !name.is_empty())
        .map(|(g, name)| LegendEntry { part: g, name: group_name(name).into(), rgb: model.mark_rgb(g, None), is_line: false })
        .collect();
    let legend = legend::draw(model, &entries, plot, false, &mut under, &mut over);
    let comma = model.decimal_comma;
    let axes = vec![chart.y.map(axes::Axis::Value, y_at, comma), chart.x.map(axes::Axis::Category, x_at, comma)];
    CompiledSequenceChart { axes, legend, legend_entries: entries, ..free_chart(model, plot, over, under, handles) }
}

/// Moves the point where the quadrants meet. False when the handle is not one of a scatter.
pub fn drag(model: &mut SequenceChartModel, data: &SequenceData, handle: &str, x: f64, y: f64) -> bool {
    if handle != "quadrants" {
        return false;
    }
    let (chart, zoom) = (layout(&model.laid_out(), data), model.zoom());
    model.scatter.split = Some((chart.x.value(x / zoom), chart.y.value(y / zoom)));
    true
}

pub(crate) fn options(model: &SequenceChartModel) -> Vec<ChartOption> {
    let set = &model.scatter;
    let option = |id, tip, choices: &[&'static str], selected| ChartOption { id, tip, choices: choices.to_vec(), selected };
    let axis = |log: bool, invert: bool| log as usize + 2 * invert as usize;
    let mut all = vec![
        option("x_axis", "Horizontal axis", &["X axis", "X log", "X reversed", "X log, reversed"], axis(set.log_x, set.invert_x)),
        option("y_axis", "Vertical axis", &["Y axis", "Y log", "Y reversed", "Y log, reversed"], axis(set.log_y, set.invert_y)),
        option("quadrants", "Quadrants", &["No quadrants", "Quadrant lines", "Shaded quadrants"], set.quadrants as usize),
        option("trend", "Trendline", &["No trendline", "Linear", "Exponential", "Power", "Logarithmic"], set.trend as usize),
    ];
    if set.trend != Trend::Off {
        all.push(option("r2", "How well the trendline fits", &["No R²", "Show R²"], set.show_r2 as usize));
    }
    if model.kind == SequenceChartKind::Bubble {
        all.push(option("size_key", "Key to the bubble sizes", &["No size key", "Size key"], set.show_size_key as usize));
    }
    all
}

/// `choice` is one of [`options`].
pub(crate) fn set_option(model: &mut SequenceChartModel, id: &str, choice: usize) {
    let set = &mut model.scatter;
    match id {
        "x_axis" => (set.log_x, set.invert_x) = (choice % 2 == 1, choice >= 2),
        "y_axis" => (set.log_y, set.invert_y) = (choice % 2 == 1, choice >= 2),
        "quadrants" => {
            if let Some(quadrants) = [Quadrants::Off, Quadrants::Lines, Quadrants::Shaded].get(choice).copied() {
                set.quadrants = quadrants;
            }
        }
        "trend" => {
            if let Some(trend) = [Trend::Off, Trend::Linear, Trend::Exponential, Trend::Power, Trend::Logarithmic].get(choice).copied() {
                set.trend = trend;
            }
        }
        "r2" => set.show_r2 = choice == 1,
        _ => set.show_size_key = choice == 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, take_typed, typed_row, CompiledShape, SequenceChartKind};
    use cc_datasheet::Datasheet;
    use cc_ooxml::persistence::RectPtBaseline;

    const FRAME: RectPtBaseline = RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 };

    /// `name, x, y, size, group` for each row.
    fn bubbles(rows: &[(&str, &str, &str, &str, &str)]) -> (SequenceChartModel, SequenceData) {
        let mut ds = Datasheet::new("s", rows.len() + 1, 5);
        for (c, head) in ["Product", "Growth", "Margin", "Revenue", "Group"].iter().enumerate() {
            ds.set_cell(0, c, *head);
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in [row.0, row.1, row.2, row.3, row.4].iter().enumerate() {
                ds.set_cell(r + 1, c, *cell);
            }
        }
        (SequenceChartModel::new("c", SequenceChartKind::Bubble, FRAME), extract_series_from_datasheet(&ds))
    }

    fn all(c: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes)
    }

    fn find<'a>(c: &'a CompiledSequenceChart, id: &str) -> Option<&'a CompiledShape> {
        all(c).find(|s| s.cc_shape_id == id)
    }

    /// Center and radius of the bubble of a row.
    fn bubble(c: &CompiledSequenceChart, row: usize) -> (f64, f64, f64) {
        let b = find(c, &format!("c_fb_p{row}")).unwrap_or_else(|| panic!("no bubble {row}")).bounds_pt;
        (b.left + b.width / 2.0, b.top + b.height / 2.0, b.width / 2.0)
    }

    fn overlaps(a: RectPtBaseline, b: RectPtBaseline) -> bool {
        a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height
    }

    fn assert_near(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() < 1e-6, "{what}: {a} instead of {b}");
    }

    #[test]
    fn sixty_crowded_bubbles_get_labels_that_never_touch() {
        for layout in 0..20u64 {
            // Three dense clusters, the same on every run.
            let mut seed = 7 + layout * 1_000_003;
            let mut next = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 33) as f64 / (1u64 << 31) as f64
            };
            let rows: Vec<[String; 5]> = (0..60)
                .map(|i| {
                    let (cx, cy) = [(20.0, 30.0), (55.0, 60.0), (80.0, 25.0)][i % 3];
                    let (x, y, size) = (cx + next() * 22.0, cy + next() * 26.0, 5.0 + next() * 95.0);
                    [format!("Product {i}"), format!("{x:.2}"), format!("{y:.2}"), format!("{size:.1}"), ["A", "B", "C"][i % 3].into()]
                })
                .collect();
            let rows: Vec<_> = rows.iter().map(|r| (&*r[0], &*r[1], &*r[2], &*r[3], &*r[4])).collect();
            let (mut model, data) = bubbles(&rows);
            for frame in [FRAME, RectPtBaseline { left: 36.0, top: 96.0, width: 888.0, height: 400.0 }] {
                model.bounds_pt = frame;
                let c = compile_sequence_chart(&model, &data, None);
                let labels: Vec<&CompiledShape> = all(&c).filter(|s| s.role == "chart_seg_label").collect();
                assert_eq!(labels.len(), 60);
                for (i, a) in labels.iter().enumerate() {
                    for b in &labels[i + 1..] {
                        assert!(!overlaps(a.bounds_pt, b.bounds_pt), "{:?} touches {:?} in {frame:?}", a.text, b.text);
                    }
                    let row = a.cc_shape_id.strip_prefix("c_lbl_p").unwrap().parse().unwrap();
                    let ((x, y, r), l) = (bubble(&c, row), a.bounds_pt);
                    let gap = (x.clamp(l.left, l.left + l.width) - x).hypot(y.clamp(l.top, l.top + l.height) - y) - r;
                    assert!(gap < 9.0 || find(&c, &format!("{}_ldr", a.cc_shape_id)).is_some(), "{:?} is {gap:.0} pt away without a line", a.text);
                }
            }
        }
    }

    #[test]
    fn a_bubble_with_room_around_it_has_its_name_right_beside_it() {
        let rows = [("A", "10", "10", "200", ""), ("B", "50", "50", "90", ""), ("C", "90", "10", "55", ""), ("D", "10", "90", "20", ""), ("E", "90", "90", "2", "")];
        let (model, data) = bubbles(&rows);
        let c = compile_sequence_chart(&model, &data, None);
        for row in 0..rows.len() {
            let ((x, y, r), l) = (bubble(&c, row), find(&c, &format!("c_lbl_p{row}")).unwrap().bounds_pt);
            assert!(l.left - (x + r) < 5.0 && l.left > x + r && l.top < y && l.top + l.height > y, "row {row}: {l:?} for a bubble of {r:.1} at {x:.1}, {y:.1}");
            assert!(find(&c, &format!("c_lbl_p{row}_ldr")).is_none());
        }
    }

    #[test]
    fn labels_keep_off_the_dashed_lines_where_there_is_room() {
        let (mut model, data) = bubbles(&[
            ("Alpha", "4", "31", "200", "Core"), ("Bravo", "7", "24", "150", "Core"), ("Cedar", "11", "27", "90", "Core"), ("Delta", "14", "18", "55", "New"),
            ("Ember", "19", "21", "40", "New"), ("Fjord", "23", "12", "28", "New"), ("Grove", "9", "15", "70", "Core"), ("Haven", "27", "16", "14", "New"),
        ]);
        (model.scatter.quadrants, model.scatter.trend) = (Quadrants::Shaded, Trend::Linear);
        let c = compile_sequence_chart(&model, &data, None);
        let trend = &find(&c, "c_trend").unwrap().points;
        let on_trend: Vec<_> = trend.windows(2).flat_map(|w| (0..=200).map(|i| i as f64 / 200.0).map(|t| (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t))).collect();
        for l in all(&c).filter(|s| s.role == "chart_seg_label") {
            for id in ["c_quad_v", "c_quad_h"] {
                assert!(!overlaps(l.bounds_pt, find(&c, id).unwrap().bounds_pt), "{:?} is on {id}", l.text);
            }
            let b = l.bounds_pt;
            let crossed = on_trend.iter().any(|&(x, y)| x > b.left && x < b.left + b.width && y > b.top && y < b.top + b.height);
            assert!(!crossed, "{:?} is on the trendline", l.text);
        }
    }

    #[test]
    fn everything_stays_in_the_frame() {
        let (mut model, data) = bubbles(&[("A", "1", "1", "500", "x"), ("B", "99", "99", "500", "y"), ("C", "1", "99", "500", "z"), ("D", "99", "1", "3", "x")]);
        model.scatter.quadrants = Quadrants::Shaded;
        (model.scatter.trend, model.scatter.show_r2) = (Trend::Linear, true);
        for s in all(&compile_sequence_chart(&model, &data, None)) {
            let b = s.bounds_pt;
            let inside = b.left >= FRAME.left && b.top >= FRAME.top && b.left + b.width <= FRAME.left + FRAME.width && b.top + b.height <= FRAME.top + FRAME.height;
            assert!(inside, "{} at {b:?}", s.cc_shape_id);
        }
    }

    #[test]
    fn a_log_axis_gives_equal_factors_equal_room_and_an_inverted_one_runs_backwards() {
        let (mut model, data) = bubbles(&[("A", "1", "10", "5", ""), ("B", "10", "20", "5", ""), ("C", "100", "30", "5", "")]);
        let at = |m: &SequenceChartModel| [0, 1, 2].map(|r| bubble(&compile_sequence_chart(m, &data, None), r));
        let [a, b, c] = at(&model);
        assert_near((b.0 - a.0) / (c.0 - a.0), 9.0 / 99.0, "linear x");
        assert_near(a.1 - b.1, b.1 - c.1, "linear y goes up");
        assert!(a.1 > b.1);

        model.scatter.log_x = true;
        let [a, b, c] = at(&model);
        assert_near(b.0 - a.0, c.0 - b.0, "each step is a factor of ten");
        assert!(a.0 < b.0);

        (model.scatter.invert_x, model.scatter.invert_y) = (true, true);
        let [ia, ib, ic] = at(&model);
        assert!(ia.0 > ib.0 && ib.0 > ic.0 && ia.1 < ib.1, "both run backwards");
        assert_near(ia.0 - ib.0, ib.0 - ic.0, "still a log axis");
    }

    #[test]
    fn a_row_without_a_place_is_left_out_and_one_without_a_name_is_not() {
        let rows = [("A", "5", "10", "5", ""), ("No x", "", "20", "5", ""), ("", "10", "20", "5", ""), ("Zero", "0", "20", "5", ""), ("Text", "n/a", "3", "5", "")];
        let (mut model, data) = bubbles(&rows);
        let drawn = |m: &SequenceChartModel| -> Vec<String> {
            let c = compile_sequence_chart(m, &data, None);
            let ids = all(&c).filter(|s| s.role == "chart_fb_point").map(|s| s.cc_shape_id.clone());
            let mut ids: Vec<String> = ids.collect();
            ids.sort();
            ids
        };
        assert_eq!(drawn(&model), ["c_fb_p0", "c_fb_p2", "c_fb_p3"], "an empty cell is no zero");
        assert!(find(&compile_sequence_chart(&model, &data, None), "c_lbl_p2").is_none(), "nothing to write next to it");
        model.scatter.log_x = true;
        assert_eq!(drawn(&model), ["c_fb_p0", "c_fb_p2"], "a log axis has no zero");
        assert!(!compile_sequence_chart(&model, &SequenceData::default(), None).overlay_shapes.is_empty(), "an empty sheet still draws");
    }

    #[test]
    fn bubble_areas_follow_the_sizes_and_the_key_uses_the_same_scale() {
        let (mut model, data) = bubbles(&[("A", "1", "1", "400", ""), ("B", "5", "5", "100", ""), ("C", "9", "3", "50", "")]);
        let c = compile_sequence_chart(&model, &data, None);
        let area = |row| bubble(&c, row).2.powi(2);
        assert_near(area(0) / area(1), 4.0, "four times the size");
        assert_near(area(1) / area(2), 2.0, "twice the size");

        let keys: Vec<&CompiledShape> = all(&c).filter(|s| s.role == "chart_size_key").collect();
        assert!(keys.len() >= 2, "one size says nothing about the scale");
        for key in keys {
            let i = key.cc_shape_id.rsplit('k').next().unwrap();
            let value: f64 = find(&c, &format!("c_size_t{i}")).unwrap().text.clone().unwrap().replace(',', "").parse().unwrap();
            assert!(value <= 400.0);
            assert_near((key.bounds_pt.width / 2.0).powi(2) / value, area(0) / 400.0, "key");
        }
        let (_, bigger) = bubbles(&[("A", "1", "1", "40000", ""), ("B", "5", "5", "100", "")]);
        let top = |d: &SequenceData, m: &SequenceChartModel| find(&compile_sequence_chart(m, d, None), "c_size_t0").and_then(|s| s.text.clone());
        assert_ne!(top(&data, &model), top(&bigger, &model), "the key follows the data");
        model.scatter.show_size_key = false;
        assert_eq!(top(&data, &model), None);
        (model.scatter.show_size_key, model.kind) = (true, SequenceChartKind::Scatter);
        assert_eq!(top(&data, &model), None, "points have no size");
    }

    #[test]
    fn trendlines_find_the_curve_behind_the_points() {
        let on = |f: fn(f64) -> f64| -> Vec<(f64, f64)> { (1..=8).map(|i| (i as f64, f(i as f64))).collect() };
        for (trend, points, a, b) in [
            (Trend::Linear, on(|x| 4.0 - 1.5 * x), 4.0, -1.5),
            (Trend::Exponential, on(|x| 2.0 * (0.3 * x).exp()), 2.0, 0.3),
            (Trend::Power, on(|x| 3.0 * x.powf(1.7)), 3.0, 1.7),
            (Trend::Logarithmic, on(|x| 1.0 + 2.0 * x.ln()), 1.0, 2.0),
        ] {
            let got = fit(trend, &points).unwrap_or_else(|| panic!("no {trend:?} fit"));
            assert!((got.0 - a).abs() < 1e-9 && (got.1 - b).abs() < 1e-9 && (got.2 - 1.0).abs() < 1e-9, "{trend:?} {got:?}");
        }
        // Worked out by hand: slope 0.6, intercept 2.2, R2 0.6.
        let (a, b, r2) = fit(Trend::Linear, &[(1.0, 2.0), (2.0, 4.0), (3.0, 5.0), (4.0, 4.0), (5.0, 5.0)]).unwrap();
        assert!((a - 2.2).abs() < 1e-9 && (b - 0.6).abs() < 1e-9 && (r2 - 0.6).abs() < 1e-9);
        assert_eq!(fit(Trend::Linear, &[(1.0, 1.0)]), None, "one point has no direction");
        assert_eq!(fit(Trend::Linear, &[(2.0, 1.0), (2.0, 5.0)]), None, "straight up");
        assert_eq!(fit(Trend::Exponential, &[(1.0, -1.0), (2.0, 0.0), (3.0, 4.0)]), None, "one usable point");
    }

    #[test]
    fn the_trendline_runs_through_points_that_lie_on_it() {
        let (mut model, data) = bubbles(&[("A", "1", "3", "5", ""), ("B", "4", "9", "5", ""), ("C", "9", "19", "5", "")]);
        assert!(find(&compile_sequence_chart(&model, &data, None), "c_trend").is_none());
        (model.scatter.trend, model.scatter.show_r2) = (Trend::Linear, true);
        for log in [false, true] {
            model.scatter.log_x = log;
            let c = compile_sequence_chart(&model, &data, None);
            let line = &find(&c, "c_trend").expect("a trendline").points;
            for row in 0..3 {
                let (x, y, _) = bubble(&c, row);
                let gap = line.windows(2).map(|w| {
                    let t = ((x - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0);
                    (w[0].0 + t * (w[1].0 - w[0].0) - x).hypot(w[0].1 + t * (w[1].1 - w[0].1) - y)
                });
                assert!(gap.fold(f64::INFINITY, f64::min) < 1.0, "log {log}: row {row} is off the line");
            }
            assert_eq!(find(&c, "c_trend_r2").unwrap().text.as_deref(), Some("R² = 1.00"));
        }
        model.decimal_comma = true;
        assert_eq!(find(&compile_sequence_chart(&model, &data, None), "c_trend_r2").unwrap().text.as_deref(), Some("R² = 1,00"));
        model.scatter.show_r2 = false;
        assert!(find(&compile_sequence_chart(&model, &data, None), "c_trend_r2").is_none());
    }

    #[test]
    fn quadrants_meet_where_their_handle_is_dropped() {
        let (mut model, data) = bubbles(&[("A", "1", "10", "5", ""), ("B", "50", "40", "5", ""), ("C", "100", "90", "5", "")]);
        let count = |c: &CompiledSequenceChart, role: &str| all(c).filter(|s| s.role == role).count();
        let c = compile_sequence_chart(&model, &data, None);
        assert_eq!((count(&c, "chart_quadrant_line"), count(&c, "chart_quadrant"), c.handles.len()), (0, 0, 0));
        model.scatter.quadrants = Quadrants::Lines;
        assert_eq!(count(&compile_sequence_chart(&model, &data, None), "chart_quadrant_line"), 2);
        model.scatter.quadrants = Quadrants::Shaded;
        for (log, invert) in [(false, false), (true, false), (false, true), (true, true)] {
            (model.scatter.log_x, model.scatter.invert_x, model.scatter.split) = (log, invert, None);
            let c = compile_sequence_chart(&model, &data, None);
            assert_eq!((count(&c, "chart_quadrant_line"), count(&c, "chart_quadrant")), (2, 4));
            let target = bubble(&c, 1);
            assert!(drag(&mut model, &data, "quadrants", target.0, target.1));
            let c = compile_sequence_chart(&model, &data, None);
            let h = &c.handles[0];
            assert!((h.dot_x_pt - target.0).abs() < 0.01 && (h.dot_y_pt - target.1).abs() < 0.01, "log {log} invert {invert}");
            let (x, y) = model.scatter.split.unwrap();
            assert!((x - 50.0).abs() < 0.01 && (y - 40.0).abs() < 0.01, "kept as values: {x} {y}");
            assert!(drag(&mut model, &data, "quadrants", -900.0, 9000.0), "far outside");
            let h = compile_sequence_chart(&model, &data, None).handles[0].clone();
            assert!(h.dot_x_pt >= c.plot_rect_pt.left - 0.01 && h.dot_y_pt <= c.plot_rect_pt.top + c.plot_rect_pt.height + 0.01, "stays on the plot");
        }
        assert!(!drag(&mut model, &data, "slice_1", 0.0, 0.0));
    }

    #[test]
    fn groups_share_a_color_and_are_named_only_when_there_are_several() {
        let (mut model, data) = bubbles(&[("A", "1", "1", "5", "Core"), ("B", "5", "5", "5", "New"), ("C", "9", "3", "5", "Core")]);
        model.set_part_color(0, 0x123456);
        let c = compile_sequence_chart(&model, &data, None);
        let fill = |row| find(&c, &format!("c_fb_p{row}")).unwrap().fill_rgb;
        assert_eq!((fill(0), fill(2)), (Some(0x123456), Some(0x123456)));
        assert_ne!(fill(0), fill(1));
        let names = |c: &CompiledSequenceChart| all(c).filter(|s| s.role == "chart_series_name").filter_map(|s| s.text.clone()).collect::<Vec<_>>();
        assert_eq!(names(&c), ["Core", "New"]);
        let (model, one) = bubbles(&[("A", "1", "1", "5", ""), ("B", "5", "5", "5", "")]);
        assert!(names(&compile_sequence_chart(&model, &one, None)).is_empty());
    }

    #[test]
    fn a_label_dropped_elsewhere_stays_there_with_a_line_back() {
        let data = extract_series_from_datasheet(&starter_datasheet("s", SequenceChartKind::Bubble));
        let mut model = SequenceChartModel::new("c", SequenceChartKind::Bubble, FRAME);
        let before = find(&compile_sequence_chart(&model, &data, None), "c_lbl_p0").unwrap().bounds_pt;
        model.manual_label_offsets.insert("c_lbl_p0".into(), crate::labels::ManualLabelOffset { dx_pt: 60.0, dy_pt: 25.0 });
        let c = compile_sequence_chart(&model, &data, None);
        let after = find(&c, "c_lbl_p0").unwrap().bounds_pt;
        assert_near(after.left - before.left, 60.0, "dx");
        assert_near(after.top - before.top, 25.0, "dy");
        assert!(find(&c, "c_lbl_p0_ldr").is_some());
    }

    #[test]
    fn a_name_typed_on_the_slide_goes_into_the_sheet() {
        let mut ds = starter_datasheet("s", SequenceChartKind::Bubble);
        let mut model = SequenceChartModel::new("c", SequenceChartKind::Bubble, FRAME);
        let row = typed_row(&model, "c_lbl_p5").expect("the name of a point");
        assert_eq!(ds.get_raw(row as usize, 0), "Fjord");
        model.typed_labels.insert(row, "Fjord North".into());
        take_typed(&mut model, &mut ds);
        assert_eq!((ds.get_raw(6, 0), model.typed_labels.len()), ("Fjord North", 0));
        let c = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
        assert_eq!(find(&c, "c_lbl_p5").unwrap().text.as_deref(), Some("Fjord North"));

        assert_eq!(typed_row(&model, "c_lbl_p5_ldr"), None);
        model.label_content = LabelContentMode::Both;
        assert_eq!(typed_row(&model, "c_lbl_p5"), None, "a label with a number in it is not just a name");
    }

    #[test]
    fn every_choice_of_the_toolbar_can_be_picked() {
        for (kind, wanted) in [(SequenceChartKind::Bubble, 6), (SequenceChartKind::Scatter, 5)] {
            let mut model = SequenceChartModel::new("c", kind, FRAME);
            model.set_option("trend", 1);
            let shown = model.options();
            assert_eq!(shown.len(), wanted, "{shown:?}");
            for option in shown {
                for choice in 0..option.choices.len() {
                    model.set_option(option.id, choice);
                    if option.id != "trend" {
                        assert_eq!(model.options().iter().find(|o| o.id == option.id).unwrap().selected, choice, "{}", option.id);
                    }
                }
                model.set_option(option.id, 99);
                model.set_option("trend", 1);
            }
            model.set_option("trend", 0);
            assert!(!model.options().iter().any(|o| o.id == "r2"), "no line, nothing to say how well it fits");
        }
    }

    #[test]
    fn log_ticks_handles_subnormal_and_non_finite_inputs() {
        let (min, max, ticks) = log_ticks(5e-324, 5e-324);
        assert!(min > 0.0 && max > min && ticks.len() >= 2);
        let (min, max, ticks) = log_ticks(f64::NAN, 10.0);
        assert_eq!((min, max, ticks), (1.0, 10.0, vec![1.0, 10.0]));
        let (min, max, ticks) = log_ticks(1.0, -5.0);
        assert_eq!((min, max, ticks), (1.0, 10.0, vec![1.0, 10.0]));
    }

    #[test]
    fn scatter_set_option_ignores_out_of_range_choice() {
        let mut model = SequenceChartModel::new("c", SequenceChartKind::Scatter, FRAME);
        let before = model.scatter.clone();
        set_option(&mut model, "quadrants", 99);
        set_option(&mut model, "trend", 99);
        assert_eq!(model.scatter, before);
    }
}
