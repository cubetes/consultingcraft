//! Axes and their numbers: what was set by hand, the scale that follows from it, and where it lands on the slide.

use crate::decorations::{self, DecorationKind, PlotMap};
use crate::geometry::{BreakSpan, Scale};
use crate::sequence::{
    compile_sequence_chart, nice_ticks, CompiledSequenceChart, NumberFormatKind, SequenceChartKind, SequenceChartModel, SequenceData, SeriesPlotType,
};
use cc_core::math::{format_metric, FormatMetricOptions};
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

/// Stands where the title of an axis will be typed.
pub const TITLE_PLACEHOLDER: &str = "Axis title";

pub const NO_PERCENT: &str = "Percent is offered for stacked columns, stacked bars and Marimekko.";
pub const NO_UNIT: &str = "This chart has no amounts that could be counted in thousands.";
pub const NO_AXIS: &str = "This chart has no such axis.";
pub const NOT_A_NUMBER: &str = "Type a number.";
pub const STEP_NOT_ABOVE_ZERO: &str = "The step has to be larger than zero.";
pub const TOO_MANY_TICKS: &str = "That step would put more than 100 ticks on the axis. Take a larger one.";
pub const ENDS_CROSSED: &str = "The smallest value has to be below the largest one.";
/// Said after where the bars begin.
pub const NEEDS_BREAK: &str = "Add an axis break first, so that it can be seen that a part is left out.";
pub const BARS_FROM_ZERO: &str = "The bars and areas of this chart begin at zero.";
pub const LOG_SCALE: &str = "A log axis takes a smallest and a largest value above zero, and no step.";
pub const MIXED_COUNT: &str = "These charts count in different ways, so one scale would not mean the same in all of them.";
/// Shown with Undo after a change that the set scale could not hold.
pub const GREW: &str = "The scale grew to hold the numbers.";

const MAX_TICKS: f64 = 100.0;
pub(crate) const MAX_UNIT_POW: u8 = 12;
/// Larger numbers than this overflow somewhere between a value and its place on the slide.
const LARGEST: f64 = 1e15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// The axis of the values; in a scatter the upright one.
    Value,
    /// The axis of the names; in a scatter the lying one, which has values of its own.
    Category,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleValue {
    Min,
    Max,
    Step,
}

/// What an axis shows, each on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisSwitch {
    Title,
    /// Numbers or names at the ticks.
    Labels,
    /// Tick marks.
    Marks,
    Gridlines,
    /// The line of the axis itself.
    Line,
    /// In a line chart: the line begins on the axis, not half a column beside it.
    FromEdge,
}

/// One part of an axis on the slide, as hit-testing names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisPart {
    Line,
    Label(usize),
    Mark(usize),
    Gridline(usize),
    Title,
}

/// What was set by hand on one axis. `None` is worked out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisSettings {
    /// In full numbers, also while the chart shows thousands.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    /// `None` is as the look of the chart has it.
    pub title: Option<bool>,
    pub labels: Option<bool>,
    pub marks: Option<bool>,
    pub gridlines: Option<bool>,
    pub line: Option<bool>,
    pub from_edge: Option<bool>,
    /// The title as typed; empty shows the placeholder.
    pub title_text: String,
    /// The axis stands on the far side: right of columns and lines, on top of bars.
    pub far_side: bool,
    /// The numbers at the ticks are on the other side of the axis line, over the plot.
    pub labels_across: bool,
    /// The values run the other way. A scatter and a hanging waterfall keep this elsewhere.
    pub reversed: bool,
}

impl AxisSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn has_scale(&self) -> bool {
        self.min.is_some() || self.max.is_some() || self.step.is_some()
    }

    fn switch(&mut self, switch: AxisSwitch) -> &mut Option<bool> {
        match switch {
            AxisSwitch::Title => &mut self.title,
            AxisSwitch::Labels => &mut self.labels,
            AxisSwitch::Marks => &mut self.marks,
            AxisSwitch::Gridlines => &mut self.gridlines,
            AxisSwitch::Line => &mut self.line,
            AxisSwitch::FromEdge => &mut self.from_edge,
        }
    }
}

/// The switches of an axis of a chart with columns, bars or lines, with the look filled in where nothing was set.
/// Whether its line shows depends on the numbers too.
pub(crate) struct Shown {
    pub title: bool,
    pub labels: bool,
    pub marks: bool,
    pub gridlines: bool,
}

pub(crate) fn shown(model: &SequenceChartModel, axis: Axis) -> Shown {
    let (set, is_value) = match axis {
        Axis::Value => (&model.value_axis, true),
        Axis::Category => (&model.category_axis, false),
    };
    Shown {
        title: set.title.unwrap_or(false),
        labels: set.labels.unwrap_or(!is_value || model.has_axis()),
        marks: set.marks.unwrap_or(false),
        gridlines: set.gridlines.unwrap_or(is_value && model.has_axis()),
    }
}

/// Turns something of an axis on or off by hand, or gives it back to the look of the chart with `None`.
pub fn set_switch(model: &mut SequenceChartModel, axis: Axis, switch: AxisSwitch, on: Option<bool>) -> Result<(), &'static str> {
    let is_line = model.kind == SequenceChartKind::Line && axis == Axis::Category;
    if !has_scale_on(model.kind, Axis::Value) || (switch == AxisSwitch::FromEdge && !is_line) {
        return Err(NO_AXIS);
    }
    *settings(model, axis).switch(switch) = on;
    Ok(())
}

/// Whether something of an axis is on the chart now, for the checkmarks.
pub fn is_shown(model: &SequenceChartModel, data: &SequenceData, axis: Axis, switch: AxisSwitch) -> bool {
    is_shown_in(model, &compile_sequence_chart(model, data, None), axis, switch)
}

/// The same, read from a chart that is already drawn.
pub fn is_shown_in(model: &SequenceChartModel, chart: &CompiledSequenceChart, axis: Axis, switch: AxisSwitch) -> bool {
    let is = |part: AxisPart| match switch {
        AxisSwitch::Title => part == AxisPart::Title,
        AxisSwitch::Labels => matches!(part, AxisPart::Label(_)),
        AxisSwitch::Marks => matches!(part, AxisPart::Mark(_)),
        AxisSwitch::Gridlines => matches!(part, AxisPart::Gridline(_)),
        AxisSwitch::Line => part == AxisPart::Line,
        AxisSwitch::FromEdge => false,
    };
    if switch == AxisSwitch::FromEdge {
        return axis == Axis::Category && model.category_axis.from_edge == Some(true);
    }
    let mut shapes = chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes);
    shapes.any(|s| axis_part(model, chart, &s.cc_shape_id).is_some_and(|(a, part)| a == axis && is(part)))
}

pub fn axis_part(model: &SequenceChartModel, chart: &CompiledSequenceChart, shape_id: &str) -> Option<(Axis, AxisPart)> {
    use Axis::{Category, Value};
    // Pies, plans and the clinical charts have no axis to name.
    let values = chart.axes.iter().find(|a| a.axis == Value)?;
    let name = shape_id.strip_prefix(model.chart_id.as_str())?.strip_prefix('_')?;
    let (head, i) = match name.rsplit_once('_').and_then(|(head, i)| Some((head, i.parse().ok()?))) {
        Some(split) => split,
        None => (name, 0),
    };
    Some(match head {
        "vaxis_line" | "ay" => (Value, AxisPart::Line),
        "caxis_line" | "ax" => (Category, AxisPart::Line),
        "vaxis_title" | "ny" => (Value, AxisPart::Title),
        "caxis_title" | "nx" => (Category, AxisPart::Title),
        "vaxis_mark" => (Value, AxisPart::Mark(i)),
        "caxis_mark" => (Category, AxisPart::Mark(i)),
        "caxis_grid" | "gx" => (Category, AxisPart::Gridline(i)),
        "gy" => (Value, AxisPart::Gridline(i)),
        "tick" | "ty" => (Value, AxisPart::Label(i)),
        "tx" | "cat" => (Category, AxisPart::Label(i)),
        // The gridline where the names stand is drawn heavier: it is the line of that axis.
        "fb_grid" if values.ticks.get(i).is_some() => {
            let shape = chart.fallback_geometry_shapes.iter().find(|s| s.cc_shape_id == shape_id)?;
            if shape.line_weight_pt >= 0.75 { (Category, AxisPart::Line) } else { (Value, AxisPart::Gridline(i)) }
        }
        _ => return None,
    })
}

/// Room beside the plot for the numbers of an axis that stands on the far side.
pub(crate) const FAR_LABELS_W: f64 = 38.0;

