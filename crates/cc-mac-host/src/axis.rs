//! The ruler's side of an axis and of a legend: what the panel is told while one of them is selected, and what it changes.

use crate::arrange::{selected_charts, tag};
use crate::chart_host::{no_chart, parse_model_from_obj, readable_charts, rect_baseline_to_pt, stored_chart, DATA_GONE};
use crate::com::ComDispatch;
use crate::{hint, MacPowerPointHost};
use cc_charts::axes::{self, Axis, AxisMap, AxisPart, AxisSwitch, ScaleValue};
use cc_charts::geometry::BreakSpan;
use cc_charts::legend::{self, Place};
use cc_charts::decorations;
use cc_charts::sequence::{
    compile_sequence_chart, extract_series_from_datasheet, nice_axis_ticks, CompiledSequenceChart, CompiledShape, CompiledShapeKind, SequenceChartKind,
    SequenceChartModel, SequenceData,
};
use cc_datasheet::Datasheet;
use cc_office_com::{AxisEdit, HostError, LegendEdit, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeOp};
use cc_ooxml::persistence::SlideContainerPackage;
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};

/// The selected axis. The names of the fields are those the panel reads.
#[derive(Debug, Clone, Serialize)]
pub struct AxisContext {
    pub axis: Axis,
    /// "line", "label", "mark", "gridline" or "title".
    pub part: &'static str,
    /// False for an axis with names: it has no ruler, and `from` to `log` say nothing.
    pub has_scale: bool,
    pub upright: bool,
    pub from: f64,
    pub to: f64,
    pub at: f64,
    pub plot: RectPt,
    pub min: f64,
    pub max: f64,
    /// 0 on a log axis, which has no step.
    pub step: f64,
    pub ticks: Vec<f64>,
    /// Where each tick is on the slide, along the axis.
    pub tick_at: Vec<f64>,
    pub texts: Vec<String>,
    pub brk: Option<BreakSpan>,
    pub log: bool,
    pub set: ScaleSet,
    pub far_side: bool,
    pub labels_across: bool,
    pub reversed: bool,
    /// `None` where percent is not offered.
    pub percent: Option<bool>,
    /// `None` where the chart has no amounts to divide.
    pub unit_pow: Option<u8>,
    pub shows: Vec<Show>,
    pub type_in: Option<TypeIn>,
}

/// The pill the ribbon asked for, which the panel opens once: `n` is another one each time.
#[derive(Debug, Clone, Serialize)]
pub struct TypeIn {
    pub part: &'static str,
    pub n: u32,
}