/// How much of the right side those numbers take from whatever else stands there.
pub(crate) fn far_labels_w(model: &SequenceChartModel) -> f64 {
    let set = &model.value_axis;
    let outside = set.far_side && !set.labels_across && shown(model, Axis::Value).labels;
    if outside && !model.kind.is_horizontal() { FAR_LABELS_W } else { 0.0 }
}

/// Side, side of the numbers and direction belong to an axis with values: in a scatter both, else only the one.
fn value_side(model: &mut SequenceChartModel, axis: Axis) -> Result<&mut AxisSettings, &'static str> {
    if !has_scale_on(model.kind, axis) {
        return Err(NO_AXIS);
    }
    Ok(settings(model, axis))
}

/// Puts an axis on the far side of the plot, or back.
pub fn set_far_side(model: &mut SequenceChartModel, axis: Axis, on: bool) -> Result<(), &'static str> {
    value_side(model, axis)?.far_side = on;
    Ok(())
}

/// Puts the numbers of an axis on the other side of its line, or back. The line stays.
pub fn set_labels_across(model: &mut SequenceChartModel, axis: Axis, on: bool) -> Result<(), &'static str> {
    value_side(model, axis)?.labels_across = on;
    Ok(())
}

/// Turns the direction of the values round, or back.
pub fn set_reversed(model: &mut SequenceChartModel, axis: Axis, on: bool) -> Result<(), &'static str> {
    value_side(model, axis)?;
    match (model.kind, axis) {
        (k, Axis::Value) if k.is_xy() => model.scatter.invert_y = on,
        (k, Axis::Category) if k.is_xy() => model.scatter.invert_x = on,
        // Hanging from its axis and reversed are the same thing.
        (SequenceChartKind::Waterfall, _) => model.upside_down = on,
        _ => model.value_axis.reversed = on,
    }
    Ok(())
}

pub fn is_reversed(model: &SequenceChartModel, axis: Axis) -> bool {
    match (model.kind, axis) {
        (k, Axis::Value) if k.is_xy() => model.scatter.invert_y,
        (k, Axis::Category) if k.is_xy() => model.scatter.invert_x,
        (SequenceChartKind::Waterfall, Axis::Value) => model.upside_down,
        (_, Axis::Value) => model.value_axis.reversed,
        _ => false,
    }
}

/// The two places an axis can be dragged to, to light them up: the near one and the far one.
pub fn side_places(chart: &CompiledSequenceChart, axis: Axis) -> Option<[RectPtBaseline; 2]> {
    let a = chart.axes.iter().find(|a| a.axis == axis)?;
    let p = chart.plot_rect_pt;
    // Mostly outside the plot, so that a drop in its middle is none of the two.
    let (out, inside) = (36.0, 12.0);
    let column = |left: f64| RectPtBaseline { left, top: p.top, width: out + inside, height: p.height };
    let row = |top: f64| RectPtBaseline { left: p.left, top, width: p.width, height: out + inside };
    Some(if a.upright {
        [column(p.left - out), column(p.left + p.width - inside)]
    } else {
        [row(p.top + p.height - inside), row(p.top - out)]
    })
}

/// Where a dragged axis was dropped: `Some(far side)`, or `None` to leave it where it was.
pub fn side_at(chart: &CompiledSequenceChart, axis: Axis, x: f64, y: f64) -> Option<bool> {
    let holds = |r: &RectPtBaseline| x >= r.left && x <= r.left + r.width && y >= r.top && y <= r.top + r.height;
    side_places(chart, axis)?.iter().position(holds).map(|i| i == 1)
}

/// Whether a number of the axis, dropped here, is on the plot's side of the axis line.
pub fn labels_across_at(chart: &CompiledSequenceChart, axis: Axis, x: f64, y: f64) -> bool {
    let Some(a) = chart.axes.iter().find(|a| a.axis == axis) else { return false };
    let p = chart.plot_rect_pt;
    if a.upright {
        (x > a.at) == (a.at < p.left + p.width / 2.0)
    } else {
        (y < a.at) == (a.at > p.top + p.height / 2.0)
    }
}

/// The word for dividing by ten to the power of `pow`, where there is one.
pub fn unit_name(pow: u8) -> Option<&'static str> {
    match pow {
        3 => Some("Thousands"),
        6 => Some("Millions"),
        9 => Some("Billions"),
        12 => Some("Trillions"),
        _ => None,
    }
}

/// What to say after the unit changed: the heading is never touched by the program.
pub fn unit_note(pow: u8) -> String {
    let now = match unit_name(pow) {
        _ if pow == 0 => "in full numbers".into(),
        Some(name) => format!("in {}", name.to_lowercase()),
        None => {
            let by = 10f64.powi(pow.into());
            format!("divided by {}", tick_text(by, &[by], false))
        }
    };
    format!("Now {now}. Is the heading still right?")
}

/// Whether the chart shows amounts that could be counted in thousands. Percentages are never divided.
pub fn has_unit(model: &SequenceChartModel) -> bool {
    !(model.kind.is_clinical()
        || matches!(model.kind, SequenceChartKind::Gantt | SequenceChartKind::Map)
        || model.number_format == NumberFormatKind::Percent
        || model.kind.is_100_pct() && !model.kind.is_mekko())
}

/// Shows the numbers of a chart divided by ten to the power of `pow`. The sheet keeps them in full.
pub fn set_unit(model: &mut SequenceChartModel, pow: u8) -> Result<(), &'static str> {
    if pow > MAX_UNIT_POW {
        return Err(NOT_A_NUMBER);
    }
    if pow != 0 && !has_unit(model) {
        return Err(NO_UNIT);
    }
    model.unit_pow = pow;
    Ok(())
}

/// `Some(true)` for a chart in percent of its columns, `Some(false)` for one that could be, `None` for all others.
pub fn percent(model: &SequenceChartModel) -> Option<bool> {
    use SequenceChartKind::*;
    match model.kind {
        StackedColumn | StackedBar | MekkoAbsolute => Some(false),
        Stacked100Column | Stacked100Bar | Mekko => Some(true),
        _ => None,
    }
}

/// Switches between amounts and percent of the column. The sheet keeps its numbers.
pub fn set_percent(model: &mut SequenceChartModel, on: bool) -> Result<(), &'static str> {
    use SequenceChartKind::*;
    if percent(model).ok_or(NO_PERCENT)? != on {
        model.kind = match model.kind {
            StackedColumn => Stacked100Column,
            Stacked100Column => StackedColumn,
            StackedBar => Stacked100Bar,
            Stacked100Bar => StackedBar,
            MekkoAbsolute => Mekko,
            _ => MekkoAbsolute,
        };
        // A scale set in amounts means nothing in percent, and the other way round.
        let set = &mut model.value_axis;
        (set.min, set.max, set.step, model.held_axis, model.same_scale) = (None, None, None, None, None);
    }
    Ok(())
}

/// Adds the axis break of the chart or takes it away. False where the chart cannot have one.
pub fn set_break(model: &mut SequenceChartModel, map: &PlotMap, on: bool) -> bool {
    if !on {
        model.decorations.retain(|d| !matches!(d.kind, DecorationKind::AxisBreak { .. }));
        return true;
    }
    decorations::axis_break(model).is_some()
        || decorations::can_add(model, map).contains(&"axis_break") && decorations::add(model, map, "axis_break", None).is_some()
}

/// The axis whose title a shape of this chart is.
pub fn title_axis(chart_id: &str, shape_id: &str) -> Option<Axis> {
    match shape_id.strip_prefix(chart_id)? {
        "_vaxis_title" | "_ny" => Some(Axis::Value),
        "_caxis_title" | "_nx" => Some(Axis::Category),
        _ => None,
    }
}

/// Takes over the words typed on the title of an axis. False when the shape is no such title.
pub fn adopt_text(model: &mut SequenceChartModel, shape_id: &str, typed: &str) -> bool {
    let Some(axis) = title_axis(&model.chart_id, shape_id) else { return false };
    let typed = typed.trim();
    settings(model, axis).title_text = if typed == TITLE_PLACEHOLDER { String::new() } else { typed.into() };
    true
}

/// The numbers an axis has to show.
pub(crate) struct Numbers {
    /// What the automatic scale is made for, from its start to its end.
    pub start: f64,
    pub end: f64,
    /// What a scale set by hand must not cut off.
    pub need_low: f64,
    pub need_high: f64,
}

pub(crate) struct Fitted {
    pub min: f64,
    pub max: f64,
    pub ticks: Vec<f64>,
    /// Something set by hand did not hold the numbers, and was stretched or left out.
    pub grown: bool,
}