thread_local! {
    /// How often one was asked for, and the chart and pill asked for last.
    static TYPE_IN: RefCell<(u32, Option<(String, &'static str)>)> = const { RefCell::new((0, None)) };
}

fn ask_to_type(element_id: &str, part: &'static str) {
    TYPE_IN.with_borrow_mut(|(n, asked)| (*n, *asked) = (*n + 1, Some((element_id.into(), part))));
}

fn asked_to_type(element_id: &str) -> Option<TypeIn> {
    TYPE_IN.with_borrow(|(n, asked)| asked.as_ref().filter(|asked| asked.0 == element_id).map(|&(_, part)| TypeIn { part, n: *n }))
}

/// What the submenu *Axes and Legend* can do with the selected chart, one bit each.
pub(crate) const HAS_SCALE: u8 = 1;
pub(crate) const AXIS_ON: u8 = 2;
pub(crate) const HAS_SERIES: u8 = 4;
pub(crate) const LEGEND_ON: u8 = 8;
pub(crate) const SET_BY_HAND: u8 = 16;
pub(crate) const HAS_AMOUNTS: u8 = 32;
pub(crate) const TWO_CHARTS: u8 = 64;

pub(crate) fn ribbon_bits(model: &SequenceChartModel, data: &SequenceData, chart: &CompiledSequenceChart) -> u8 {
    let has_scale = chart.axes.iter().any(|a| a.axis == Axis::Value);
    let bits = [
        (HAS_SCALE, has_scale),
        (AXIS_ON, has_scale && SWITCHES.iter().any(|&(_, switch)| axes::is_shown_in(model, chart, Axis::Value, switch))),
        (HAS_SERIES, !legend::entries(model, data).is_empty()),
        (LEGEND_ON, model.legend.is_some()),
        (SET_BY_HAND, set_by_hand(model, chart).next().is_some()),
        (HAS_AMOUNTS, axes::has_unit(model)),
    ];
    bits.iter().filter(|(_, is_so)| *is_so).fold(0, |all, (bit, _)| all | bit)
}

/// The axes whose scale was set by hand, or shared.
fn set_by_hand<'a>(model: &'a SequenceChartModel, chart: &'a CompiledSequenceChart) -> impl Iterator<Item = Axis> + 'a {
    chart.axes.iter().map(|map| map.axis).filter(|axis| {
        let set = match axis {
            Axis::Value => &model.value_axis,
            Axis::Category => &model.category_axis,
        };
        set.min.is_some() || set.max.is_some() || set.step.is_some()
    })
}

/// What of the scale was set by hand, in full numbers.
#[derive(Debug, Clone, Serialize)]
pub struct ScaleSet {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Show {
    pub id: &'static str,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LegendContext {
    pub rect: RectPt,
    /// The names side by side, not under each other.
    pub row: bool,
    pub places: Vec<PlaceAt>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaceAt {
    pub id: &'static str,
    pub rect: RectPt,
}

/// The switches that are on when their thing shows. "break" and "from_edge" are told apart from them.
const SWITCHES: [(&str, AxisSwitch); 5] =
    [("title", AxisSwitch::Title), ("labels", AxisSwitch::Labels), ("marks", AxisSwitch::Marks), ("gridlines", AxisSwitch::Gridlines), ("line", AxisSwitch::Line)];

/// The axis of the one selected shape. While its title is being typed, PowerPoint has it.
pub(crate) fn axis_context(model: &SequenceChartModel, chart: &CompiledSequenceChart, snap: &SelectionSnapshot, shape_id: Option<&str>) -> Option<AxisContext> {
    if snap.selected_shape_ids.len() != 1 || snap.selection_kind == SelectionKind::Text {
        return None;
    }
    let (axis, part) = axes::axis_part(model, chart, shape_id?)?;
    let part = match part {
        AxisPart::Line => "line",
        AxisPart::Label(_) => "label",
        AxisPart::Mark(_) => "mark",
        AxisPart::Gridline(_) => "gridline",
        AxisPart::Title => "title",
    };
    let set = match axis {
        Axis::Value => &model.value_axis,
        Axis::Category => &model.category_axis,
    };
    let map = chart.axes.iter().find(|a| a.axis == axis);
    let upright = map.map_or_else(|| model.kind.is_horizontal(), |m| m.upright);
    let ticks = map.map_or_else(Vec::new, |m| m.ticks.clone());
    let tick_at = map.map_or_else(Vec::new, |m| {
        let along = |(x, y): (f64, f64)| if m.upright { y } else { x };
        m.ticks.iter().map(|t| along(m.point(*t))).collect()
    });

    let mut shows: Vec<Show> = SWITCHES.iter().map(|&(id, switch)| Show { id, on: axes::is_shown_in(model, chart, axis, switch) }).collect();
    if axis == Axis::Value && !model.kind.is_xy() {
        let on = decorations::axis_break(model).is_some();
        if on || decorations::can_add(model, &chart.map).contains(&"axis_break") {
            shows.push(Show { id: "break", on });
        }
    }
    // Where a line begins is in the tray of both of its axes.
    if model.kind == SequenceChartKind::Line {
        shows.push(Show { id: "from_edge", on: axes::is_shown_in(model, chart, Axis::Category, AxisSwitch::FromEdge) });
    }

    Some(AxisContext {
        axis,
        part,
        has_scale: map.is_some(),
        upright,
        from: map.map_or(0.0, |m| m.from),
        to: map.map_or(0.0, |m| m.to),
        at: map.map_or(0.0, |m| m.at),
        plot: rect_baseline_to_pt(chart.plot_rect_pt),
        min: map.map_or(0.0, |m| m.min),
        max: map.map_or(0.0, |m| m.max),
        step: map.map_or(0.0, AxisMap::step),
        ticks,
        tick_at,
        texts: map.map_or_else(Vec::new, |m| m.texts.clone()),
        brk: map.and_then(|m| m.brk),
        log: map.is_some_and(|m| m.log),
        set: ScaleSet { min: set.min, max: set.max, step: set.step },
        far_side: set.far_side,
        labels_across: set.labels_across,
        reversed: axes::is_reversed(model, axis),
        percent: axes::percent(model),
        unit_pow: axes::has_unit(model).then_some(model.unit_pow),
        shows,
        type_in: asked_to_type(&model.chart_id).filter(|_| axis == Axis::Value),
    })
}

/// The value axis and the legend, when nothing of them is there to click.
pub(crate) fn can_add(model: &SequenceChartModel, data: &SequenceData, chart: &CompiledSequenceChart) -> Vec<&'static str> {
    let mut out = Vec::new();
    if chart.axes.iter().any(|a| a.axis == Axis::Value) && !SWITCHES.iter().any(|&(_, switch)| axes::is_shown_in(model, chart, Axis::Value, switch)) {
        out.push("value_axis");
    }
    if model.legend.is_none() && !legend::entries(model, data).is_empty() {
        out.push("legend");
    }
    out
}

/// The legend, when the one selected shape is one of its keys or names.
pub(crate) fn legend_context(model: &SequenceChartModel, data: &SequenceData, chart: &CompiledSequenceChart, snap: &SelectionSnapshot, shape_id: Option<&str>) -> Option<LegendContext> {
    if snap.selected_shape_ids.len() != 1 {
        return None;
    }
    legend::part_of(shape_id?)?;
    let places = legend::places(model, data);
    Some(LegendContext {
        rect: rect_baseline_to_pt(chart.legend?),
        row: model.legend?.row,
        places: places.into_iter().map(|(place, at)| PlaceAt { id: place.id(), rect: rect_baseline_to_pt(at) }).collect(),
    })
}

/// How far a tick catches the hand, in points.
const CATCH_PT: f64 = 3.0;

/// What the panel asks while the hand has the ruler.
#[derive(Deserialize)]
pub struct Way {
    element_id: String,
    axis: String,
    /// "max", "min" or "step".
    part: String,
    /// How far the hand has gone along the axis since the press, in points of the slide: down and right are positive.
    way_pt: f64,
}

/// What stands on the ruler and on the chart while the hand is there.
#[derive(Debug, Serialize)]
pub struct Preview {
    min: f64,
    max: f64,
    step: f64,
    ticks: Vec<f64>,
    texts: Vec<String>,
    /// What letting go sends.
    value: f64,
    /// Why the hand is held, when it is.
    words: Option<String>,
    /// Letting go asks for an axis break first.
    wants_break: bool,
    brk: Option<BreakSpan>,
    /// The chart as it would be, from back to front. Points of the slide.
    shapes: Vec<Drawn>,
}

#[derive(Debug, Default, Serialize)]
pub struct Drawn {
    #[serde(skip_serializing_if = "Option::is_none")]
    rect: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    segment: Option<[f64; 4]>,
    /// The middle and the size.
    #[serde(skip_serializing_if = "Option::is_none")]
    dot: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fill: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font: Option<String>,
    /// Of the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<u32>,
    bold: bool,
    /// 1 left, 2 middle, 3 right.
    align: i32,
}

fn drawn(shape: &CompiledShape, font: &str) -> Drawn {
    let b = shape.bounds_pt;
    let mut out = Drawn { fill: shape.fill_rgb, line: shape.line_rgb, line_weight: shape.line_rgb.map(|_| shape.line_weight_pt), ..Drawn::default() };
    match shape.kind {
        CompiledShapeKind::Line | CompiledShapeKind::LeaderLine => {
            out.segment = Some(shape.line_endpoints.map_or([b.left, b.top, b.left + b.width, b.top + b.height], |(x1, y1, x2, y2)| [x1, y1, x2, y2]));
        }
        CompiledShapeKind::Oval => out.dot = Some([b.left + b.width / 2.0, b.top + b.height / 2.0, b.width.max(b.height)]),
        _ => out.rect = Some([b.left, b.top, b.width, b.height]),
    }
    if let Some(text) = shape.text.as_ref().filter(|text| !text.is_empty()) {
        (out.text, out.size, out.color) = (Some(text.clone()), Some(shape.font_size_pt), shape.text_rgb);
        (out.font, out.bold, out.align) = (Some(shape.font.clone().unwrap_or_else(|| font.to_string())), shape.bold, shape.align);
    }
    out
}

/// The chart as the hand took hold of its ruler. It is read from the slide once, at the press.
struct Held {
    model: SequenceChartModel,
    data: SequenceData,
    axis: Axis,
    part: ScaleValue,
    map: AxisMap,
}

thread_local! {
    static HELD: RefCell<Option<(String, String, String, Held)>> = const { RefCell::new(None) };
}

impl Held {
    fn new(model: SequenceChartModel, data: SequenceData, axis: Axis, part: &str) -> Option<Self> {
        let part = scale_part(part)?;
        let map = compile_sequence_chart(&model, &data, None).axes.into_iter().find(|a| a.axis == axis)?;
        Some(Held { model, data, axis, part, map })
    }

    /// The axis with the hand `way_pt` from where it took hold.
    fn at(&self, way_pt: f64) -> Preview {
        let m = &self.map;
        let value_at = |along: f64| if m.upright { m.value(m.at, along) } else { m.value(along, m.at) };
        // Toward the larger numbers is up, or right, and the other way on a reversed axis.
        let toward = (m.to - m.from).signum();
        let step = m.step();
        let span = m.max - m.min;
        let small = nice_axis_ticks(0.0, span, 26).2.into_iter().find(|t| *t > 0.0).unwrap_or(1.0);
        let round = |v: f64| (v / small).round() * small;
        // The number under a point of the axis that was at `along` when the hand took hold.
        let under = |start: f64, along: f64| start + way_pt * toward * (value_at(along + toward) - value_at(along)).abs();

        let mut words = None;
        let mut wants_break = false;
        let (value, shown) = if self.part == ScaleValue::Step {
            let wanted = under(m.min + step, m.from + (m.to - m.from) * step / span) - m.min;
            let ten = 10f64.powf(span.log10().floor());
            let round_ones = [0.01, 0.1, 1.0].iter().flat_map(|n| [1.0, 2.0, 2.5, 5.0].map(|k| k * n * ten));
            let fitting = round_ones.filter(|s| (2.0..=21.0).contains(&(span / s - 1e-9).ceil()));
            let new = fitting.min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs())).unwrap_or(step);
            words = Some(format!("Every {}", number(&self.model, new)));
            (new, new)
        } else {
            let is_max = self.part == ScaleValue::Max;
            let (start, along) = if is_max { (m.max, m.to) } else { (m.min, m.from) };
            let mut new = if m.log {
                // Two figures, as a log axis has no even steps.
                let raw = value_at(along + way_pt);
                let figure = 10f64.powf(raw.log10().floor() - 1.0);
                (raw / figure).round() * figure
            } else {
                // Inward, where a break does no harm.
                let inward = if is_max { -toward } else { toward };
                let raw = start + way_pt * toward * (value_at(along + inward) - start).abs();
                let tick = (raw / step).round() * step;
                if step > 0.0 && (raw - tick).abs() <= CATCH_PT * (value_at(along + inward) - start).abs() {
                    tick
                } else {
                    round(raw)
                }
            };
            let is_cut = if is_max { new < 0.0 } else { new > 0.0 };
            let has_bars = axes::has_bars(&self.model, &self.data) && !m.log;
            let is_at_zero = is_cut && has_bars && decorations::axis_break(&self.model).is_none();
            // What the axis must still hold, rounded away from the middle.
            let held_at = |need: f64| {
                if m.log {
                    need
                } else if is_max {
                    (need / small - 1e-9).ceil() * small
                } else {
                    (need / small + 1e-9).floor() * small
                }
            };
            let within = |new: f64, need: f64| if is_max { new.max(held_at(need)) } else { new.min(held_at(need)) };
            let need = if is_max { m.need.1 } else { m.need.0 };
            let (value, shown) = if is_at_zero {
                let kind = self.model.kind;
                words = Some(begin_at_0(kind).into());
                wants_break = !(kind.is_100_pct() || kind == SequenceChartKind::Area);
                // With a break the hand can have what it wants, as far as the numbers let it.
                if wants_break {
                    new = self.broken().map_or(new, |b| within(new, if is_max { b.need.1 } else { b.need.0 }));
                }
                (new, within(0.0, need))
            } else {
                let kept = within(new, need);
                if (kept - new).abs() > small * 1e-6 && !m.log {
                    let (which, what) = if is_max { ("highest", need) } else { ("lowest", need) };
                    words = Some(format!("Holds the {which} {}, {}", self.noun(), number(&self.model, what)));
                }
                (kept, kept)
            };
            // The ends never meet.
            let apart = if m.log { 0.0 } else { small };
            if is_max {
                (value.max(m.min + apart), shown.max(m.min + apart))
            } else {
                (value.min(m.max - apart), shown.min(m.max - apart))
            }
        };

        let mut model = self.model.clone();
        // What the engine refuses stays as it was.
        let _ = axes::set_scale(&mut model, &self.data, self.axis, self.part, Some(shown));
        let chart = compile_sequence_chart(&model, &self.data, None);
        let map = chart.axes.iter().find(|a| a.axis == self.axis).unwrap_or(m);
        Preview {
            min: map.min,
            max: map.max,
            step: map.step(),
            ticks: map.ticks.clone(),
            texts: map.texts.clone(),
            value,
            words,
            wants_break,
            brk: map.brk,
            shapes: pictured(&model, &chart),
        }
    }

    /// The axis as it would be with a break.
    fn broken(&self) -> Option<AxisMap> {
        let mut model = self.model.clone();
        let chart = compile_sequence_chart(&model, &self.data, None);
        axes::set_break(&mut model, &chart.map, true).then(|| compile_sequence_chart(&model, &self.data, None).axes.into_iter().find(|a| a.axis == self.axis))?
    }

    /// What holds the hand is a point, a bar or a column.
    fn noun(&self) -> &'static str {
        match self.model.kind {
            _ if !axes::has_bars(&self.model, &self.data) => "point",
            kind if kind.is_horizontal() => "bar",
            _ => "column",
        }
    }
}

/// The chart as our own layer draws it over the slide. What it cannot draw, areas and curves, waits until the hand lets
/// go, and only the gridlines move.
// lean: nor does it know about a photo behind the chart; it lays the slide's color under it until somebody misses that.
fn pictured(model: &SequenceChartModel, chart: &CompiledSequenceChart) -> Vec<Drawn> {
    let font = model.font();
    let all = || chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes);
    // A free shape that is no area is the rounded end of a bar, and goes as its rectangle.
    let is_left_out = |s: &CompiledShape| matches!(s.kind, CompiledShapeKind::Curve | CompiledShapeKind::Wedge) || s.role == "chart_fb_area";
    if all().any(is_left_out) {
        let is_gridline = |s: &&CompiledShape| matches!(axes::axis_part(model, chart, &s.cc_shape_id), Some((_, AxisPart::Gridline(_))));
        return all().filter(is_gridline).map(|s| drawn(s, font)).collect();
    }
    let b = model.bounds_pt;
    let card = Drawn { rect: Some([b.left, b.top, b.width, b.height]), fill: Some(model.ground()), ..Drawn::default() };
    std::iter::once(card).chain(all().map(|s| drawn(s, font))).collect()
}