/// The scale with what was set by hand, grown where that does not hold the numbers.
pub(crate) fn fit(set: &AxisSettings, n: &Numbers) -> Fitted {
    if !set.has_scale() {
        let (min, max, ticks) = nice_ticks(n.start, n.end, 5);
        return Fitted { min, max, ticks, grown: false };
    }
    let sane = |v: &f64| v.is_finite() && v.abs() <= LARGEST;
    let slack = (n.end - n.start).abs().max(1.0) * 1e-9;
    let min = set.min.filter(|m| sane(m) && *m <= n.need_low + slack);
    let max = set.max.filter(|m| sane(m) && *m >= n.need_high - slack);
    // Ends that cross, as only a deck can say, count for nothing.
    let (min, max) = match (min, max) {
        (Some(a), Some(b)) if a >= b => (None, None),
        ends => ends,
    };
    let grown = set.min.is_some() && min.is_none() || set.max.is_some() && max.is_none();
    // An end that did not hold grows to the numbers, not back to zero.
    let start = min.unwrap_or(if set.min.is_some() { n.need_low } else { n.start });
    let end = max.unwrap_or(n.end);
    let end_of_span = if end - start > slack { end } else { start + 10.0 };
    let span = end_of_span - start;
    let step = set.step.filter(|s| sane(s) && *s > 0.0 && span / s <= MAX_TICKS).unwrap_or_else(|| {
        let ticks = nice_ticks(start, end_of_span, 5).2;
        ticks
            .get(1)
            .map(|t| t - ticks[0])
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or_else(|| if span.is_finite() && span > 0.0 { span } else { 1.0 })
    });
    let min = min.unwrap_or_else(|| (start / step + 1e-9).floor() * step);
    // The numbers are multiples of the step, also after a smallest value set by hand that is none.
    let first = (min / step - 1e-9).ceil() * step;
    let max = max.unwrap_or_else(|| first + ((end_of_span - first) / step - 1e-9).ceil().max(1.0) * step);
    // Only numbers that are all zero can bring both ends together.
    let max = if max > min { max } else { min + step };
    let count = ((max - first) / step + 1e-9).floor().clamp(-1.0, MAX_TICKS) as i64;
    // The smallest value has its own number, and a multiple that would touch it is left out.
    let multiples = (0..=count).map(|i| first + i as f64 * step).filter(|t| t - min > step / 3.0);
    let ticks = std::iter::once(min).chain(multiples).map(|t| if t.abs() < step * 1e-9 { 0.0 } else { t }).collect();
    Fitted { min, max, ticks, grown }
}

/// One axis with values, as drawn: what it runs over, and where on the slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AxisMap {
    pub axis: Axis,
    pub min: f64,
    pub max: f64,
    pub ticks: Vec<f64>,
    pub brk: Option<BreakSpan>,
    pub log: bool,
    /// The axis stands, so its values go up or down the slide.
    pub upright: bool,
    /// Slide position of `min` and of `max` along the axis, and of the axis line across it.
    pub from: f64,
    pub to: f64,
    pub at: f64,
    /// Something set by hand did not hold the numbers.
    pub grown: bool,
    /// What the automatic scale is made for, from its start to its end.
    pub numbers: (f64, f64),
    /// The lowest and the highest number that a scale set by hand must still hold.
    pub need: (f64, f64),
    /// The ticks as the slide writes them, also while it shows none.
    pub texts: Vec<String>,
}

impl AxisMap {
    /// The value at a point on the slide, also beyond both ends of the axis.
    pub fn value(&self, x: f64, y: f64) -> f64 {
        let along = if self.upright { y } else { x };
        let share = (along - self.from) / (self.to - self.from);
        if self.log {
            self.min * (self.max / self.min).powf(share)
        } else {
            self.scale().value(share)
        }
    }

    /// Where a value lies on the axis line.
    pub fn point(&self, value: f64) -> (f64, f64) {
        let share = if self.log { (value / self.min).ln() / (self.max / self.min).ln() } else { self.scale().frac(value) };
        let along = self.from + share * (self.to - self.from);
        if self.upright {
            (self.at, along)
        } else {
            (along, self.at)
        }
    }

    /// The distance between the numbers, 0 on a log axis. The first can be nearer to the second, after a smallest
    /// value set by hand, so the last two say it.
    // lean: a largest value set by hand that leaves one multiple only reads a little off.
    pub fn step(&self) -> f64 {
        match self.ticks[..] {
            [.., a, b] if !self.log => b - a,
            _ => 0.0,
        }
    }

    fn scale(&self) -> Scale {
        Scale { min: self.min, max: self.max, brk: self.brk }
    }
}

/// A number at an axis that was set by hand or counts in thousands: with as many decimals as its steps need.
pub(crate) fn tick_text(value: f64, ticks: &[f64], decimal_comma: bool) -> String {
    let is_exact = |d: &i32| ticks.iter().map(|t| t * 10f64.powi(*d)).all(|t| (t - t.round()).abs() < 1e-6 * t.abs().max(1.0));
    let decimals = (0..6).find(is_exact).unwrap_or(6);
    format_metric(Some(value), &FormatMetricOptions { prefix: None, suffix: None, decimals: Some(decimals), show_sign: Some(false), decimal_comma })
}

fn has_scale_on(kind: SequenceChartKind, axis: Axis) -> bool {
    let has_values = !(kind.is_pie() || kind.is_clinical() || matches!(kind, SequenceChartKind::Gantt | SequenceChartKind::Map));
    has_values && (axis == Axis::Value || kind.is_xy())
}

/// Whether the chart has something that grows from zero.
pub fn has_bars(model: &SequenceChartModel, data: &SequenceData) -> bool {
    !model.kind.is_xy() && (model.kind.is_stacked() || (0..data.series.len()).any(|s| model.plot_type(s, s, data.series.len()) != SeriesPlotType::Line))
}

fn settings(model: &mut SequenceChartModel, axis: Axis) -> &mut AxisSettings {
    match axis {
        Axis::Value => &mut model.value_axis,
        Axis::Category => &mut model.category_axis,
    }
}

/// Sets one value of a scale, in full numbers, or gives it back to the program with `None`. A chart that shared its
/// scale with others is on its own from then on.
pub fn set_scale(model: &mut SequenceChartModel, data: &SequenceData, axis: Axis, part: ScaleValue, value: Option<f64>) -> Result<(), &'static str> {
    if !has_scale_on(model.kind, axis) {
        return Err(NO_AXIS);
    }
    if let Some(v) = value {
        if !(v.is_finite() && v.abs() <= LARGEST) {
            return Err(NOT_A_NUMBER);
        }
        let set = settings(model, axis).clone();
        let is_log = model.kind.is_xy() && if axis == Axis::Value { model.scatter.log_y } else { model.scatter.log_x };
        if is_log && (part == ScaleValue::Step || v <= 0.0) {
            return Err(LOG_SCALE);
        }
        match part {
            ScaleValue::Step => {
                if v <= 0.0 {
                    return Err(STEP_NOT_ABOVE_ZERO);
                }
                let chart = compile_sequence_chart(model, data, None);
                if chart.axes.iter().any(|a| a.axis == axis && !a.log && (a.max - a.min) / v > MAX_TICKS) {
                    return Err(TOO_MANY_TICKS);
                }
            }
            ScaleValue::Min if set.max.is_some_and(|max| v >= max) => return Err(ENDS_CROSSED),
            ScaleValue::Max if set.min.is_some_and(|min| v <= min) => return Err(ENDS_CROSSED),
            ScaleValue::Min | ScaleValue::Max => {
                let is_cut = if part == ScaleValue::Min { v > 0.0 } else { v < 0.0 };
                if is_cut && has_bars(model, data) && decorations::axis_break(model).is_none() {
                    let can_break = !(model.kind.is_100_pct() || model.kind == SequenceChartKind::Area);
                    return Err(if can_break { NEEDS_BREAK } else { BARS_FROM_ZERO });
                }
            }
        }
    }
    let set = settings(model, axis);
    *match part {
        ScaleValue::Min => &mut set.min,
        ScaleValue::Max => &mut set.max,
        ScaleValue::Step => &mut set.step,
    } = value;
    (model.same_scale, model.held_axis) = (None, None);
    Ok(())
}

/// Gives several charts one scale, the smallest round one that holds all their numbers, and notes on each that it shares
/// it under `group`. Call it again for the whole group after a number changed.
pub fn share_scale(charts: &mut [(SequenceChartModel, SequenceData)], group: &str) -> Result<(), &'static str> {
    let kinds: Vec<SequenceChartKind> = charts.iter().map(|(m, _)| m.kind).collect();
    if kinds.is_empty() || !kinds.iter().all(|k| has_scale_on(*k, Axis::Value)) {
        return Err(NO_AXIS);
    }
    let is_percent = kinds[0].is_100_pct();
    let logs = |m: &SequenceChartModel| (m.kind.is_xy() && m.scatter.log_y, m.kind.is_xy() && m.scatter.log_x);
    if kinds.iter().any(|k| k.is_100_pct() != is_percent) || charts.iter().any(|(m, _)| logs(m) != logs(&charts[0].0)) {
        return Err(MIXED_COUNT);
    }
    let shared: Vec<Axis> = [Axis::Value, Axis::Category].into_iter().filter(|a| kinds.iter().all(|k| has_scale_on(*k, *a))).collect();
    let mut scales = Vec::new();
    // Percent charts run from 0 to 100 as they are.
    for &axis in shared.iter().filter(|_| !is_percent) {
        let own = charts.iter().filter_map(|(model, data)| {
            let mut free = model.clone();
            *settings(&mut free, axis) = AxisSettings { min: None, max: None, step: None, ..settings(&mut free, axis).clone() };
            free.held_axis = None;
            compile_sequence_chart(&free, data, None).axes.into_iter().find(|a| a.axis == axis)
        });
        let all: Vec<AxisMap> = own.collect();
        let start = all.iter().map(|a| a.numbers.0).fold(f64::INFINITY, f64::min);
        let end = all.iter().map(|a| a.numbers.1).fold(f64::NEG_INFINITY, f64::max);
        let Some(first) = all.first() else { continue };
        if first.log {
            let low = all.iter().map(|a| a.min).fold(f64::INFINITY, f64::min);
            let high = all.iter().map(|a| a.max).fold(f64::NEG_INFINITY, f64::max);
            scales.push((axis, low, high, None));
        } else {
            let (min, max, ticks) = nice_ticks(start, end, 5);
            let step = ticks.get(1).map(|t| t - ticks[0]).filter(|s| s.is_finite() && *s > 0.0);
            scales.push((axis, min, max, step));
        }
    }
    for (model, _) in charts.iter_mut() {
        for &(axis, min, max, step) in &scales {
            let set = settings(model, axis);
            (set.min, set.max, set.step) = (Some(min), Some(max), step);
        }
        (model.same_scale, model.held_axis) = (Some(group.into()), None);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::decorations::{Decoration, DecorationKind};
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, CompiledSequenceChart, CompiledShape, LabelContentMode, NumberFormatKind, SequenceChartKind, SequenceChartModel, SequenceData};
    use crate::style::Look;
    use cc_datasheet::EvalValue;
    use SequenceChartKind::*;

    /// Every kind of chart with a value axis.
    pub(crate) const WITH_AXIS: [SequenceChartKind; 15] = [StackedColumn, StackedBar, Stacked100Column, Stacked100Bar, ClusteredColumn, ClusteredBar, Line, Area, Combo, Waterfall, WaterfallBar, Mekko, MekkoAbsolute, Scatter, Bubble];

    pub(crate) fn chart(kind: SequenceChartKind) -> (SequenceChartModel, SequenceData) {
        let bounds = RectPtBaseline { left: 36.0, top: 96.0, width: 560.0, height: 360.0 };
        (SequenceChartModel::new("c", kind, bounds), extract_series_from_datasheet(&starter_datasheet("s", kind)))
    }

    /// Every other series below zero; in a scatter every other point.
    fn below_zero(mut data: SequenceData) -> SequenceData {
        data.series.iter_mut().skip(1).step_by(2).flat_map(|s| &mut s.values).for_each(|v| *v = -*v);
        data.rows.iter_mut().skip(1).step_by(2).for_each(|row| row.get_mut(2).into_iter().for_each(|cell| scaled(cell, -1.0)));
        data
    }

    fn scaled(cell: &mut EvalValue, by: f64) {
        if let EvalValue::Number(v) = cell {
            *v *= by;
        }
    }

    /// All numbers of the sheet multiplied by `by`.
    fn times(mut data: SequenceData, by: f64) -> SequenceData {
        data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= by);
        data.rows.iter_mut().skip(1).for_each(|row| row.get_mut(2).into_iter().for_each(|cell| scaled(cell, by)));
        data
    }

    pub(crate) fn draw(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
        compile_sequence_chart(model, data, None)
    }

    pub(crate) fn value_axis(chart: &CompiledSequenceChart) -> &AxisMap {
        chart.axes.iter().find(|a| a.axis == Axis::Value).expect("a value axis")
    }

    fn with_break(mut model: SequenceChartModel) -> SequenceChartModel {
        let kind = DecorationKind::AxisBreak { lo: 10.0, hi: 40.0, keep: 0.5, style: crate::decorations::BreakStyle::Wavy };
        model.decorations.push(Decoration { id: 1, kind });
        model
    }

    fn set(model: &mut SequenceChartModel, data: &SequenceData, part: ScaleValue, value: Option<f64>) -> Result<(), &'static str> {
        set_scale(model, data, Axis::Value, part, value)
    }

    #[test]
    fn after_a_smallest_value_by_hand_the_numbers_are_multiples_of_the_step() {
        let (plain, data) = chart(StackedColumn);
        let at = |min: f64| {
            let mut model = with_break(plain.clone());
            set(&mut model, &data, ScaleValue::Min, Some(min)).unwrap();
            set(&mut model, &data, ScaleValue::Step, Some(50.0)).unwrap();
            let chart = draw(&model, &data);
            let map = value_axis(&chart).clone();
            assert_eq!(map.step(), 50.0);
            assert_eq!(map.max % 50.0, 0.0);
            map.ticks
        };
        assert_eq!(at(80.0)[..3], [80.0, 100.0, 150.0]);
        assert_eq!(at(90.0)[..3], [90.0, 150.0, 200.0], "100 would touch the number at the end");
        assert_eq!(at(100.0)[..3], [100.0, 150.0, 200.0]);
    }

    #[test]
    fn a_log_axis_takes_ends_above_zero_and_no_step() {
        let (mut model, data) = chart(Scatter);
        model.scatter.log_y = true;
        let auto = value_axis(&draw(&model, &data)).clone();
        assert_eq!(set(&mut model, &data, ScaleValue::Step, Some(10.0)), Err(LOG_SCALE));
        assert_eq!(set(&mut model, &data, ScaleValue::Min, Some(0.0)), Err(LOG_SCALE));
        set(&mut model, &data, ScaleValue::Min, Some(auto.min / 10.0)).unwrap();
        set(&mut model, &data, ScaleValue::Max, Some(auto.max * 10.0)).unwrap();
        let drawn = draw(&model, &data);
        let a = value_axis(&drawn);
        assert_eq!((a.min, a.max, a.log, a.grown), (auto.min / 10.0, auto.max * 10.0, true, false));
        assert!(a.ticks.iter().all(|t| *t >= a.min && *t <= a.max) && a.ticks.len() > 1);
    }

    #[test]
    fn each_value_of_a_scale_can_be_set_on_its_own_and_given_back() {
        for kind in WITH_AXIS {
            for (is_below, variant) in [false, true].into_iter().flat_map(|b| ["plain", "break", "reversed"].map(|v| (b, v))) {
                let (mut model, data) = chart(kind);
                match variant {
                    "break" => model = with_break(model),
                    "reversed" => set_reversed(&mut model, Axis::Value, true).unwrap(),
                    _ => {}
                }
                let data = if is_below { below_zero(data) } else { data };
                let auto = draw(&model, &data);
                let a = value_axis(&auto).clone();
                let room = a.max - a.min;
                for (part, value) in [(ScaleValue::Min, a.min - room), (ScaleValue::Max, a.max + room), (ScaleValue::Step, room / 2.0)] {
                    let mut m = model.clone();
                    set(&mut m, &data, part, Some(value)).unwrap();
                    let chart = draw(&m, &data);
                    let b = value_axis(&chart);
                    let got = match part {
                        ScaleValue::Min => b.min,
                        ScaleValue::Max => b.max,
                        ScaleValue::Step => b.ticks[1] - b.ticks[0],
                    };
                    assert!((got - value).abs() < 1e-9, "{kind:?} {variant} {part:?}: {got} instead of {value}");
                    assert!(!b.grown, "{kind:?} {variant} {part:?}");
                    set(&mut m, &data, part, None).unwrap();
                    assert_eq!(m, model, "{kind:?} {part:?}");
                    assert_eq!(draw(&m, &data), auto, "{kind:?}: automatic is the scale of before");
                }
            }
        }
    }

    #[test]
    fn a_scale_that_no_longer_holds_the_numbers_grows_and_says_so() {
        for kind in [StackedColumn, StackedBar, ClusteredColumn, Line, Area, Combo, Waterfall, MekkoAbsolute, Scatter, Bubble] {
            let (mut model, data) = chart(kind);
            let before = value_axis(&draw(&model, &data)).clone();
            set(&mut model, &data, ScaleValue::Max, Some(before.max)).unwrap();
            assert_eq!(draw(&model, &data).scale_note(), None, "{kind:?}");
            let grown = draw(&model, &times(data.clone(), 10.0));
            let after = value_axis(&grown);
            assert!(after.grown && after.max > before.max * 4.0, "{kind:?}: {} after {}", after.max, before.max);
            assert_eq!(grown.scale_note(), Some(GREW), "{kind:?}");
            // What was set stays for the day the numbers come back.
            assert_eq!(value_axis(&draw(&model, &data)).max, before.max, "{kind:?}");
            // The same at the other end. A share of a whole is never below zero.
            if kind.is_mekko() {
                continue;
            }
            let (mut model, data) = chart(kind);
            let low = times(data.clone(), -1.0);
            set(&mut model, &data, ScaleValue::Min, Some(before.min.min(0.0))).unwrap();
            let grown = draw(&model, &low);
            assert!(value_axis(&grown).grown && value_axis(&grown).min < 0.0, "{kind:?}");
        }
    }

    #[test]
    fn a_bar_begins_above_zero_only_with_a_break_and_a_line_without() {
        for kind in [StackedColumn, StackedBar, ClusteredColumn, ClusteredBar, Combo, Waterfall, WaterfallBar, MekkoAbsolute] {
            let (mut model, data) = chart(kind);
            assert_eq!(set(&mut model, &data, ScaleValue::Min, Some(10.0)), Err(NEEDS_BREAK), "{kind:?}");
            assert_eq!(model.value_axis.min, None, "{kind:?}");
        }
        let (mut area, data) = chart(Area);
        assert_eq!(set(&mut with_break(area.clone()), &data, ScaleValue::Min, Some(10.0)), Err(BARS_FROM_ZERO), "an area has no break");
        area.value_axis.min = Some(10.0);
        assert_eq!(value_axis(&draw(&area, &data)).min, 0.0, "a deck may say anything");

        for kind in [Line, Scatter, Bubble] {
            let (mut model, data) = chart(kind);
            set(&mut model, &data, ScaleValue::Min, Some(2.0)).unwrap();
            let chart = draw(&model, &data);
            assert_eq!((value_axis(&chart).min, value_axis(&chart).grown), (2.0, false), "{kind:?}");
        }

        for (kind, min) in [(StackedColumn, 100.0), (StackedBar, 100.0), (ClusteredColumn, 50.0), (Waterfall, 100.0)] {
            let (plain, data) = chart(kind);
            let mut model = with_break(plain);
            set(&mut model, &data, ScaleValue::Min, Some(min)).unwrap();
            let chart = draw(&model, &data);
            assert_eq!(value_axis(&chart).min, min, "{kind:?}");
            let plot = chart.plot_rect_pt;
            for bar in chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar") {
                let b = bar.bounds_pt;
                let is_inside = b.left >= plot.left - 0.01 && b.top >= plot.top - 0.01 && b.left + b.width <= plot.left + plot.width + 0.51 && b.top + b.height <= plot.top + plot.height + 0.51;
                assert!(is_inside, "{kind:?}: {} leaves the plot: {b:?} in {plot:?}", bar.cc_shape_id);
            }
            // It can be seen that the bars do not begin at zero.
            assert!(chart.fallback_geometry_shapes.iter().any(|s| s.role == "chart_deco_break"), "{kind:?}: no break mark");
            // Without the break the bars begin at zero again.
            model.decorations.clear();
            let chart = draw(&model, &data);
            assert_eq!((value_axis(&chart).min, value_axis(&chart).grown), (0.0, true), "{kind:?}");
        }
    }

    #[test]
    fn a_scale_is_checked_before_it_is_taken() {
        let (mut model, data) = chart(StackedColumn);
        for value in [f64::NAN, f64::INFINITY] {
            assert_eq!(set(&mut model, &data, ScaleValue::Max, Some(value)), Err(NOT_A_NUMBER));
        }
        for value in [0.0, -5.0] {
            assert_eq!(set(&mut model, &data, ScaleValue::Step, Some(value)), Err(STEP_NOT_ABOVE_ZERO));
        }
        assert_eq!(set(&mut model, &data, ScaleValue::Step, Some(1e-6)), Err(TOO_MANY_TICKS));
        set(&mut model, &data, ScaleValue::Max, Some(2000.0)).unwrap();
        assert_eq!(set(&mut model, &data, ScaleValue::Min, Some(2000.0)), Err(ENDS_CROSSED));
        for kind in [Pie, Doughnut, Gantt, ForestPlot, KaplanMeier] {
            let (mut model, data) = chart(kind);
            assert_eq!(set(&mut model, &data, ScaleValue::Max, Some(10.0)), Err(NO_AXIS), "{kind:?}");
            assert!(draw(&model, &data).axes.is_empty(), "{kind:?}");
        }
        assert_eq!(set_scale(&mut model, &data, Axis::Category, ScaleValue::Max, Some(9.0)), Err(NO_AXIS), "names have no scale");
        // A deck may say anything: the chart is still drawn, with no more ticks than a slide can show.
        for (min, max, step) in [(Some(f64::MAX), Some(-f64::MAX), None), (None, None, Some(1e-300)), (Some(-1e308), Some(1e308), None), (None, Some(-7.0), Some(-1.0))] {
            (model.value_axis.min, model.value_axis.max, model.value_axis.step) = (min, max, step);
            let chart = draw(&model, &data);
            let axis = value_axis(&chart);
            assert!(axis.max > axis.min && axis.ticks.len() <= 101, "{min:?} {max:?} {step:?}: {axis:?}");
            assert!(chart.fallback_geometry_shapes.iter().all(|s| s.bounds_pt.top.is_finite() && s.bounds_pt.height.is_finite()), "{min:?} {max:?} {step:?}");
        }
    }

    #[test]
    fn a_point_on_the_axis_reads_back_as_its_value() {
        for kind in WITH_AXIS {
            let (plain, data) = chart(kind);
            let mut large = plain.clone();
            large.start_in(Look::HOUSE);
            large.label_pt = Some(14.0);
            let mut set_by_hand = plain.clone();
            (set_by_hand.value_axis.min, set_by_hand.value_axis.max, set_by_hand.value_axis.step) = (Some(-50.0), Some(2000.0), Some(250.0));
            let mut turned = plain.clone();
            set_reversed(&mut turned, Axis::Value, true).unwrap();
            set_far_side(&mut turned, Axis::Value, true).unwrap();
            for model in [plain.clone(), large, with_break(plain), set_by_hand, turned] {
                let chart = draw(&model, &data);
                let axis = value_axis(&chart);
                for i in -2..=12 {
                    let v = axis.min + (axis.max - axis.min) * f64::from(i) / 10.0;
                    let (x, y) = axis.point(v);
                    assert!((axis.value(x, y) - v).abs() < 1e-6, "{kind:?}: {v} at {x} {y} reads {}", axis.value(x, y));
                }
                // A tick is where its gridline is drawn.
                for (i, &tick) in axis.ticks.iter().enumerate() {
                    let id = if kind.is_xy() { format!("c_gy_{i}") } else { format!("c_fb_grid_{i}") };
                    let Some(line) = chart.fallback_geometry_shapes.iter().find(|s| s.cc_shape_id == id) else { continue };
                    let (x0, y0, ..) = line.line_endpoints.unwrap();
                    let (x, y) = axis.point(tick);
                    let (drawn, told) = if axis.upright { (y0, y) } else { (x0, x) };
                    assert!((drawn - told).abs() < 0.01, "{kind:?}: tick {tick} drawn at {drawn}, told {told}");
                }
            }
        }
    }

    #[test]
    fn charts_share_one_scale_also_of_different_size_and_after_a_change() {
        let (a, d) = chart(ClusteredColumn);
        let (mut b, e) = chart(StackedColumn);
        b.bounds_pt.height = 200.0;
        let mut charts = vec![(a, d), (b, e)];
        let drawn = |charts: &[(SequenceChartModel, SequenceData)]| charts.iter().map(|(m, d)| { let c = draw(m, d); (c.axis_min, c.axis_max, c.axis_ticks.clone()) }).collect::<Vec<_>>();
        let own = drawn(&charts);
        assert_ne!(own[0], own[1]);
        share_scale(&mut charts, "g").unwrap();
        let shared = drawn(&charts);
        assert_eq!(shared[0], shared[1]);
        assert_eq!(shared[0].1, own[1].1, "the smallest that holds all numbers");
        assert!(charts.iter().all(|(m, _)| m.same_scale.as_deref() == Some("g")));
        // It stays common when a number changes.
        charts[0].1.series[0].values[0] = 5000.0;
        share_scale(&mut charts, "g").unwrap();
        let after = drawn(&charts);
        assert_eq!(after[0], after[1]);
        assert!(after[0].1 >= 5000.0 && charts.iter().all(|(m, d)| !value_axis(&draw(m, d)).grown));
        // Setting one of them free takes it out.
        let (m, d) = &mut charts[0];
        set(m, d, ScaleValue::Max, None).unwrap();
        assert_eq!((m.same_scale.clone(), charts[1].0.same_scale.as_deref()), (None, Some("g")));
    }

    #[test]
    fn charts_share_a_scale_only_when_they_count_the_same_way() {
        let (a, d) = chart(Stacked100Column);
        let (b, e) = chart(StackedColumn);
        let mut mixed = vec![(a.clone(), d), (b, e)];
        let before = mixed.clone();
        assert_eq!(share_scale(&mut mixed, "g"), Err(MIXED_COUNT));
        assert_eq!(mixed, before);
        let (pie, data) = chart(Pie);
        assert_eq!(share_scale(&mut [(pie, data)], "g"), Err(NO_AXIS));
        // Two scatters share both axes.
        let (first, data) = chart(Scatter);
        let mut two = vec![(first.clone(), data.clone()), (first, times(data, 10.0))];
        share_scale(&mut two, "g").unwrap();
        for axis in [Axis::Value, Axis::Category] {
            let ends: Vec<(f64, f64)> = two.iter().map(|(m, d)| draw(m, d).axes.iter().find(|a| a.axis == axis).map(|a| (a.min, a.max)).unwrap()).collect();
            assert_eq!(ends[0], ends[1], "{axis:?}");
        }
    }

    #[test]
    fn a_set_scale_is_saved_and_an_older_chart_loads() {
        let (mut model, _) = chart(StackedColumn);
        let old = serde_json::to_value(&model).unwrap();
        for key in ["value_axis", "category_axis", "same_scale", "unit_pow", "legend"] {
            assert!(old.get(key).is_none(), "{key}: an untouched chart is saved as before");
        }
        assert_eq!(serde_json::from_value::<SequenceChartModel>(old).unwrap(), model);
        (model.value_axis.min, model.value_axis.max, model.value_axis.step, model.same_scale) = (Some(-10.0), Some(2000.0), Some(500.0), Some("g".into()));
        model.category_axis.step = Some(3.0);
        (model.value_axis.far_side, model.value_axis.labels_across, model.value_axis.reversed, model.unit_pow) = (true, true, true, 3);
        let saved = serde_json::to_string(&model).unwrap();
        assert_eq!(serde_json::from_str::<SequenceChartModel>(&saved).unwrap(), model);
        let mut set_by_hand = chart(ClusteredColumn).0;
        set_by_hand.value_axis.max = Some(500.0);
        assert!(set_by_hand.needs_own_shapes(), "PowerPoint's own chart would choose its own scale");
    }

    const SWITCHES: [AxisSwitch; 5] = [AxisSwitch::Title, AxisSwitch::Labels, AxisSwitch::Marks, AxisSwitch::Gridlines, AxisSwitch::Line];

    #[test]
    fn a_switch_set_by_hand_wins_and_not_set_is_as_before() {
        for kind in WITH_AXIS {
            for look in [None, Some(Look::HOUSE)] {
                let (mut model, data) = chart(kind);
                if let Some(look) = look {
                    model.start_in(look);
                }
                let before = draw(&model, &data);
                for axis in [Axis::Value, Axis::Category] {
                    for switch in SWITCHES {
                        for on in [true, false] {
                            let mut m = model.clone();
                            set_switch(&mut m, axis, switch, Some(on)).unwrap();
                            assert_eq!(is_shown(&m, &data, axis, switch), on, "{kind:?} {axis:?} {switch:?} look {}", look.is_some());
                            set_switch(&mut m, axis, switch, None).unwrap();
                            assert_eq!(m, model);
                        }
                    }
                }
                assert_eq!(draw(&model, &data), before);
            }
        }
    }

    #[test]
    fn every_part_of_an_axis_has_a_name_and_a_title_covers_no_other_text() {
        for kind in WITH_AXIS {
            let (mut model, data) = chart(kind);
            for axis in [Axis::Value, Axis::Category] {
                for switch in SWITCHES {
                    set_switch(&mut model, axis, switch, Some(true)).unwrap();
                }
            }
            let drawn = draw(&model, &data);
            let shapes: Vec<_> = drawn.fallback_geometry_shapes.iter().chain(&drawn.overlay_shapes).collect();
            let mut ids: Vec<&str> = shapes.iter().map(|s| &*s.cc_shape_id).collect();
            ids.sort_unstable();
            assert!(ids.windows(2).all(|w| w[0] != w[1]), "{kind:?}: a name is used twice");
            for axis in [Axis::Value, Axis::Category] {
                let parts: Vec<AxisPart> = shapes.iter().filter_map(|s| axis_part(&model, &drawn, &s.cc_shape_id)).filter(|p| p.0 == axis).map(|p| p.1).collect();
                for wanted in ["Line", "Label", "Mark", "Gridline", "Title"] {
                    assert!(parts.iter().any(|p| format!("{p:?}").starts_with(wanted)), "{kind:?} {axis:?}: no {wanted} among {parts:?}");
                }
            }
            let frame = model.bounds_pt;
            for title in shapes.iter().filter(|s| s.role == "chart_axis_title") {
                let a = title.bounds_pt;
                assert!(a.left >= frame.left - 0.01 && a.top >= frame.top - 0.01 && a.left + a.width <= frame.left + frame.width + 0.01 && a.top + a.height <= frame.top + frame.height + 0.01, "{kind:?}: {} leaves the frame", title.cc_shape_id);
                for other in shapes.iter().filter(|s| s.text.as_deref().is_some_and(|t| !t.is_empty()) && s.cc_shape_id != title.cc_shape_id) {
                    let b = other.bounds_pt;
                    let is_apart = a.left + a.width <= b.left + 0.01 || b.left + b.width <= a.left + 0.01 || a.top + a.height <= b.top + 0.01 || b.top + b.height <= a.top + 0.01;
                    assert!(is_apart, "{kind:?}: {} covers {}: {a:?} {b:?}", title.cc_shape_id, other.cc_shape_id);
                }
            }
        }
    }

    #[test]
    fn a_line_begins_on_the_axis_or_half_a_column_beside_it() {
        let (mut model, data) = chart(Line);
        let ends = |m: &SequenceChartModel| {
            let c = draw(m, &data);
            let x: Vec<f64> = c.fallback_geometry_shapes.iter().filter(|s| s.cc_shape_id.starts_with("c_fb_mk_s0_")).map(|s| s.bounds_pt.left + s.bounds_pt.width / 2.0).collect();
            (c.plot_rect_pt, x[0], x[x.len() - 1], x.len())
        };
        let (plot, first, last, n) = ends(&model);
        assert!((first - plot.left - plot.width / n as f64 / 2.0).abs() < 0.01);
        set_switch(&mut model, Axis::Category, AxisSwitch::FromEdge, Some(true)).unwrap();
        assert!(is_shown(&model, &data, Axis::Category, AxisSwitch::FromEdge));
        let (plot_on, first_on, last_on, _) = ends(&model);
        assert!((first_on - plot_on.left).abs() < 0.01 && (last_on - plot_on.left - plot_on.width).abs() < 0.01, "{first_on} {last_on} in {plot_on:?}");
        assert!(last > 0.0);
        for s in &draw(&model, &data).overlay_shapes {
            let b = s.bounds_pt;
            assert!(b.left >= model.bounds_pt.left - 0.01 && b.left + b.width <= model.bounds_pt.left + model.bounds_pt.width + 0.01, "{}: {b:?}", s.cc_shape_id);
        }
        // A number at an end stays off the numbers of the axis.
        let c = draw(&model, &data);
        let labels = c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label");
        for label in labels {
            assert!(label.bounds_pt.left >= c.plot_rect_pt.left - 0.01, "{}: {:?}", label.cc_shape_id, label.bounds_pt);
        }
        let (mut columns, _) = chart(StackedColumn);
        assert_eq!(set_switch(&mut columns, Axis::Category, AxisSwitch::FromEdge, Some(true)), Err(NO_AXIS));
    }

    #[test]
    fn the_break_is_switched_on_and_off() {
        let (mut model, data) = chart(StackedColumn);
        let before = model.clone();
        let map = draw(&model, &data).map;
        assert!(set_break(&mut model, &map, true));
        assert!(crate::decorations::axis_break(&model).is_some());
        assert!(set_break(&mut model, &map, true), "once is enough");
        assert_eq!(model.decorations.len(), 1);
        assert!(set_break(&mut model, &map, false));
        assert_eq!(model.decorations, before.decorations);
        let (mut percent, data) = chart(Stacked100Column);
        let map = draw(&percent, &data).map;
        assert!(!set_break(&mut percent, &map, true));
    }

    #[test]
    fn an_axis_title_is_typed_on_the_slide_and_saved() {
        let (mut model, data) = chart(ClusteredColumn);
        set_switch(&mut model, Axis::Value, AxisSwitch::Title, Some(true)).unwrap();
        let text = |m: &SequenceChartModel, id: &str| draw(m, &data).overlay_shapes.into_iter().find(|s| s.cc_shape_id == id).and_then(|s| s.text);
        assert_eq!(text(&model, "c_vaxis_title").as_deref(), Some("Axis title"));
        assert!(adopt_text(&mut model, "c_vaxis_title", "  Sales  "));
        assert_eq!(text(&model, "c_vaxis_title").as_deref(), Some("Sales"));
        assert!(!adopt_text(&mut model, "c_title", "x"), "not a title of an axis");
        let loaded: SequenceChartModel = serde_json::from_str(&serde_json::to_string(&model).unwrap()).unwrap();
        assert_eq!(loaded, model);
    }

    fn inside_frame(model: &SequenceChartModel, chart: &CompiledSequenceChart, what: &str) {
        let f = model.bounds_pt;
        for s in chart.overlay_shapes.iter().chain(&chart.fallback_geometry_shapes).filter(|s| s.role != "chart_leader") {
            let b = s.bounds_pt;
            // The box of a number at the end of an axis under bars has always reached 2 pt over.
            assert!(b.left >= f.left - 2.5 && b.top >= f.top - 1.0 && b.left + b.width <= f.left + f.width + 2.5 && b.top + b.height <= f.top + f.height + 1.0, "{what}: {} leaves the frame: {b:?}", s.cc_shape_id);
        }
    }

    fn overlaps(a: RectPtBaseline, b: RectPtBaseline) -> bool {
        a.left < b.left + b.width - 0.01 && b.left < a.left + a.width - 0.01 && a.top < b.top + b.height - 0.01 && b.top < a.top + a.height - 0.01
    }

    fn ticks_of<'a>(model: &SequenceChartModel, chart: &'a CompiledSequenceChart, axis: Axis) -> Vec<&'a CompiledShape> {
        chart.overlay_shapes.iter().filter(|s| matches!(axis_part(model, chart, &s.cc_shape_id), Some((a, AxisPart::Label(_))) if a == axis)).collect()
    }

    fn bars(chart: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar" || s.role == "chart_fb_point")
    }

    #[test]
    fn a_value_axis_moves_to_the_far_side_and_its_numbers_to_the_other_side_of_the_line() {
        for kind in WITH_AXIS {
            let (model, data) = chart(kind);
            for (far, across) in [(true, false), (false, true), (true, true)] {
                let what = format!("{kind:?} far {far} across {across}");
                let mut m = model.clone();
                set_far_side(&mut m, Axis::Value, far).unwrap();
                set_labels_across(&mut m, Axis::Value, across).unwrap();
                let c = draw(&m, &data);
                let (a, plot) = (value_axis(&c).clone(), c.plot_rect_pt);
                let (low, high) = if a.upright { (plot.left, plot.left + plot.width) } else { (plot.top + plot.height, plot.top) };
                let at = if far { high } else { low };
                assert!((a.at - at).abs() < 0.01, "{what}: axis at {} instead of {at}", a.at);
                // Outward is away from the plot: left or down on the near side, right or up on the far one.
                let outward = if far == a.upright { 1.0 } else { -1.0 };
                let labels = ticks_of(&m, &c, Axis::Value);
                assert!(labels.len() > 1, "{what}");
                for label in &labels {
                    let b = label.bounds_pt;
                    let mid = if a.upright { b.left + b.width / 2.0 } else { b.top + b.height / 2.0 };
                    assert_eq!((mid - a.at) * outward > 0.0, !across, "{what}: {} at {mid} by an axis at {}", label.cc_shape_id, a.at);
                    for other in c.overlay_shapes.iter().filter(|s| s.role != "chart_axis_tick" && s.role != "chart_leader" && s.text.as_deref().is_some_and(|t| !t.is_empty())) {
                        assert!(!overlaps(b, other.bounds_pt), "{what}: {} covers {}", label.cc_shape_id, other.cc_shape_id);
                    }
                    if across {
                        assert!(bars(&c).all(|bar| !overlaps(b, bar.bounds_pt)), "{what}: {} covers a bar", label.cc_shape_id);
                    }
                }
                inside_frame(&m, &c, &what);
                set_far_side(&mut m, Axis::Value, false).unwrap();
                set_labels_across(&mut m, Axis::Value, false).unwrap();
                assert_eq!(m, model, "{what}");
            }
        }
        let (mut columns, _) = chart(StackedColumn);
        assert_eq!(set_far_side(&mut columns, Axis::Category, true), Err(NO_AXIS));
        assert_eq!(set_labels_across(&mut columns, Axis::Category, true), Err(NO_AXIS));
    }

    #[test]
    fn a_drop_beside_an_edge_takes_the_axis_there_and_elsewhere_puts_it_back() {
        for kind in [Line, StackedColumn, StackedBar, Scatter] {
            let (model, data) = chart(kind);
            let c = draw(&model, &data);
            let a = value_axis(&c);
            let [near, far] = side_places(&c, Axis::Value).expect("two places");
            let middle = |r: RectPtBaseline| (r.left + r.width / 2.0, r.top + r.height / 2.0);
            let (nx, ny) = middle(near);
            let (fx, fy) = middle(far);
            assert_eq!(side_at(&c, Axis::Value, nx, ny), Some(false), "{kind:?}");
            assert_eq!(side_at(&c, Axis::Value, fx, fy), Some(true), "{kind:?}");
            let p = c.plot_rect_pt;
            assert_eq!(side_at(&c, Axis::Value, p.left + p.width / 2.0, p.top + p.height / 2.0), None, "{kind:?}");
            // A label dropped on the plot side of the line, or on the other one.
            let inward = if a.upright { (a.at + 8.0, p.top + 20.0) } else { (p.left + 20.0, a.at - 8.0) };
            let outward = if a.upright { (a.at - 8.0, p.top + 20.0) } else { (p.left + 20.0, a.at + 8.0) };
            assert!(labels_across_at(&c, Axis::Value, inward.0, inward.1), "{kind:?}");
            assert!(!labels_across_at(&c, Axis::Value, outward.0, outward.1), "{kind:?}");
        }
    }

    #[test]
    fn a_reversed_axis_runs_the_other_way() {
        for kind in WITH_AXIS {
            let (model, data) = chart(kind);
            let before = draw(&model, &data);
            let was = value_axis(&before).clone();
            let mut m = model.clone();
            set_reversed(&mut m, Axis::Value, true).unwrap();
            assert!(is_reversed(&m, Axis::Value), "{kind:?}");
            let c = draw(&m, &data);
            let a = value_axis(&c);
            assert_eq!(a.ticks, was.ticks, "{kind:?}: the same numbers");
            assert!((a.to - a.from) * (was.to - was.from) < 0.0, "{kind:?}: the other way");
            for tick in &a.ticks {
                let p = a.point(*tick);
                assert!((a.value(p.0, p.1) - tick).abs() < 1e-6, "{kind:?}: {tick}");
            }
            // The drawing agrees with the axis: every number at its place.
            for (i, label) in ticks_of(&m, &c, Axis::Value).iter().enumerate() {
                let b = label.bounds_pt;
                let (mid, at) = if a.upright { (b.top + b.height / 2.0, a.point(a.ticks[i]).1) } else { (b.left + b.width / 2.0, a.point(a.ticks[i]).0) };
                assert!((mid - at).abs() < 0.6, "{kind:?}: label {i} at {mid}, its value at {at}");
            }
            let p = c.plot_rect_pt;
            for bar in bars(&c).filter(|s| s.role == "chart_fb_bar") {
                let b = bar.bounds_pt;
                assert!(b.left >= p.left - 0.6 && b.top >= p.top - 0.6 && b.left + b.width <= p.left + p.width + 0.6 && b.top + b.height <= p.top + p.height + 0.6, "{kind:?}: {} leaves the plot: {b:?} {p:?}", bar.cc_shape_id);
            }
            inside_frame(&m, &c, &format!("{kind:?} reversed"));
            set_reversed(&mut m, Axis::Value, false).unwrap();
            assert_eq!(m, model, "{kind:?}");
            assert_eq!(draw(&m, &data), before, "{kind:?}");
        }
    }

    #[test]
    fn percent_is_offered_for_stacked_columns_bars_and_marimekko() {
        for kind in crate::sequence::tests::ALL_KINDS {
            let (mut model, data) = chart(kind);
            let offered = matches!(kind, StackedColumn | StackedBar | Stacked100Column | Stacked100Bar | Mekko | MekkoAbsolute);
            let Some(is_percent) = percent(&model) else {
                assert!(!offered, "{kind:?}");
                assert_eq!(set_percent(&mut model, true), Err(NO_PERCENT), "{kind:?}");
                continue;
            };
            assert!(offered, "{kind:?}");
            let before = model.clone();
            set_percent(&mut model, !is_percent).unwrap();
            assert_eq!(percent(&model), Some(!is_percent), "{kind:?}");
            assert_eq!(draw(&model, &data).native.categories, data.categories);
            set_percent(&mut model, is_percent).unwrap();
            assert_eq!(model, before, "{kind:?}");
        }
        // A scale counted in amounts means nothing in percent.
        let (mut model, data) = chart(StackedColumn);
        set(&mut model, &data, ScaleValue::Max, Some(5000.0)).unwrap();
        set_percent(&mut model, true).unwrap();
        assert_eq!((model.value_axis.max, value_axis(&draw(&model, &data)).max), (None, 100.0));
    }

    /// What can be read on a chart, by the names of the shapes.
    fn texts(model: &SequenceChartModel, data: &SequenceData) -> std::collections::BTreeMap<String, String> {
        let c = draw(model, data);
        c.overlay_shapes.iter().filter_map(|s| Some((s.cc_shape_id.clone(), s.text.clone().filter(|t| !t.is_empty())?))).collect()
    }

    /// Every number of the sheet a thousand times as large.
    fn thousandfold(data: &SequenceData) -> SequenceData {
        let mut data = data.clone();
        data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= 1000.0);
        data.rows.iter_mut().skip(1).for_each(|row| row.iter_mut().skip(1).for_each(|cell| scaled(cell, 1000.0)));
        data
    }

    #[test]
    fn numbers_in_thousands_read_as_the_small_ones_did_and_the_sheet_keeps_them() {
        for kind in crate::sequence::tests::ALL_KINDS {
            // Neither a plan nor a clinical chart has amounts, and a 100% chart shows shares only.
            if !has_unit(&chart(kind).0) {
                let (mut model, _) = chart(kind);
                assert_eq!(set_unit(&mut model, 3), Err(NO_UNIT), "{kind:?}");
                continue;
            }
            let (model, data) = chart(kind);
            let large = thousandfold(&data);
            let kept = large.clone();
            let mut thousands = model.clone();
            set_unit(&mut thousands, 3).unwrap();
            assert_eq!(texts(&thousands, &large), texts(&model, &data), "{kind:?}");
            assert_eq!(large, kept, "{kind:?}: no number of the sheet changes");
            assert_eq!(draw(&thousands, &large).native.series.iter().map(|s| s.values.clone()).collect::<Vec<_>>(), draw(&model, &large).native.series.iter().map(|s| s.values.clone()).collect::<Vec<_>>(), "{kind:?}");
            set_unit(&mut thousands, 0).unwrap();
            assert_eq!(thousands, model, "{kind:?}");
        }
    }

    #[test]
    fn a_number_typed_on_a_label_is_read_as_it_is_shown() {
        let (mut model, data) = chart(ClusteredColumn);
        let data = thousandfold(&data);
        set_unit(&mut model, 3).unwrap();
        let map = draw(&model, &data).map;
        let id = crate::decorations::add(&mut model, &map, "value_line", None).unwrap();
        crate::decorations::adopt_text(&mut model, id, "Goal 25");
        let value = |m: &SequenceChartModel| match m.decorations[0].kind {
            DecorationKind::ValueLine { value, .. } => value,
            _ => unreachable!(),
        };
        assert_eq!(value(&model), 25_000.0);
        assert_eq!(texts(&model, &data).get(&crate::decorations::text_shape_id("c", id)).map(String::as_str), Some("Goal $25M"));
    }

    #[test]
    fn a_unit_has_a_name_where_there_is_one_and_asks_about_the_heading() {
        assert_eq!([0, 2, 3, 6, 9, 12].map(unit_name), [None, None, Some("Thousands"), Some("Millions"), Some("Billions"), Some("Trillions")]);
        assert_eq!(unit_note(3), "Now in thousands. Is the heading still right?");
        assert_eq!(unit_note(2), "Now divided by 100. Is the heading still right?");
        assert_eq!(unit_note(0), "Now in full numbers. Is the heading still right?");
        let (mut model, _) = chart(ClusteredColumn);
        assert_eq!(set_unit(&mut model, 13), Err(NOT_A_NUMBER));
    }

    #[test]
    fn the_limits_of_an_axis_are_told() {
        for kind in WITH_AXIS {
            let (plain, data) = chart(kind);
            for model in [plain.clone(), with_break(plain)] {
                for axis in draw(&model, &data).axes {
                    let (low, high) = axis.need;
                    assert!(low.is_finite() && high.is_finite() && low <= high, "{kind:?} {:?}: {low} {high}", axis.axis);
                    let span = (high - low).abs().max(high.abs()).max(1.0);
                    let grown = |part, value| {
                        let mut m = model.clone();
                        set_scale(&mut m, &data, axis.axis, part, Some(value)).ok()?;
                        draw(&m, &data).axes.iter().find(|a| a.axis == axis.axis).map(|a| a.grown)
                    };
                    // The ends may go up to the numbers and no further.
                    assert_ne!(grown(ScaleValue::Max, high), Some(true), "{kind:?} {:?}: {high}", axis.axis);
                    assert_ne!(grown(ScaleValue::Max, high - span / 100.0), Some(false), "{kind:?} {:?}: under {high}", axis.axis);
                    assert_ne!(grown(ScaleValue::Min, low), Some(true), "{kind:?} {:?}: {low}", axis.axis);
                    if low > 0.0 {
                        assert_ne!(grown(ScaleValue::Min, low + span / 100.0), Some(false), "{kind:?} {:?}: over {low}", axis.axis);
                    }
                }
            }
        }
        let need = |kind| value_axis(&draw(&chart(kind).0, &chart(kind).1)).need;
        assert_eq!(need(ClusteredColumn).0, 0.0, "columns begin at 0");
        assert!(need(Line).0 > 0.0, "a line need not");
    }

    #[test]
    fn percentages_are_never_divided() {
        let (mut model, data) = chart(Stacked100Column);
        model.label_content = LabelContentMode::Both;
        let plain = texts(&model, &data);
        model.unit_pow = 3;
        assert_eq!(texts(&model, &data), plain);
        assert!(!has_unit(&model));
        assert_eq!(set_unit(&mut model, 3), Err(NO_UNIT));
        set_unit(&mut model, 0).unwrap();
        let mut percent = chart(StackedColumn).0;
        percent.number_format = NumberFormatKind::Percent;
        assert_eq!(set_unit(&mut percent, 3), Err(NO_UNIT));
        assert!(has_unit(&chart(Mekko).0) && has_unit(&chart(StackedColumn).0) && has_unit(&chart(Pie).0));
    }

    #[test]
    fn switches_can_be_read_from_a_drawn_chart() {
        let (mut model, data) = chart(StackedColumn);
        set_switch(&mut model, Axis::Value, AxisSwitch::Marks, Some(true)).unwrap();
        let drawn = draw(&model, &data);
        set_switch(&mut model, Axis::Value, AxisSwitch::Marks, Some(false)).unwrap();
        assert!(is_shown_in(&model, &drawn, Axis::Value, AxisSwitch::Marks), "what was drawn, without drawing again");
        assert!(!is_shown_in(&model, &drawn, Axis::Value, AxisSwitch::Title));
    }

    #[test]
    fn the_numbers_of_an_axis_are_told_as_they_are_written() {
        for kind in WITH_AXIS {
            let (mut model, data) = chart(kind);
            set_switch(&mut model, Axis::Value, AxisSwitch::Labels, Some(true)).unwrap();
            let c = draw(&model, &data);
            for axis in c.axes.iter() {
                let written: Vec<String> = ticks_of(&model, &c, axis.axis).iter().map(|s| s.text.clone().unwrap()).collect();
                assert_eq!(axis.texts, written, "{kind:?} {:?}", axis.axis);
            }
            // Also when the slide shows none.
            set_switch(&mut model, Axis::Value, AxisSwitch::Labels, Some(false)).unwrap();
            let without = draw(&model, &data);
            assert_eq!(value_axis(&without).texts, value_axis(&c).texts, "{kind:?}");
        }
    }
}