impl MacPowerPointHost {
    /// `None` when the hand let go, and for a chart or an axis that is not there.
    pub(crate) fn preview_axis(&self, way: Option<&Way>) -> Option<Preview> {
        HELD.with_borrow_mut(|held| {
            let Some(way) = way else {
                *held = None;
                return None;
            };
            let is_held = held.as_ref().is_some_and(|(element, axis, part, _)| (element, axis, part) == (&way.element_id, &way.axis, &way.part));
            if !is_held {
                *held = self.take_hold(way).map(|h| (way.element_id.clone(), way.axis.clone(), way.part.clone(), h));
            }
            held.as_ref().map(|(.., held)| held.at(way.way_pt))
        })
    }

    fn take_hold(&self, way: &Way) -> Option<Held> {
        let slide_id = self.active_slide().ok()?.get_u32("SlideID").ok()?;
        let pkg = self.read_slide_package(slide_id).ok()??;
        let (mut model, ds) = self.open_chart(slide_id, &pkg, &way.element_id).ok()?;
        model.decimal_comma = self.has_decimal_comma();
        Held::new(model, extract_series_from_datasheet(&ds), axis_of(&way.axis)?, &way.part)
    }
}

fn axis_of(name: &str) -> Option<Axis> {
    match name {
        "value" => Some(Axis::Value),
        "category" => Some(Axis::Category),
        _ => None,
    }
}

fn scale_part(name: &str) -> Option<ScaleValue> {
    match name {
        "max" => Some(ScaleValue::Max),
        "min" => Some(ScaleValue::Min),
        "step" => Some(ScaleValue::Step),
        _ => None,
    }
}

/// A number of an axis as the line on the chart and the ruler's words say it.
fn number(model: &SequenceChartModel, v: f64) -> String {
    if model.kind.is_100_pct() {
        model.format_pct(v)
    } else {
        model.format_value(v)
    }
}

/// Where bars and columns begin, as the ruler and the note say it.
fn begin_at_0(kind: SequenceChartKind) -> &'static str {
    if kind.is_horizontal() { "Bars begin at 0" } else { "Columns begin at 0" }
}

/// The number an axis has now.
fn stands(chart: &CompiledSequenceChart, axis: Axis, part: &str) -> Option<f64> {
    let map = chart.axes.iter().find(|a| a.axis == axis)?;
    match part {
        "max" => Some(map.max),
        "min" => Some(map.min),
        "step" => Some(map.step()).filter(|step| *step > 0.0),
        _ => None,
    }
}

/// The change of an axis itself, without a slide.
fn edit_axis(model: &mut SequenceChartModel, data: &SequenceData, chart: &CompiledSequenceChart, axis: Axis, edit: &AxisEdit) -> Result<(), &'static str> {
    match edit {
        AxisEdit::Scale { part, value, add_break } => {
            let part = scale_part(part).ok_or(axes::NO_AXIS)?;
            if *add_break && !axes::set_break(model, &chart.map, true) {
                return Err(axes::BARS_FROM_ZERO);
            }
            axes::set_scale(model, data, axis, part, *value)
        }
        AxisEdit::Automatic => [ScaleValue::Max, ScaleValue::Min, ScaleValue::Step].into_iter().try_for_each(|part| axes::set_scale(model, data, axis, part, None)),
        // *Half Column* is in the tray of both axes and is a switch of the names.
        AxisEdit::Switch { id, on } if id == "from_edge" => axes::set_switch(model, Axis::Category, AxisSwitch::FromEdge, Some(*on)),
        AxisEdit::Switch { id, on } => {
            let (_, switch) = SWITCHES.iter().find(|s| s.0 == id).ok_or(axes::NO_AXIS)?;
            axes::set_switch(model, axis, *switch, Some(*on))
        }
        AxisEdit::Break { on } => axes::set_break(model, &chart.map, *on).then_some(()).ok_or(axes::BARS_FROM_ZERO),
        AxisEdit::Side { far } => axes::set_far_side(model, axis, *far),
        AxisEdit::Across { on } => axes::set_labels_across(model, axis, *on),
        AxisEdit::Reverse { on } => axes::set_reversed(model, axis, *on),
        AxisEdit::Percent { on } => axes::set_percent(model, *on),
        AxisEdit::Unit { pow } => axes::set_unit(model, *pow),
        AxisEdit::Add => [AxisSwitch::Labels, AxisSwitch::Line, AxisSwitch::Marks].into_iter().try_for_each(|switch| axes::set_switch(model, Axis::Value, switch, Some(true))),
        AxisEdit::Remove => SWITCHES.iter().try_for_each(|&(_, switch)| axes::set_switch(model, axis, switch, Some(false))),
    }
}

fn edit_legend(model: &mut SequenceChartModel, data: &SequenceData, edit: &LegendEdit) -> Result<(), &'static str> {
    if let LegendEdit::Show { on } = edit {
        return legend::set(model, *on);
    }
    // Anything else is done to a legend that is there.
    legend::set(model, true)?;
    match edit {
        LegendEdit::Place { id } => legend::set_place(model, Place::from_id(id).ok_or(legend::NO_LEGEND)?),
        LegendEdit::Row { on } => legend::set_row(model, *on),
        LegendEdit::Move { x_pt, y_pt } => legend::drop_at(model, data, *x_pt, *y_pt),
        LegendEdit::Show { .. } => {}
    }
    Ok(())
}

/// What the line on the chart says after a change of its scale or of how it counts. Sides and switches leave none.
fn line_of(edit: &AxisEdit, axis: Axis, (was, before): (&SequenceChartModel, &CompiledSequenceChart), (model, after): (&SequenceChartModel, &CompiledSequenceChart)) -> Option<(&'static str, String, Option<String>)> {
    let counted = |pow: u8| match pow {
        0 => "Full".to_string(),
        1 => "10".into(),
        2 => "100".into(),
        _ => axes::unit_name(pow).map_or_else(|| format!("10^{pow}"), String::from),
    };
    match edit {
        AxisEdit::Scale { part, value, .. } => {
            let new = value.or_else(|| stands(after, axis, part))?;
            let name = match part.as_str() {
                "max" => "Largest value",
                "min" => "Smallest value",
                _ => "Step",
            };
            Some((name, format!("{} → {}", number(was, stands(before, axis, part)?), number(model, new)), after.scale_note().map(String::from)))
        }
        AxisEdit::Automatic => Some(("Scale", "Automatic".into(), after.scale_note().map(String::from))),
        AxisEdit::Unit { pow } => Some(("Unit", format!("{} → {}", counted(was.unit_pow), counted(*pow)), Some(axes::unit_note(*pow)))),
        _ => None,
    }
}

/// The shapes of one axis, with what each of them is.
fn parts_of<'a>(model: &'a SequenceChartModel, chart: &'a CompiledSequenceChart, axis: Axis) -> impl Iterator<Item = (AxisPart, &'a str)> {
    chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes).filter_map(move |s| {
        let (of, part) = axes::axis_part(model, chart, &s.cc_shape_id)?;
        (of == axis).then_some((part, s.cc_shape_id.as_str()))
    })
}

/// What to select in place of a cursor in `shape_id`, which is a number or a name of an axis, or a part of the legend.
/// None for all that may be typed over, the title of an axis above all.
fn instead_of_label(model: &SequenceChartModel, chart: &CompiledSequenceChart, shape_id: &str) -> Option<String> {
    if let Some(part) = legend::part_of(shape_id) {
        let key = format!("{}_legend_key_{part}", model.chart_id);
        let is_line = chart.fallback_geometry_shapes.iter().any(|s| s.cc_shape_id == key && s.kind == CompiledShapeKind::Line);
        return Some(if is_line { key } else { shape_id.into() });
    }
    let (axis, AxisPart::Label(_)) = axes::axis_part(model, chart, shape_id)? else { return None };
    // What is drawn as a line holds no words.
    let rank = |part: AxisPart| match part {
        AxisPart::Line => Some(0),
        AxisPart::Mark(_) => Some(1),
        AxisPart::Gridline(_) => Some(2),
        AxisPart::Label(_) | AxisPart::Title => None,
    };
    let line = parts_of(model, chart, axis).filter_map(|(part, name)| Some((rank(part)?, name))).min_by_key(|(rank, _)| *rank);
    Some(line.map_or(shape_id, |(_, name)| name).into())
}

thread_local! {
    static CURSOR: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

/// The shape that the text cursor is in, on the first look at it there.
fn cursor_arrived(snap: &SelectionSnapshot) -> Option<u32> {
    let is_in_text = snap.selection_kind == SelectionKind::Text && snap.selected_shape_ids.len() == 1;
    let now = is_in_text.then(|| (snap.active_slide_id, snap.selected_shape_ids[0]));
    if CURSOR.replace(now) == now {
        return None;
    }
    now.map(|(_, shape)| shape)
}

thread_local! {
    /// The titles that were just switched on: slide, chart, axis, and whether the selection has been on it.
    static FRESH_TITLES: RefCell<Vec<(u32, String, Axis, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The new titles that the selection has been on and has left. Each is told once.
fn left_titles(snap: &SelectionSnapshot) -> Vec<(u32, String, Axis)> {
    let selected = snap.selected_shape_ids.iter().filter_map(|id| snap.shapes.iter().find(|s| s.shape_id == *id));
    let selected: Vec<&str> = selected.filter_map(|s| tag(s, TAG_SHAPE_ID)).collect();
    FRESH_TITLES.with_borrow_mut(|fresh| {
        let mut left = Vec::new();
        fresh.retain_mut(|(slide, element, axis, was_there)| {
            let is_there = *slide == snap.active_slide_id && selected.iter().any(|name| axes::title_axis(element, name) == Some(*axis));
            let has_left = *was_there && !is_there;
            *was_there |= is_there;
            if has_left {
                left.push((*slide, element.clone(), *axis));
            }
            !has_left
        });
        left
    })
}

/// The shape that stands for an axis: its line, else its first number, its first gridline, its title.
fn shape_of(model: &SequenceChartModel, chart: &CompiledSequenceChart, axis: Axis) -> Option<String> {
    let rank = |part: AxisPart| match part {
        AxisPart::Line => (0, 0),
        AxisPart::Label(i) => (1, i),
        AxisPart::Gridline(i) => (2, i),
        AxisPart::Title => (3, 0),
        AxisPart::Mark(i) => (4, i),
    };
    parts_of(model, chart, axis).min_by_key(|(part, _)| rank(*part)).map(|(_, name)| name.to_string())
}

impl MacPowerPointHost {
    /// One change of an axis: the chart is drawn again, which is one step for Undo, and something of the axis stays selected.
    pub(crate) fn change_axis(&self, element_id: &str, axis: &str, edit: &AxisEdit) -> Result<(), HostError> {
        let axis = axis_of(axis).ok_or_else(|| hint(axes::NO_AXIS))?;
        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID")?;
        let mut pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        let Some((model, ds)) = self.axis_in(slide_id, &mut pkg, element_id, axis, edit)? else { return Ok(()) };
        self.keep_axis_selected(&slide, &model, &ds, axis, matches!(edit, AxisEdit::Switch { id, on: true } if id == "title"));
        Ok(())
    }

    /// `None` when there is nothing to change.
    fn axis_in(&self, slide_id: u32, pkg: &mut SlideContainerPackage, element_id: &str, axis: Axis, edit: &AxisEdit) -> Result<Option<(SequenceChartModel, Datasheet)>, HostError> {
        let (mut model, ds) = self.open_chart(slide_id, pkg, element_id)?;
        let data = extract_series_from_datasheet(&ds);
        let was = model.clone();
        let before = compile_sequence_chart(&model, &data, None);
        // The number that stands there already: nothing is written, and a scale that is worked out stays so.
        if let AxisEdit::Scale { part, value: Some(value), add_break: false } = edit {
            if stands(&before, axis, part) == Some(*value) {
                return Ok(None);
            }
        }
        if let Err(why) = edit_axis(&mut model, &data, &before, axis, edit) {
            if why != axes::NEEDS_BREAK {
                return Err(hint(why));
            }
            self.offer_break(element_id, model.kind, axis, edit);
            return Ok(None);
        }
        if model == was {
            return Ok(None);
        }
        self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, pkg)?;
        TYPE_IN.with_borrow_mut(|(_, asked)| *asked = None);
        let after = compile_sequence_chart(&model, &data, None);
        if let Some((part, change, note)) = line_of(edit, axis, (&was, &before), (&model, &after)) {
            self.leave_trace(slide_id, pkg, element_id, part.into(), change, note);
        }
        Ok(Some((model, ds)))
    }

    /// Bars would begin above zero: the sentence of the engine at the bottom, with a button that does both.
    fn offer_break(&self, element_id: &str, kind: SequenceChartKind, axis: Axis, edit: &AxisEdit) {
        let AxisEdit::Scale { part, value, .. } = edit else { return };
        let edit = AxisEdit::Scale { part: part.clone(), value: *value, add_break: true };
        let axis = if axis == Axis::Value { "value" } else { "category" };
        let mut asked = self.asked.borrow_mut();
        asked.deck = self.deck_path().unwrap_or_default();
        asked.broken = Some(ShapeOp::Axis { element_id: element_id.into(), axis: axis.into(), edit });
        let why = format!("{}. {}", begin_at_0(kind), axes::NEEDS_BREAK);
        crate::overlay_bridge::show_note(&why, crate::overlay_bridge::Sign::Plain, Some(("Add Break", "add_break")));
    }

    /// *Add Break* was clicked.
    pub(crate) fn add_break(&self) -> Result<(), HostError> {
        let Some(op) = self.asked.borrow_mut().broken.take() else { return Ok(()) };
        self.handle_chart_shape_op(&op).map(|_| ())
    }

    /// On the Mac the first click into a number puts the text cursor there. It selects what a click on the line does,
    /// so that the ruler comes and nothing is typed into the chart. Selecting is no step for Undo.
    pub(crate) fn leave_label(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        let Some(shape) = cursor_arrived(snap).and_then(|id| snap.shapes.iter().find(|s| s.shape_id == id)) else { return Ok(()) };
        let (Some(element), Some(part)) = (tag(shape, TAG_ELEMENT_ID), tag(shape, TAG_SHAPE_ID)) else { return Ok(()) };
        let Some(pkg) = self.read_slide_package(snap.active_slide_id)? else { return Ok(()) };
        let Some((model, ds)) = stored_chart(&pkg, element) else { return Ok(()) };
        let chart = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
        let Some(name) = instead_of_label(&model, &chart, part) else { return Ok(()) };
        if let Some(target) = self.find_shape_by_name(&self.find_slide_by_id(snap.active_slide_id)?, &name) {
            target.call_method("Select", &[])?;
        }
        Ok(())
    }

    /// A new title that nobody typed over goes off when the selection leaves it, so that its stand-in words reach no
    /// client. It joins the step before, the one that switched it on.
    pub(crate) fn drop_untouched_titles(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        for (slide_id, element_id, axis) in left_titles(snap) {
            if let Some(mut pkg) = self.read_slide_package(slide_id)? {
                self.drop_untouched_title(slide_id, &mut pkg, &element_id, axis)?;
            }
        }
        Ok(())
    }

    fn drop_untouched_title(&self, slide_id: u32, pkg: &mut SlideContainerPackage, element_id: &str, axis: Axis) -> Result<(), HostError> {
        // With all that was typed on the slide, so that this redraw loses none of it.
        let Ok((mut model, ds)) = self.open_chart(slide_id, pkg, element_id) else { return Ok(()) };
        let chart = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
        let Some((_, name)) = parts_of(&model, &chart, axis).find(|(part, _)| *part == AxisPart::Title) else { return Ok(()) };
        // What the slide shows counts: typed words stay, and a title that Undo took away is not there to read.
        let shown = self.find_shape_by_name(&self.find_slide_by_id(slide_id)?, name);
        let shown = shown.and_then(|s| s.get_dispatch("TextFrame").ok()?.get_dispatch("TextRange").ok()?.get_string("Text").ok());
        if shown.as_deref() != Some(axes::TITLE_PLACEHOLDER) || axes::set_switch(&mut model, axis, AxisSwitch::Title, Some(false)).is_err() {
            return Ok(());
        }
        self.within_last_step(|| self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, pkg))?;
        Ok(())
    }

    /// After a redraw the shapes are new. One of the axis stays selected, so that its ruler and its row stay. A title
    /// that was just switched on is selected with its words, to be typed over.
    fn keep_axis_selected(&self, slide: &ComDispatch, model: &SequenceChartModel, ds: &Datasheet, axis: Axis, is_new_title: bool) {
        let chart = compile_sequence_chart(model, &extract_series_from_datasheet(ds), None);
        let name = if is_new_title {
            parts_of(model, &chart, axis).find(|(part, _)| *part == AxisPart::Title).map(|(_, name)| name.to_string())
        } else {
            let Ok(snap) = self.selection_snapshot() else { return };
            let now = snap.selected_shape_ids.first().and_then(|id| snap.shapes.iter().find(|s| s.shape_id == *id));
            let is_there = now.and_then(|s| crate::arrange::tag(s, TAG_SHAPE_ID)).and_then(|id| axes::axis_part(model, &chart, id)).is_some_and(|(of, _)| of == axis);
            if is_there {
                return;
            }
            shape_of(model, &chart, axis)
        };
        let Some(shape) = name.and_then(|name| self.find_shape_by_name(slide, &name)) else { return };
        let _ = shape.call_method("Select", &[]);
        if is_new_title {
            let _ = shape.get_dispatch("TextFrame").and_then(|frame| frame.get_dispatch("TextRange")).and_then(|text| text.call_method("Select", &[]));
            if let Ok(slide_id) = slide.get_u32("SlideID") {
                FRESH_TITLES.with_borrow_mut(|fresh| fresh.push((slide_id, model.chart_id.clone(), axis, false)));
            }
        }
    }

    /// An entry of the submenu *Axes and Legend*.
    pub(crate) fn axes_from_ribbon(&self, what: &str) -> Result<(), HostError> {
        self.finish_taking_over();
        let snap = self.selection_snapshot()?;
        let slide_id = snap.active_slide_id;
        let package = || self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()));
        if what == "SameScale" {
            let ids = selected_charts(&snap);
            if ids.len() < 2 {
                return Err(hint("Select two charts or more first."));
            }
            return self.share_on(slide_id, &mut package()?, &ids);
        }
        let Some(chart) = self.chart_context_for_selection(&snap) else { return Err(no_chart(&snap, "Click a chart first.")) };
        let (id, bits) = (chart.element_id, chart.ribbon_axes);
        // From the ribbon the selection stays where it is, unless the axis itself is asked for.
        let value_axis = |edit: AxisEdit| self.axis_in(slide_id, &mut package()?, &id, Axis::Value, &edit).map(|_| ());
        let type_in = |part: &'static str| {
            if bits & AXIS_ON == 0 {
                self.change_axis(&id, "value", &AxisEdit::Add)?;
            } else {
                let (model, ds) = self.open_chart(slide_id, &package()?, &id)?;
                self.keep_axis_selected(&self.active_slide()?, &model, &ds, Axis::Value, false);
            }
            ask_to_type(&id, part);
            Ok(())
        };
        match what {
            "Value" if bits & AXIS_ON == 0 => self.change_axis(&id, "value", &AxisEdit::Add),
            "Value" => value_axis(AxisEdit::Remove),
            "Legend" => self.change_legend(&id, &LegendEdit::Show { on: bits & LEGEND_ON == 0 }),
            "Largest" => type_in("max"),
            "Smallest" => type_in("min"),
            "Step" => type_in("step"),
            "Automatic" => {
                let mut pkg = package()?;
                let (model, ds) = self.open_chart(slide_id, &pkg, &id)?;
                let drawn = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
                let axes: Vec<Axis> = set_by_hand(&model, &drawn).collect();
                self.edit_step(|| axes.into_iter().try_for_each(|axis| self.axis_in(slide_id, &mut pkg, &id, axis, &AxisEdit::Automatic).map(|_| ())))
            }
            _ => match what.strip_prefix("Unit").and_then(|pow| pow.parse().ok()) {
                Some(pow) => value_axis(AxisEdit::Unit { pow }),
                None => Ok(()),
            },
        }
    }

    /// Gives these charts of a slide one scale, in one step for Undo.
    fn share_on(&self, slide_id: u32, pkg: &mut SlideContainerPackage, ids: &[String]) -> Result<(), HostError> {
        let charts = ids.iter().map(|id| self.open_chart(slide_id, pkg, id)).collect::<Result<Vec<_>, _>>()?;
        let mut shared: Vec<_> = charts.iter().map(|(model, ds)| (model.clone(), extract_series_from_datasheet(ds))).collect();
        // Named after all of them, so that no chart of an earlier group is drawn in by its name.
        axes::share_scale(&mut shared, &ids.join("+")).map_err(hint)?;
        self.edit_step(|| {
            for ((id, (was, ds)), (mut model, _)) in ids.iter().zip(charts).zip(shared) {
                if model != was {
                    model.decimal_comma = self.has_decimal_comma();
                    // Not `redraw`, which would share among those drawn so far.
                    self.draw_chart(slide_id, id, &mut model, &ds, pkg)?;
                }
            }
            Ok(())
        })
    }

    /// The charts that share a scale with this one get it again, from what this one counts now. `model` takes it here;
    /// the others that change with it are given back, to be drawn. `is_there` says which are still on the slide.
    pub(crate) fn share_again(&self, slide_id: u32, element_id: &str, model: &mut SequenceChartModel, ds: &Datasheet, pkg: &SlideContainerPackage, is_there: impl Fn(&str) -> bool) -> Vec<(String, SequenceChartModel, Datasheet)> {
        let Some(group) = model.same_scale.clone() else { return Vec::new() };
        let others: Vec<(String, SequenceChartModel, Datasheet)> = readable_charts(pkg)
            .filter(|o| o.element_id != element_id && parse_model_from_obj(o).is_some_and(|m| m.same_scale.as_ref() == Some(&group)) && is_there(&o.element_id))
            .filter_map(|o| {
                let (other, ds) = self.open_chart(slide_id, pkg, &o.element_id).ok()?;
                Some((o.element_id.clone(), other, ds))
            })
            .collect();
        let mut all = vec![(model.clone(), extract_series_from_datasheet(ds))];
        all.extend(others.iter().map(|(_, other, ds)| (other.clone(), extract_series_from_datasheet(ds))));
        // A mix that cannot share any more, such as one turned to percent, keeps the scales it has.
        if axes::share_scale(&mut all, &group).is_err() {
            return Vec::new();
        }
        let mut shared = all.into_iter().map(|(model, _)| model);
        if let Some(own) = shared.next() {
            *model = own;
        }
        let changed = others.into_iter().zip(shared).filter(|((_, was, _), now)| was != now);
        changed.map(|((id, _, ds), now)| (id, SequenceChartModel { decimal_comma: model.decimal_comma, ..now }, ds)).collect()
    }

    /// One change of a legend. A legend that shows afterwards is selected.
    pub(crate) fn change_legend(&self, element_id: &str, edit: &LegendEdit) -> Result<(), HostError> {
        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID")?;
        let mut pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        let (mut model, ds) = self.open_chart(slide_id, &pkg, element_id)?;
        let data = extract_series_from_datasheet(&ds);
        let was = model.clone();
        edit_legend(&mut model, &data, edit).map_err(hint)?;
        if model == was {
            return Ok(());
        }
        self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, &mut pkg)?;
        let chart = compile_sequence_chart(&model, &data, None);
        let name = chart.overlay_shapes.iter().find(|s| s.role == "chart_legend_name");
        if let Some(shape) = name.and_then(|s| self.find_shape_by_name(&slide, &s.cc_shape_id)) {
            let _ = shape.call_method("Select", &[]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::pull::tests::{context, opened, sales, slide_with, PLAN, SLIDE};
    use crate::sheet::tests::{chart, package, ID};
    use cc_charts::legend::Place;
    use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet};
    use cc_charts::style::Look;
    use cc_datasheet::Datasheet;
    use cc_ooxml::persistence::SlideContainerPackage;
    use serde_json::{json, Value};
    use SequenceChartKind::*;

    /// As the slide gives it back.
    fn pkg_read(pkg: &SlideContainerPackage) -> SlideContainerPackage {
        SlideContainerPackage::decode_auto(&pkg.encode_cfb().unwrap()).unwrap()
    }

    fn house(kind: SequenceChartKind) -> SequenceChartModel {
        let mut model = chart(kind);
        model.start_in(Look::HOUSE);
        model
    }

    /// A chart of ours whose value axis shows.
    fn with_axis(kind: SequenceChartKind) -> SequenceChartModel {
        let mut model = house(kind);
        (model.value_axis.labels, model.value_axis.line, model.value_axis.marks) = (Some(true), Some(true), Some(true));
        model
    }

    fn sheet_of(kind: SequenceChartKind) -> Datasheet {
        match kind {
            Scatter | Waterfall | WaterfallBar => starter_datasheet(ID, kind),
            _ => sales(),
        }
    }

    #[test]
    fn a_selected_axis_tells_the_panel_its_scale_and_switches() {
        let scene = context(&with_axis(StackedColumn), &sales(), &["tick_1"], None);
        let axis = &scene["axis"];
        assert_eq!([&axis["axis"], &axis["part"], &axis["has_scale"], &axis["upright"]], [&json!("value"), &json!("label"), &json!(true), &json!(true)]);
        let numbers = |key: &str| axis[key].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        let (ticks, at) = (numbers("ticks"), numbers("tick_at"));
        assert_eq!([axis["min"].as_f64(), axis["max"].as_f64(), axis["step"].as_f64()], [Some(ticks[0]), ticks.last().copied(), Some(ticks[1] - ticks[0])]);
        assert_eq!([at.first().copied(), at.last().copied()], [axis["from"].as_f64(), axis["to"].as_f64()]);
        assert_eq!(axis["texts"].as_array().unwrap().len(), ticks.len());
        assert_eq!(axis["set"], json!({ "min": null, "max": null, "step": null }));
        assert_eq!([&axis["far_side"], &axis["labels_across"], &axis["reversed"], &axis["percent"], &axis["unit_pow"]], [&json!(false), &json!(false), &json!(false), &json!(false), &json!(0)]);
        assert!(axis["plot"]["width"].as_f64().unwrap() > 0.0 && axis["at"].as_f64() == axis["plot"]["left"].as_f64());
        let shows: Vec<(&str, bool)> = axis["shows"].as_array().unwrap().iter().map(|s| (s["id"].as_str().unwrap(), s["on"].as_bool().unwrap())).collect();
        assert_eq!(shows, [("title", false), ("labels", true), ("marks", true), ("gridlines", false), ("line", true), ("break", false)]);
        assert!(scene["legend"].is_null());
    }

    #[test]
    fn an_axis_with_names_has_no_scale_and_a_bar_has_no_axis() {
        let scene = context(&with_axis(Line), &sales(), &["cat_1"], None);
        let axis = &scene["axis"];
        assert_eq!([&axis["axis"], &axis["part"], &axis["has_scale"]], [&json!("category"), &json!("label"), &json!(false)]);
        assert_eq!(axis["ticks"], json!([]));
        let ids: Vec<&str> = axis["shows"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["title", "labels", "marks", "gridlines", "line", "from_edge"]);
        // Half a column beside the axis is how a line has always begun.
        assert_eq!(axis["shows"][5]["on"], json!(false));
        assert!(context(&with_axis(StackedColumn), &sales(), &["fb_s1_c3"], None)["axis"].is_null());
        assert!(context(&with_axis(StackedColumn), &sales(), &["lbl_s1_c3"], None)["axis"].is_null());
        assert!(context(&with_axis(Pie), &sales(), &["fb_s1"], None)["axis"].is_null());
    }

    #[test]
    fn a_cursor_in_a_number_or_a_name_selects_the_line_instead() {
        let instead = |model: &SequenceChartModel, part: &str| {
            let chart = compile_sequence_chart(model, &extract_series_from_datasheet(&sales()), None);
            let name = instead_of_label(model, &chart, &format!("{ID}_{part}"))?;
            Some((axes::axis_part(model, &chart, &name), name.replace(&format!("{ID}_"), "")))
        };
        let mut model = with_axis(StackedColumn);
        model.value_axis.title = Some(true);
        model.legend = Some(Default::default());
        assert_eq!(instead(&model, "tick_1").unwrap().1, "vaxis_line");
        // The names have no line in this look: the name itself is selected as a shape. With one, the line is.
        assert_eq!(instead(&model, "cat_1").unwrap().1, "cat_1");
        model.category_axis.line = Some(true);
        assert_eq!(instead(&model, "cat_1").unwrap().0, Some((Axis::Category, AxisPart::Line)));
        // Words that may be typed over, and what is no number of an axis.
        for part in ["vaxis_title", "title", "lbl_s1_c1", "tot_c1", "vaxis_line", "fb_s1_c1"] {
            assert!(instead(&model, part).is_none(), "{part}");
        }
        // A legend has no line. A key that is one holds no words; else the name itself is selected as a shape.
        assert_eq!(instead(&model, "legend_name_1").unwrap().1, "legend_name_1");
        let mut lines = with_axis(Line);
        lines.legend = Some(Default::default());
        assert_eq!(instead(&lines, "legend_name_1").unwrap().1, "legend_key_1");
        // Without a line a mark stands for the axis, it holds no words either.
        model.value_axis.line = Some(false);
        assert!(instead(&model, "tick_1").unwrap().1.starts_with("vaxis_mark"));
    }

    #[test]
    fn a_cursor_is_followed_once_for_each_click() {
        let mut snap = slide_with(&with_axis(StackedColumn), &sales(), &["tick_1"], None);
        snap.selection_kind = SelectionKind::Text;
        let id = snap.selected_shape_ids[0];
        assert_eq!([cursor_arrived(&snap), cursor_arrived(&snap)], [Some(id), None], "not again while it stays there");
        snap.selection_kind = SelectionKind::Shapes;
        assert_eq!(cursor_arrived(&snap), None);
        snap.selection_kind = SelectionKind::Text;
        assert_eq!(cursor_arrived(&snap), Some(id), "the next click");
    }

    #[test]
    fn a_new_title_is_looked_at_once_the_selection_leaves_it() {
        let mut model = with_axis(StackedColumn);
        model.value_axis.title = Some(true);
        let on = |part: &str| slide_with(&model, &sales(), &[part], None);
        let fresh = || FRESH_TITLES.with_borrow_mut(|fresh| fresh.push((256, ID.into(), Axis::Value, false)));
        fresh();
        // Selecting it failed, or has not happened yet: nothing is taken away.
        assert!(left_titles(&on("tick_1")).is_empty());
        assert!(left_titles(&on("vaxis_title")).is_empty());
        let mut typing = on("vaxis_title");
        typing.selection_kind = SelectionKind::Text;
        assert!(left_titles(&typing).is_empty());
        assert_eq!(left_titles(&on("tick_1")), [(256, ID.to_string(), Axis::Value)]);
        assert!(left_titles(&on("tick_1")).is_empty(), "once");
        fresh();
        assert!(left_titles(&on("vaxis_title")).is_empty());
        let mut elsewhere = on("vaxis_title");
        elsewhere.active_slide_id = 257;
        assert_eq!(left_titles(&elsewhere).len(), 1, "another slide is not the title");
    }

    #[test]
    fn only_a_title_with_the_stand_in_words_goes_off_again() {
        const FOUND: &[(&str, i32)] = &[("Count", 1), ("SlideID", 256), ("Id", 2), ("ViewType", 9)];
        const TYPED: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", "cc_chart_1_vaxis_title"), ("Text", "USD m")];
        const UNTOUCHED: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", "cc_chart_1_vaxis_title"), ("Text", "Axis title")];
        // The typed words are already in the chart when it is looked at.
        for (words, on_slide, stays) in [("USD m", TYPED, true), ("", TYPED, true), ("", UNTOUCHED, false)] {
            let mut model = with_axis(StackedColumn);
            (model.value_axis.title, model.value_axis.title_text) = (Some(true), words.into());
            let mut pkg = package(&model, &sales());
            with_fake(None, FOUND, |app| {
                fake_says(FOUND, on_slide);
                fake_host(app).drop_untouched_title(256, &mut pkg, ID, Axis::Value).unwrap();
            });
            let after = parse_model_from_obj(&pkg.model.objects[0]).unwrap();
            assert_eq!(after.value_axis.title, Some(stays), "{words:?} {on_slide:?}");
        }
    }

    #[test]
    fn a_title_that_is_being_typed_and_several_shapes_bring_no_ruler() {
        let mut model = with_axis(StackedColumn);
        model.value_axis.title = Some(true);
        let ds = sales();
        assert_eq!(context(&model, &ds, &["vaxis_title"], None)["axis"]["part"], json!("title"));
        let pkg = package(&model, &ds);
        let scene = |selected: &[&str], kind: SelectionKind| {
            let mut snap = slide_with(&model, &ds, selected, None);
            snap.selection_kind = kind;
            let first = snap.shapes.iter().find(|s| Some(&s.shape_id) == snap.selected_shape_ids.first()).unwrap();
            serde_json::to_value(MacPowerPointHost::context_in(&pkg, &snap, first, ID.into()).unwrap()).unwrap()
        };
        assert!(scene(&["vaxis_title"], SelectionKind::Text)["axis"].is_null());
        assert!(scene(&["tick_1", "tick_2"], SelectionKind::Shapes)["axis"].is_null());
    }

    #[test]
    fn a_selected_legend_tells_where_it_is_and_where_it_can_go_and_offers_no_series() {
        let mut model = house(ClusteredColumn);
        cc_charts::legend::set(&mut model, true).unwrap();
        let scene = context(&model, &sales(), &["legend_name_1"], None);
        let legend = &scene["legend"];
        assert_eq!(legend["row"], json!(false));
        let ids: Vec<&str> = legend["places"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["right", "inside", "top", "bottom"]);
        assert_eq!(legend["places"][0]["rect"], legend["rect"]);
        assert!(scene["selected_series_idx"].is_null() && scene["selected_series_fill_rgb"].is_null(), "the colors of a series are not offered for the legend");
        assert!(context(&model, &sales(), &["fb_s1_c3"], None)["legend"].is_null());
    }

    #[test]
    fn a_chart_offers_to_bring_back_an_axis_or_a_legend_that_is_not_there() {
        let offers = |model: &SequenceChartModel| {
            let can = context(model, &sales(), &["frame"], None)["can_add"].as_array().unwrap().clone();
            ["value_axis", "legend"].map(|kind| can.contains(&json!(kind)))
        };
        assert_eq!(offers(&house(StackedColumn)), [true, true]);
        let mut both = with_axis(StackedColumn);
        cc_charts::legend::set(&mut both, true).unwrap();
        assert_eq!(offers(&both), [false, false]);
        // Gridlines alone are an axis that can be clicked.
        let mut lines = house(StackedColumn);
        lines.value_axis.gridlines = Some(true);
        assert!(!offers(&lines)[0]);
        assert!(!offers(&house(Pie))[0], "a pie has no scale");
    }

    /// For the pictures of the Swift side.
    fn written(name: &str, scene: Value) -> Value {
        if let Ok(folder) = std::env::var("CC_RULER_JSON") {
            std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string_pretty(&scene).unwrap()).unwrap();
        }
        scene
    }

    #[test]
    fn the_scenes_of_the_ruler_are_complete() {
        let mut log = with_axis(Scatter);
        log.scatter.log_y = true;
        let mut legend = house(StackedColumn);
        cc_charts::legend::set(&mut legend, true).unwrap();
        let mut thousands = with_axis(StackedColumn);
        thousands.unit_pow = 3;
        let mut set_by_hand = with_axis(ClusteredColumn);
        (set_by_hand.value_axis.max, set_by_hand.value_axis.step) = (Some(1000.0), Some(250.0));
        for (name, model, part) in [
            ("stacked_column", with_axis(StackedColumn), "tick_1"),
            ("lying_bars", with_axis(StackedBar), "tick_1"),
            ("scatter_log", log, "ty_1"),
            ("line", with_axis(Line), "tick_1"),
            ("line_names", with_axis(Line), "cat_1"),
            ("waterfall", with_axis(Waterfall), "tick_1"),
            ("set_by_hand", set_by_hand, "vaxis_line"),
            ("thousands", thousands, "tick_1"),
            ("legend", legend, "legend_name_1"),
        ] {
            let scene = written(name, context(&model, &sheet_of(model.kind), &[part], None));
            let part = if name == "legend" { &scene["legend"] } else { &scene["axis"] };
            assert!(part.is_object(), "{name}: {part}");
        }
    }

    fn drawn(model: &SequenceChartModel, ds: &Datasheet) -> CompiledSequenceChart {
        compile_sequence_chart(model, &extract_series_from_datasheet(ds), None)
    }

    fn edited(model: &mut SequenceChartModel, axis: Axis, edit: AxisEdit) -> Result<(), &'static str> {
        let ds = sheet_of(model.kind);
        let chart = drawn(model, &ds);
        edit_axis(model, &extract_series_from_datasheet(&ds), &chart, axis, &edit)
    }

    fn scale(part: &str, value: f64) -> AxisEdit {
        AxisEdit::Scale { part: part.into(), value: Some(value), add_break: false }
    }

    #[test]
    fn a_change_of_an_axis_is_what_the_engine_does() {
        let mut model = house(StackedColumn);
        edited(&mut model, Axis::Value, AxisEdit::Add).unwrap();
        assert_eq!((model.value_axis.labels, model.value_axis.line, model.value_axis.marks), (Some(true), Some(true), Some(true)));
        edited(&mut model, Axis::Value, scale("max", 2000.0)).unwrap();
        edited(&mut model, Axis::Value, scale("step", 500.0)).unwrap();
        assert_eq!((model.value_axis.max, model.value_axis.step), (Some(2000.0), Some(500.0)));
        assert_eq!(edited(&mut model, Axis::Value, scale("min", 100.0)), Err(axes::NEEDS_BREAK));
        edited(&mut model, Axis::Value, AxisEdit::Scale { part: "min".into(), value: Some(100.0), add_break: true }).unwrap();
        assert!(decorations::axis_break(&model).is_some() && model.value_axis.min == Some(100.0));
        edited(&mut model, Axis::Value, AxisEdit::Automatic).unwrap();
        assert_eq!((model.value_axis.min, model.value_axis.max, model.value_axis.step), (None, None, None));
        edited(&mut model, Axis::Value, AxisEdit::Break { on: false }).unwrap();
        assert!(decorations::axis_break(&model).is_none());
        edited(&mut model, Axis::Value, AxisEdit::Switch { id: "gridlines".into(), on: true }).unwrap();
        edited(&mut model, Axis::Value, AxisEdit::Side { far: true }).unwrap();
        edited(&mut model, Axis::Value, AxisEdit::Across { on: true }).unwrap();
        edited(&mut model, Axis::Value, AxisEdit::Reverse { on: true }).unwrap();
        assert!(model.value_axis.gridlines == Some(true) && model.value_axis.far_side && model.value_axis.labels_across && axes::is_reversed(&model, Axis::Value));
        edited(&mut model, Axis::Value, AxisEdit::Percent { on: true }).unwrap();
        assert_eq!(model.kind, Stacked100Column);
        assert_eq!(edited(&mut model, Axis::Value, AxisEdit::Unit { pow: 3 }), Err(axes::NO_UNIT));
        assert!(edited(&mut model, Axis::Value, scale("middle", 1.0)).is_err());
        assert!(edited(&mut model, Axis::Value, AxisEdit::Switch { id: "colour".into(), on: true }).is_err());

        // Half Column is in the tray of both axes, and is a switch of the names.
        let mut line = house(Line);
        edited(&mut line, Axis::Value, AxisEdit::Switch { id: "from_edge".into(), on: true }).unwrap();
        assert_eq!(line.category_axis.from_edge, Some(true));
    }

    #[test]
    fn a_change_of_a_legend_is_what_the_engine_does() {
        let ds = sales();
        let data = extract_series_from_datasheet(&ds);
        // Without a title over the chart, there is room for a legend there.
        let mut model = SequenceChartModel { title: String::new(), ..house(ClusteredColumn) };
        let mut change = |edit: LegendEdit| {
            edit_legend(&mut model, &data, &edit).unwrap();
            model.legend.map(|l| (l.place, l.row, l.at.is_some()))
        };
        assert_eq!(change(LegendEdit::Show { on: true }), Some((Place::Right, false, false)));
        assert_eq!(change(LegendEdit::Place { id: "bottom".into() }), Some((Place::Bottom, true, false)));
        assert_eq!(change(LegendEdit::Move { x_pt: 100.0, y_pt: 62.0 }).map(|l| (l.1, l.2)), Some((true, true)), "let go where nothing is");
        assert_eq!(change(LegendEdit::Row { on: false }).map(|l| (l.1, l.2)), Some((false, true)), "it stays where it was put");
        assert_eq!(change(LegendEdit::Place { id: "right".into() }), Some((Place::Right, false, false)));
        assert_eq!(change(LegendEdit::Show { on: false }), None);
        assert_eq!(edit_legend(&mut model, &data, &LegendEdit::Place { id: "left".into() }), Err(legend::NO_LEGEND));
        assert_eq!(edit_legend(&mut house(Gantt), &data, &LegendEdit::Show { on: true }), Err(legend::NO_LEGEND));
    }

    /// Runs the change on a slide and gives back its undo steps, the slide and the line on the chart.
    fn on_slide(model: &SequenceChartModel, axis: Axis, edit: AxisEdit) -> (usize, SequenceChartModel, Option<(String, String, Option<String>)>) {
        let mut pkg = package(model, &sales());
        let mut line = None;
        let (calls, _) = with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            host.axis_in(256, &mut pkg, ID, axis, &edit).unwrap();
            line = host.trace_of(&pkg_read(&pkg), 256, ID).map(|trace| (trace.part, trace.change, trace.note));
        });
        (times(&calls, "Run"), opened(&pkg).0, line)
    }

    #[test]
    fn a_change_of_the_scale_is_one_undo_step_with_a_line_on_the_chart() {
        let model = with_axis(StackedColumn);
        let said = |part: &str, change: &str, note: Option<&str>| Some((part.to_string(), change.to_string(), note.map(String::from)));
        let (steps, after, line) = on_slide(&model, Axis::Value, scale("max", 2000.0));
        assert_eq!((steps, after.value_axis.max, line), (1, Some(2000.0), said("Largest value", "1,000 → 2,000", None)));
        // The number that stands there already: nothing is written, and it stays worked out.
        let (steps, after, line) = on_slide(&model, Axis::Value, scale("max", 1000.0));
        assert_eq!((steps, after.value_axis.max, line), (0, None, None));
        let (_, _, line) = on_slide(&model, Axis::Value, AxisEdit::Unit { pow: 3 });
        assert_eq!(line, said("Unit", "Full → Thousands", Some("Now in thousands. Is the heading still right?")));
        let (_, _, line) = on_slide(&after, Axis::Value, scale("step", 250.0));
        assert_eq!(line, said("Step", "500 → 250", None));
        let set = SequenceChartModel { value_axis: cc_charts::axes::AxisSettings { max: Some(2000.0), ..model.value_axis.clone() }, ..model.clone() };
        assert_eq!(on_slide(&set, Axis::Value, AxisEdit::Automatic).2, said("Scale", "Automatic", None));
        let (steps, _, line) = on_slide(&model, Axis::Value, AxisEdit::Side { far: true });
        assert_eq!((steps, line), (1, None), "a side leaves no line");
    }

    #[test]
    fn a_number_that_grows_past_a_set_scale_is_told() {
        let mut model = with_axis(StackedColumn);
        model.value_axis.max = Some(900.0);
        let mut more = sales();
        more.set_cell(1, 4, "700");
        let mut pkg = package(&model, &sales());
        let mut line = None;
        with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            host.recompile_chart_on_slide(256, ID, &mut model.clone(), &more, &mut pkg).unwrap();
            line = host.trace_of(&pkg_read(&pkg), 256, ID).map(|trace| (trace.part, trace.change, trace.note));
        });
        assert_eq!(line, Some(("Scale".to_string(), String::new(), Some(axes::GREW.to_string()))));
    }

    #[test]
    fn bars_above_zero_are_offered_with_a_break() {
        let model = with_axis(StackedColumn);
        let mut pkg = package(&model, &sales());
        crate::overlay_bridge::tests::NOTES.take();
        with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            assert!(host.axis_in(256, &mut pkg, ID, Axis::Value, &scale("min", 200.0)).unwrap().is_none());
            let asked = host.asked.borrow_mut().broken.take().unwrap();
            let edit = AxisEdit::Scale { part: "min".into(), value: Some(200.0), add_break: true };
            assert_eq!(asked, ShapeOp::Axis { element_id: ID.into(), axis: "value".into(), edit: edit.clone() });
            host.axis_in(256, &mut pkg, ID, Axis::Value, &edit).unwrap();
        });
        // In the words of the ruler.
        let note = format!("{} Columns begin at 0. {} [Add Break: add_break]", crate::overlay_bridge::Sign::Plain as i32, axes::NEEDS_BREAK);
        assert_eq!(crate::overlay_bridge::tests::NOTES.take(), [note]);
        let after = opened(&pkg).0;
        assert!(after.value_axis.min == Some(200.0) && decorations::axis_break(&after).is_some());
    }

    #[test]
    fn a_change_keeps_something_of_its_axis_selected() {
        let shape = |model: &SequenceChartModel, axis: Axis| {
            let chart = drawn(model, &sheet_of(model.kind));
            shape_of(model, &chart, axis).map(|name| name.strip_prefix(&format!("{ID}_")).unwrap().to_string())
        };
        assert_eq!(shape(&with_axis(StackedColumn), Axis::Value).as_deref(), Some("vaxis_line"));
        let mut numbers = house(StackedColumn);
        numbers.value_axis.labels = Some(true);
        assert_eq!(shape(&numbers, Axis::Value).as_deref(), Some("tick_0"));
        numbers.value_axis.labels = Some(false);
        assert_eq!(shape(&numbers, Axis::Value), None);
    }

    /// A slide with two charts that share nothing yet: the sample, and one with a higher column.
    fn two(model: &SequenceChartModel) -> SlideContainerPackage {
        let mut pkg = package(model, &sales());
        let mut more = sales();
        more.set_cell(1, 4, "1900");
        more.title = "cc_chart_2".into();
        pkg.datasheet.upsert_sheet(more.to_xlsx_sheet());
        let mut other = pkg.model.objects[0].clone();
        (other.element_id, other.sheet_name) = ("cc_chart_2".into(), Some("cc_chart_2".into()));
        other.chart_config = Some(serde_json::to_value(SequenceChartModel { chart_id: "cc_chart_2".into(), ..model.clone() }).unwrap());
        pkg.model.objects.push(other);
        pkg
    }

    fn charts(pkg: &SlideContainerPackage) -> Vec<SequenceChartModel> {
        pkg.model.objects.iter().map(|o| serde_json::from_value(o.chart_config.clone().unwrap()).unwrap()).collect()
    }

    fn both() -> [String; 2] {
        [ID.to_string(), "cc_chart_2".into()]
    }

    #[test]
    fn same_scale_gives_the_charts_one_scale_in_one_step() {
        let mut pkg = two(&with_axis(StackedColumn));
        let (calls, _) = with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            fake_host(app).share_on(256, &mut pkg, &both()).unwrap();
        });
        assert_eq!(times(&calls, "Run"), 1);
        let after = charts(&pkg);
        assert!(after.iter().all(|m| m.value_axis.max == Some(3000.0) && m.same_scale.as_deref() == Some("cc_chart_1+cc_chart_2")), "{after:?}");
    }

    #[test]
    fn a_shared_scale_follows_new_numbers() {
        let mut pkg = two(&with_axis(StackedColumn));
        with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            host.share_on(256, &mut pkg, &both()).unwrap();
            // The high column of the second chart is gone.
            let second = charts(&pkg).swap_remove(1);
            let mut drawn = second.clone();
            let others = host.share_again(256, "cc_chart_2", &mut drawn, &sales(), &pkg, |_| true);
            assert_eq!(drawn.value_axis.max, Some(1000.0));
            assert_eq!(others.iter().map(|(id, m, _)| (id.as_str(), m.value_axis.max)).collect::<Vec<_>>(), [(ID, Some(1000.0))]);
            // A chart that is no longer on the slide is not drawn again, and does not hold the scale up.
            let mut alone = charts(&pkg).swap_remove(0);
            assert!(host.share_again(256, ID, &mut alone, &sales(), &pkg, |_| false).is_empty());
            assert_eq!(alone.value_axis.max, Some(1000.0));
            // Nor does a redraw of one of them bring the other back: the fake slide holds no shapes.
            let mut first = charts(&pkg).swap_remove(0);
            host.recompile_chart_on_slide(256, ID, &mut first, &sales(), &mut pkg).unwrap();
        });
        assert_eq!(charts(&pkg)[1].value_axis.max, Some(3000.0));
    }

    #[test]
    fn the_value_axis_goes_away_with_all_its_parts() {
        let mut model = with_axis(StackedColumn);
        let data = extract_series_from_datasheet(&sales());
        let chart = drawn(&model, &sales());
        edit_axis(&mut model, &data, &chart, Axis::Value, &AxisEdit::Remove).unwrap();
        assert_eq!(ribbon_bits(&model, &data, &drawn(&model, &sales())) & AXIS_ON, 0);
    }

    #[test]
    fn the_ribbon_knows_what_a_chart_can_do_with_its_axes() {
        let bits = |model: &SequenceChartModel| {
            let ds = sheet_of(model.kind);
            ribbon_bits(model, &extract_series_from_datasheet(&ds), &drawn(model, &ds))
        };
        let plain = bits(&house(StackedColumn));
        assert_eq!(plain & (HAS_SCALE | AXIS_ON | HAS_SERIES | SET_BY_HAND | HAS_AMOUNTS), HAS_SCALE | HAS_SERIES | HAS_AMOUNTS);
        assert_eq!(bits(&with_axis(StackedColumn)) & AXIS_ON, AXIS_ON);
        assert_eq!(bits(&house(Pie)) & (HAS_SCALE | HAS_SERIES | HAS_AMOUNTS), HAS_SERIES | HAS_AMOUNTS);
        assert_eq!(bits(&house(Gantt)), 0);
        let mut set = house(StackedColumn);
        set.value_axis.max = Some(2000.0);
        legend::set(&mut set, true).unwrap();
        assert_eq!(bits(&set) & (SET_BY_HAND | LEGEND_ON), SET_BY_HAND | LEGEND_ON);
    }

    #[test]
    fn a_number_picked_in_the_ribbon_is_typed_on_its_pill() {
        let model = with_axis(StackedColumn);
        let pill = || context(&model, &sales(), &["tick_1"], None)["axis"]["type_in"].clone();
        assert_eq!(pill(), Value::Null);
        ask_to_type(ID, "max");
        let first = pill();
        assert_eq!(first["part"], "max");
        ask_to_type(ID, "min");
        assert_ne!(pill()["n"], first["n"], "asked again, the pill opens again");
        ask_to_type("cc_chart_9", "max");
        assert_eq!(pill(), Value::Null, "another chart");
        ask_to_type(ID, "max");
        on_slide(&model, Axis::Value, scale("max", 2000.0));
        assert_eq!(pill(), Value::Null, "a change answers it");
    }

    #[test]
    fn the_changes_of_the_canvas_are_understood() {
        let read = |text: &str| serde_json::from_str::<ShapeOp>(text).unwrap();
        let axis = |edit: AxisEdit| ShapeOp::Axis { element_id: "cc_chart_1".into(), axis: "value".into(), edit };
        let change = |edit: &str| read(&format!(r#"{{"op":"axis","element_id":"cc_chart_1","axis":"value","edit":{edit}}}"#));
        assert_eq!(change(r#""automatic""#), axis(AxisEdit::Automatic));
        assert_eq!(change(r#""add""#), axis(AxisEdit::Add));
        assert_eq!(change(r#"{"scale":{"part":"max","value":null,"add_break":false}}"#), axis(AxisEdit::Scale { part: "max".into(), value: None, add_break: false }));
        for edit in [r#"{"switch":{"id":"title","on":true}}"#, r#"{"break":{"on":true}}"#, r#"{"side":{"far":true}}"#, r#"{"across":{"on":true}}"#, r#"{"reverse":{"on":true}}"#, r#"{"percent":{"on":true}}"#, r#"{"unit":{"pow":3}}"#] {
            change(edit);
        }
        for edit in [r#"{"show":{"on":false}}"#, r#"{"place":{"id":"right"}}"#, r#"{"row":{"on":true}}"#, r#"{"move":{"x_pt":1.0,"y_pt":2.0}}"#] {
            read(&format!(r#"{{"op":"legend","element_id":"cc_chart_1","edit":{edit}}}"#));
        }
    }

    fn held(model: &SequenceChartModel, axis: Axis, part: &str) -> Held {
        let ds = sheet_of(model.kind);
        Held::new(model.clone(), extract_series_from_datasheet(&ds), axis, part).unwrap()
    }

    // The sample: a scale from 0 to 1,000 by 500 over 275 points, and 845 in the highest column.
    #[test]
    fn the_largest_number_follows_the_hand_in_round_values_and_holds_the_highest_column() {
        let h = held(&with_axis(StackedColumn), Axis::Value, "max");
        let said = |way: f64| {
            let p = h.at(way);
            (p.value, p.max, p.words)
        };
        assert_eq!(said(-27.5), (1100.0, 1100.0, None), "up is more, in fifties");
        assert_eq!(said(-2.0), (1000.0, 1000.0, None), "the tick catches");
        assert_eq!(said(40.0), (850.0, 850.0, None));
        assert_eq!(said(80.0), (850.0, 850.0, Some("Holds the highest column, 845".into())));
        let lying = held(&with_axis(StackedBar), Axis::Value, "max");
        assert!(lying.at(60.0).value > lying.at(0.0).value, "right is more on a lying axis");
        let mut turned = with_axis(StackedColumn);
        turned.value_axis.reversed = true;
        assert!(held(&turned, Axis::Value, "max").at(27.5).value > 1000.0, "down is more on a reversed one");
        assert_eq!(held(&with_axis(Line), Axis::Value, "max").at(250.0).words.unwrap(), "Holds the highest point, 510");
    }

    #[test]
    fn columns_begin_at_zero_until_they_get_a_break() {
        let h = held(&with_axis(StackedColumn), Axis::Value, "min");
        let p = h.at(-55.0);
        assert_eq!((p.value, p.min, p.wants_break, p.words.as_deref()), (200.0, 0.0, true, Some("Columns begin at 0")));
        // With a break the smallest can go no further than the lowest part it must hold.
        assert_eq!(h.at(-200.0).value, 250.0);
        let p = h.at(55.0);
        assert_eq!((p.value, p.min, p.wants_break, p.words), (-200.0, -200.0, false, None), "below zero it is free");
        let p = held(&with_axis(Stacked100Column), Axis::Value, "min").at(-55.0);
        assert_eq!((p.min, p.wants_break, p.words.as_deref()), (0.0, false, Some("Columns begin at 0")));
        assert_eq!(held(&with_axis(StackedBar), Axis::Value, "min").at(55.0).words.as_deref(), Some("Bars begin at 0"));
    }

    #[test]
    fn a_step_in_the_hand_is_a_round_one() {
        let h = held(&with_axis(StackedColumn), Axis::Value, "step");
        let p = h.at(69.0);
        assert_eq!((p.value, p.step, p.ticks, p.words.as_deref()), (250.0, 250.0, vec![0.0, 250.0, 500.0, 750.0, 1000.0], Some("Every 250")));
        assert_eq!(h.at(-28.0).value, 500.0);
        assert_eq!(h.at(1000.0).value, 50.0, "never more than 21 steps");
    }

    #[test]
    fn the_chart_is_drawn_while_the_hand_moves() {
        let model = with_axis(StackedColumn);
        let p = held(&model, Axis::Value, "max").at(-27.5);
        let card = &p.shapes[0];
        assert_eq!((card.rect, card.fill), (Some([40.0, 60.0, 560.0, 360.0]), Some(model.ground())));
        assert!(p.shapes.iter().any(|s| s.rect.is_some() && s.text.as_deref() == Some("US") || s.text.as_deref() == Some("US")));
        assert!(p.shapes.iter().any(|s| s.segment.is_some()), "the line of the axis");
        assert_eq!(p.texts.len(), p.ticks.len());
        // Areas are not drawn here: only the ruler and the gridlines move.
        let mut area = with_axis(Area);
        area.value_axis.gridlines = Some(true);
        let p = held(&area, Axis::Value, "max").at(-27.5);
        assert!(!p.shapes.is_empty() && p.shapes.iter().all(|s| s.segment.is_some()));
    }

    #[test]
    fn a_log_axis_goes_by_its_own_measure() {
        let mut model = with_axis(Scatter);
        model.scatter.log_y = true;
        let h = held(&model, Axis::Value, "max");
        let (now, more) = (h.at(0.0).value, h.at(-60.0).value);
        assert!(more > now && h.at(-60.0).words.is_none(), "{now} {more}");
        assert!(h.at(5000.0).value > 0.0);
    }

    /// For the pictures of the Swift side.
    #[test]
    fn the_answers_of_the_preview_are_written() {
        for (name, kind, part, way) in [
            ("preview_max", StackedColumn, "max", -27.5),
            ("preview_max_holds", StackedColumn, "max", 80.0),
            ("preview_min_needs_break", StackedColumn, "min", -55.0),
            ("preview_step", StackedColumn, "step", 69.0),
            ("preview_lying", StackedBar, "max", 60.0),
            ("preview_line", Line, "max", -40.0),
        ] {
            let p = held(&with_axis(kind), Axis::Value, part).at(way);
            let p = written(name, serde_json::to_value(p).unwrap());
            assert!(!p["shapes"].as_array().unwrap().is_empty(), "{name}");
        }
    }

    #[test]
    fn the_question_of_the_hand_is_understood() {
        let way: Option<Way> = serde_json::from_str(r#"{"element_id":"cc_chart_1","axis":"value","part":"max","way_pt":-12.5}"#).unwrap();
        assert_eq!(way.unwrap().way_pt, -12.5);
        assert!(serde_json::from_str::<Option<Way>>("null").unwrap().is_none());
    }
}
