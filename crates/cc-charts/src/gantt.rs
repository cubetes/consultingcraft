//! Project plan: swimlanes, bars, milestones, brackets and shaded bands on a calendar, with table columns on both sides.
//!
//! Every row of the sheet is one item, and the number of the row is the id of its shapes and handles.

use crate::highlight::{readable, Highlight};
use crate::style::mix;
use crate::decorations::{bounds_of, decoration_of_shape, freeform, moved_to, text_shape_id, DecorationHandle, DASH};
use crate::labels::{one_d_solve, place_point_labels, OneDLabelItem, PointLabel, LABEL_PAD};
use crate::palette::{readable_on, text_on};
use crate::sequence::{
    extract_series_from_datasheet,
    attach_label, fit_text, free_chart, make_text_shape, text_width, title_shape, Arc, ChartOption, CompiledSequenceChart, CompiledShape,
    CompiledShapeKind, SequenceChartModel, SequenceData,
};
use cc_core::decimals::swap_dot_comma;
use cc_core::indicators::{CheckboxState, IndicatorState};
use cc_datasheet::{is_missing, Datasheet, EvalValue};
use cc_ooxml::persistence::RectPtBaseline;
use chrono::{Datelike, Days, Months, NaiveDate, TimeDelta, Weekday};
use serde::{Deserialize, Serialize};

/// The color part of the item in row `r` is `ITEM + r`.
pub const ITEM: usize = 2000;
/// What the "+ Add" popup offers.
pub const ADD_KINDS: [&str; 6] = ["gantt_bar", "gantt_chevron", "gantt_diamond", "gantt_triangle", "gantt_bracket", "gantt_band"];
/// The words of the Type column.
pub const TYPES: [&str; 6] = ["bar", "chevron", "diamond", "triangle", "bracket", "band"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeScale {
    Days,
    Weeks,
    #[default]
    Months,
    Quarters,
    Years,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GanttSettings {
    pub scale: TimeScale,
    /// The month the fiscal year starts in, 1 to 12.
    pub year_start: u32,
    pub weekends: bool,
    pub today: bool,
    pub milestone_lines: bool,
    /// First day of the calendar and the day after its last. Kept once something was moved on the slide, so that the rest
    /// stays where it is; before that the calendar fits the plan.
    pub range: Option<(NaiveDate, NaiveDate)>,
    /// The range was set by hand: it does not stretch, and shows only what lies in it.
    pub is_range_fixed: bool,
}

impl Default for GanttSettings {
    fn default() -> Self {
        Self { scale: TimeScale::Months, year_start: 1, weekends: true, today: true, milestone_lines: false, range: None, is_range_fixed: false }
    }
}

const FONT_PT: f64 = 9.0;
const SMALL_PT: f64 = 8.0;
const LINE_H: f64 = 14.0;
const TEXT_H: f64 = 12.0;
const TODAY_RGB: u32 = 0xDC2626;
/// How close to the start of a week, month and so on a dragged date jumps to it.
const SNAP_PT: f64 = 3.0;

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Day,
    Week,
    Month,
    Quarter,
    Year,
    /// The year the weeks are counted in. It starts on the Monday of week 1.
    IsoYear,
}

impl Unit {
    /// The first day of the unit this day is in. `year_start` is the first month of the fiscal year.
    fn start(self, day: NaiveDate, year_start: u32) -> NaiveDate {
        let month = day - Days::new(day.day0().into());
        let into_year = (day.month() + 12 - year_start) % 12;
        match self {
            Self::Day => day,
            Self::Week => day - Days::new(day.weekday().num_days_from_monday().into()),
            Self::Month => month,
            Self::Quarter => month - Months::new(into_year % 3),
            Self::Year => month - Months::new(into_year),
            Self::IsoYear => first_monday(day.iso_week().year()),
        }
    }

    /// The first day of the next unit.
    fn next(self, start: NaiveDate) -> NaiveDate {
        match self {
            Self::Day => start + Days::new(1),
            Self::Week => start + Days::new(7),
            Self::Month => start + Months::new(1),
            Self::Quarter => start + Months::new(3),
            Self::Year => start + Months::new(12),
            Self::IsoYear => first_monday(start.iso_week().year() + 1),
        }
    }

    fn label(self, start: NaiveDate, year_start: u32, is_upper: bool) -> String {
        match self {
            Self::Day => start.day().to_string(),
            Self::Week => format!("W{}", start.iso_week().week()),
            Self::Month => start.format(if is_upper { "%b %Y" } else { "%b" }).to_string(),
            Self::Quarter => format!("Q{}", (start.month() + 12 - year_start) % 12 / 3 + 1),
            Self::Year if year_start > 1 => format!("FY{:02}/{:02}", start.year() % 100, (start.year() + 1) % 100),
            Self::Year => start.year().to_string(),
            Self::IsoYear => start.iso_week().year().to_string(),
        }
    }
}

fn first_monday(iso_year: i32) -> NaiveDate {
    NaiveDate::from_isoywd_opt(iso_year, 1, Weekday::Mon).unwrap_or_default()
}

impl TimeScale {
    /// The unit of the scale and the one written above it.
    fn units(self) -> (Unit, Option<Unit>) {
        match self {
            Self::Days => (Unit::Day, Some(Unit::Month)),
            Self::Weeks => (Unit::Week, Some(Unit::IsoYear)),
            Self::Months => (Unit::Month, Some(Unit::Year)),
            Self::Quarters => (Unit::Quarter, Some(Unit::Year)),
            Self::Years => (Unit::Year, None),
        }
    }
}

/// A date written as 2026-04-01, or as the number a spreadsheet keeps for it.
fn date_of(cell: &EvalValue) -> Option<NaiveDate> {
    let date = match cell {
        EvalValue::Number(n) => excel_day_zero().checked_add_signed(TimeDelta::try_days(*n as i64)?)?,
        EvalValue::Text(t) => NaiveDate::parse_from_str(t.trim(), "%Y-%m-%d").ok()?,
        _ => return None,
    };
    is_sane(date).then_some(date)
}

/// The number a spreadsheet keeps for a date that the plan reads.
pub fn date_number(cell: &EvalValue) -> Option<f64> {
    date_of(cell).map(|date| (date - excel_day_zero()).num_days() as f64)
}

/// False for a cell in the start or end column of a plan with something in it that is neither a date it reads nor a sign
/// for none, such as a dash or "TBD".
pub fn reads_date(ds: &Datasheet, row: usize, col: usize) -> bool {
    let t = type_col(&extract_series_from_datasheet(ds));
    if row == 0 || !(t + 1..=t + 2).contains(&col) {
        return true;
    }
    match ds.get_eval(row, col) {
        EvalValue::Empty => true,
        EvalValue::Text(text) if is_missing(&text) => true,
        cell => date_of(&cell).is_some(),
    }
}

fn excel_day_zero() -> NaiveDate {
    NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default()
}

/// A slip of the keyboard must not draw a calendar of thousands of years.
fn is_sane(date: NaiveDate) -> bool {
    (1900..=2200).contains(&date.year())
}

/// Writes a date the way the cell had it. A formula that already gives this date stays.
fn set_date(ds: &mut Datasheet, row: usize, col: usize, date: NaiveDate) {
    let now = ds.get_eval(row, col);
    if date_of(&now) == Some(date) {
        return;
    }
    let raw = match now {
        EvalValue::Number(_) => (date - excel_day_zero()).num_days().to_string(),
        _ => date.to_string(),
    };
    ds.set_cell(row, col, raw);
}

fn text_at(data: &SequenceData, row: usize, col: usize) -> String {
    data.rows.get(row).and_then(|r| r.get(col)).map(|v| v.display_string(None).trim().to_string()).unwrap_or_default()
}

/// The Type column. Start, End and Label follow it; what stands before and after are columns of the table.
fn type_col(data: &SequenceData) -> usize {
    let width = data.rows.first().map_or(0, Vec::len);
    (1..width).find(|c| text_at(data, 0, *c).eq_ignore_ascii_case("type")).unwrap_or(1)
}

pub(crate) fn label_col(data: &SequenceData) -> usize {
    type_col(data) + 3
}

/// The widest piece of a bar that no milestone stands on.
fn free_piece(bar: RectPtBaseline, marks: impl Iterator<Item = RectPtBaseline>) -> RectPtBaseline {
    let end = bar.left + bar.width;
    let mut cuts: Vec<(f64, f64)> = marks.map(|m| (m.left, m.left + m.width)).filter(|m| m.1 > bar.left && m.0 < end).collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    cuts.push((end, end));
    let (mut from, mut best) = (bar.left, RectPtBaseline { width: 0.0, ..bar });
    for (left, right) in cuts {
        if left - from > best.width {
            best = RectPtBaseline { left: from, width: left - from, ..bar };
        }
        from = right.max(from);
    }
    best
}

fn has_ends(kind: &str) -> bool {
    !matches!(kind, "diamond" | "triangle")
}

struct Item {
    /// Its row in the sheet.
    id: u32,
    lane: usize,
    kind: &'static str,
    start: NaiveDate,
    /// The day after the last.
    end: NaiveDate,
    label: String,
}

fn item_of(data: &SequenceData, row: usize, lane: usize) -> Option<Item> {
    let t = type_col(data);
    let date = |col: usize| date_of(data.rows.get(row)?.get(col)?);
    let (start, last) = (date(t + 1)?, date(t + 2));
    let word = text_at(data, row, t).to_lowercase();
    let guess = if last.is_some() { "bar" } else { "diamond" };
    let kind = TYPES.into_iter().find(|k| *k == word).unwrap_or(guess);
    let end = last.filter(|_| has_ends(kind)).unwrap_or(start).max(start) + Days::new(1);
    Some(Item { id: row as u32, lane, kind, start, end, label: text_at(data, row, t + 3) })
}

struct Lane {
    name: String,
    rows: Vec<usize>,
}

/// Rows with the same activity share a lane, and a row without one belongs to the lane above it.
fn lanes_of(data: &SequenceData) -> Vec<Lane> {
    let mut lanes: Vec<Lane> = Vec::new();
    let mut now = 0;
    for (row, cells) in data.rows.iter().enumerate().skip(1) {
        if cells.iter().all(|c| c.display_string(None).trim().is_empty()) {
            continue;
        }
        let name = text_at(data, row, 0);
        if lanes.is_empty() || !name.is_empty() {
            now = lanes.iter().position(|l| l.name == name).unwrap_or(lanes.len());
        }
        match lanes.get_mut(now) {
            Some(lane) => lane.rows.push(row),
            None => lanes.push(Lane { name, rows: vec![row] }),
        }
    }
    lanes
}

struct Column {
    col: usize,
    head: String,
    left: f64,
    width: f64,
}

struct Chart {
    from: NaiveDate,
    /// The day after the last.
    to: NaiveDate,
    units: (Unit, Option<Unit>),
    year_start: u32,
    /// The lanes, as far as the calendar goes.
    body: RectPtBaseline,
    head_top: f64,
    lane_h: f64,
    lanes: Vec<Lane>,
    items: Vec<Item>,
    columns: Vec<Column>,
}

impl Chart {
    fn day_width(&self) -> f64 {
        self.body.width / self.number_of(self.to) as f64
    }

    /// How many days after the first one of the calendar.
    fn number_of(&self, day: NaiveDate) -> i64 {
        (day - self.from).num_days()
    }

    /// The day with this number, if there is one.
    fn day(&self, number: i64) -> Option<NaiveDate> {
        self.from.checked_add_signed(TimeDelta::try_days(number)?)
    }

    /// Where a day starts.
    fn x(&self, day: NaiveDate) -> f64 {
        self.body.left + self.number_of(day) as f64 * self.day_width()
    }

    /// The day that starts closest to `x`, or the start of a week, month and so on right beside it.
    fn day_at(&self, x: f64) -> NaiveDate {
        let lo = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or_default();
        let hi = NaiveDate::from_ymd_opt(2200, 12, 31).unwrap_or_default();
        let offset = ((x - self.body.left) / self.day_width()).round();
        let day = if offset.is_finite() {
            self.day(offset.clamp(-1e7, 1e7) as i64).unwrap_or(self.from)
        } else {
            self.from
        };
        let near = |b: &NaiveDate| (self.x(*b) - x).abs();
        let starts = self.cells(self.units.0, false).into_iter().map(|c| c.0).chain([self.to]);
        starts
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .filter(|b| near(b) <= SNAP_PT)
            .unwrap_or(day)
            .clamp(lo, hi)
    }

    /// First day, day after the last, and name of every unit on the calendar.
    fn cells(&self, unit: Unit, is_upper: bool) -> Vec<(NaiveDate, NaiveDate, String)> {
        const MAX_CALENDAR_CELLS: usize = 500;
        let span_days = (self.to - self.from).num_days().max(0) as u64;
        let approx_days = match unit {
            Unit::Day => 1,
            Unit::Week => 7,
            Unit::Month => 28,
            Unit::Quarter => 90,
            Unit::Year | Unit::IsoYear => 365,
        };
        let step = ((span_days / approx_days) as usize / MAX_CALENDAR_CELLS).saturating_add(1);
        let mut cells = Vec::new();
        let mut start = unit.start(self.from, self.year_start);
        while start < self.to {
            let next = if step == 1 {
                unit.next(start)
            } else {
                match unit {
                    Unit::Day => start.checked_add_days(Days::new(step as u64)),
                    Unit::Week => start.checked_add_days(Days::new(7 * step as u64)),
                    Unit::Month => start.checked_add_months(Months::new(step as u32)),
                    Unit::Quarter => start.checked_add_months(Months::new(3 * step as u32)),
                    Unit::Year | Unit::IsoYear => Some((0..step).fold(start, |d, _| unit.next(d))),
                }
                .unwrap_or(self.to)
            };
            cells.push((start.max(self.from), next.min(self.to), unit.label(start, self.year_start, is_upper)));
            if next <= start {
                break;
            }
            start = next;
        }
        cells
    }

    fn lane_middle(&self, lane: usize) -> f64 {
        self.body.top + (lane as f64 + 0.5) * self.lane_h
    }

    fn shows(&self, start: NaiveDate, end: NaiveDate) -> bool {
        start < self.to && end > self.from
    }

    /// Whether an item can be moved into this lane. Rows without an activity follow the one above, so a lane without a name
    /// takes no others, and a band runs through all lanes.
    fn takes(&self, item: &Item, lane: usize) -> bool {
        item.kind != "band" && self.lanes.get(lane).is_some_and(|l| !l.name.is_empty())
    }

    /// The end of the calendar unit closest to `x`.
    fn unit_at(&self, x: f64) -> NaiveDate {
        let day = self.day_at(x);
        let start = self.units.0.start(day, self.year_start);
        let next = self.units.0.next(start);
        if next - day < day - start { next } else { start }
    }

    /// Where an item is, as far as the calendar shows it.
    fn rect(&self, item: &Item) -> RectPtBaseline {
        let (left, right) = (self.x(item.start.max(self.from)), self.x(item.end.min(self.to)));
        let y = self.lane_middle(item.lane);
        let (left, right, half) = match item.kind {
            "band" => return RectPtBaseline { left, width: right - left, ..self.body },
            "bracket" => (left, right, 3.0),
            "bar" | "chevron" => (left, right, (self.lane_h * 0.28).min(9.0)),
            _ => {
                let (middle, r) = ((left + right) / 2.0, (self.lane_h * 0.22).min(6.5));
                // A milestone on the first or last day still fits on the calendar.
                // Not `clamp`, which panics on a calendar narrower than the milestone.
                let middle = middle.max(self.body.left + r).min(self.body.left + self.body.width - r);
                (middle - r, middle + r, r)
            }
        };
        RectPtBaseline { left, top: y - half, width: right - left, height: 2.0 * half }
    }
}

fn layout(model: &SequenceChartModel, data: &SequenceData, today: NaiveDate) -> Chart {
    let (set, frame) = (&model.gantt, model.bounds_pt);
    let year_start = set.year_start.clamp(1, 12);
    let units = set.scale.units();
    let lanes = lanes_of(data);
    let mut items: Vec<Item> =
        lanes.iter().enumerate().flat_map(|(i, l)| l.rows.iter().filter_map(move |r| item_of(data, *r, i))).collect();
    // Drawn last, a milestone on a bar stays in sight.
    items.sort_by_key(|i| !has_ends(i.kind));

    let kept = set.range.filter(|(a, b)| a < b && is_sane(*a) && is_sane(*b));
    let stretch = if set.is_range_fixed && kept.is_some() { &[][..] } else { &items[..] };
    let starts = stretch.iter().map(|i| i.start).chain(kept.map(|r| r.0));
    let ends = stretch.iter().map(|i| i.end).chain(kept.map(|r| r.1));
    let from = units.0.start(starts.min().unwrap_or(today), year_start);
    let to = units.0.next(units.0.start(ends.max().unwrap_or(today) - Days::new(1), year_start)).max(units.0.next(from));

    let t = type_col(data);
    let heads = data.rows.first().map_or(0, Vec::len);
    let shown = (0..t).chain(t + 4..heads).map(|c| (c, text_at(data, 0, c))).filter(|(c, head)| *c == 0 || !head.is_empty());
    let mut columns: Vec<Column> = shown
        .map(|(col, head)| {
            let texts = lanes.iter().map(|l| cell_of(data, l, col)).filter(|v| indicator_of(v).is_none());
            let widest = texts.map(|v| text_width(&v.display_string(None), FONT_PT)).fold(text_width(&head, SMALL_PT), f64::max);
            Column { col, head, left: 0.0, width: (widest + 14.0).clamp(30.0, 130.0) }
        })
        .collect();
    let room = frame.width - 16.0;
    let squeeze = (room * 0.5 / columns.iter().map(|c| c.width).sum::<f64>()).min(1.0);
    let mut left = frame.left + 8.0;
    let mut calendar_left = left;
    let calendar_w = room - squeeze * columns.iter().map(|c| c.width).sum::<f64>();
    for c in &mut columns {
        if c.col > t && calendar_left == left {
            left += calendar_w;
        }
        (c.left, c.width) = (left, c.width * squeeze);
        left += c.width;
        if c.col < t {
            calendar_left = left;
        }
    }

    let head_top = frame.top + 32.0;
    let top = head_top + if units.1.is_some() { 2.0 * LINE_H } else { LINE_H };
    let room = frame.top + frame.height - 4.0 - LINE_H - top;
    let count = lanes.len().max(1) as f64;
    let lane_h = (room / count).min(54.0);
    let body = RectPtBaseline { left: calendar_left + 6.0, top, width: calendar_w - 12.0, height: lane_h * count };
    let mut chart = Chart { from, to, units, year_start, body, head_top, lane_h, lanes, items, columns };
    chart.items = std::mem::take(&mut chart.items).into_iter().filter(|i| chart.shows(i.start, i.end)).collect();
    chart
}

/// What a lane shows in a column of the table: the first of its rows with something in it counts.
fn cell_of(data: &SequenceData, lane: &Lane, col: usize) -> EvalValue {
    let mut cells = lane.rows.iter().filter_map(|r| data.rows.get(*r)?.get(col));
    cells.find(|v| !v.display_string(None).trim().is_empty()).cloned().unwrap_or(EvalValue::Empty)
}

/// `3/4` is a Harvey ball, `[x]`, `[ ]` and `[-]` are a checkbox.
fn indicator_of(cell: &EvalValue) -> Option<IndicatorState> {
    let checkbox = |state| Some(IndicatorState::Checkbox { state });
    let text = match cell {
        EvalValue::Bool(done) => return checkbox(if *done { CheckboxState::Checked } else { CheckboxState::Empty }),
        EvalValue::Text(t) => t.trim().to_lowercase(),
        _ => return None,
    };
    match text.as_str() {
        "[x]" => checkbox(CheckboxState::Checked),
        "[ ]" | "[]" => checkbox(CheckboxState::Empty),
        "[-]" => checkbox(CheckboxState::Cross),
        _ => {
            let (filled, segments) = text.split_once('/')?;
            let (filled, segments) = (filled.trim().parse().ok()?, segments.trim().parse().ok()?);
            (filled <= segments && (2..=12).contains(&segments)).then(|| IndicatorState::harvey(filled, segments))
        }
    }
}

fn block(id: String, role: &str, bounds_pt: RectPtBaseline, rgb: u32) -> CompiledShape {
    CompiledShape { cc_shape_id: id, role: role.into(), bounds_pt, fill_rgb: Some(rgb), ..Default::default() }
}

fn line(id: String, role: &str, x: f64, top: f64, bottom: f64, rgb: u32, weight: f64, dash_style: Option<i32>) -> CompiledShape {
    CompiledShape {
        cc_shape_id: id,
        role: role.into(),
        kind: CompiledShapeKind::Line,
        bounds_pt: bounds_of(&[(x, top), (x, bottom)]),
        line_endpoints: Some((x, top, x, bottom)),
        line_rgb: Some(rgb),
        line_weight_pt: weight,
        dash_style,
        ..Default::default()
    }
}

/// Narrower weekends, as over a year, are a busy row of stripes that tell no days apart.
const MIN_WEEKEND_PT: f64 = 5.0;

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    compile_on(model, data, chrono::Local::now().date_naive())
}

pub(crate) fn compile_on(model: &SequenceChartModel, data: &SequenceData, today: NaiveDate) -> CompiledSequenceChart {
    let chart = layout(model, data, today);
    let (cid, frame, set, body) = (&model.chart_id, model.bounds_pt, &model.gantt, chart.body);
    let (right, bottom) = (body.left + body.width, body.top + body.height);
    let (style, ground) = (model.style(), model.ground());
    let mut under = vec![block(
        format!("{cid}_head"),
        "chart_time_head",
        RectPtBaseline { left: frame.left + 4.0, top: chart.head_top, width: frame.width - 8.0, height: body.top - chart.head_top },
        style.areas[0],
    )];
    let mut over = vec![title_shape(model)];

    // Behind everything: every other lane, the shaded bands, the weekends and the lines of the calendar.
    for i in (1..chart.lanes.len()).step_by(2) {
        let rect = RectPtBaseline { left: frame.left + 4.0, top: body.top + i as f64 * chart.lane_h, width: frame.width - 8.0, height: chart.lane_h };
        under.push(block(format!("{cid}_lane_{i}"), "chart_lane", rect, style.areas[1]));
    }
    let (bands, items): (Vec<&Item>, Vec<&Item>) = chart.items.iter().partition(|i| i.kind == "band");
    // With a highlight, that item has the accent and all else is grey.
    let color = |item: &Item, usual: u32| {
        let part = ITEM + item.id as usize;
        if model.highlight.is_none() {
            return model.part_colors.get(&part).copied().unwrap_or(usual);
        }
        match (model.is_lit(part, None), item.kind == "band") {
            (true, false) => style.accent,
            (true, true) => mix(ground, style.accent, 22),
            // A milestone is small and needs a grey that can be seen.
            (false, false) => readable(mix(ground, style.ink, if has_ends(item.kind) { 28 } else { 45 })),
            (false, true) => mix(ground, style.ink, 8),
        }
    };
    let mark = if model.highlight.is_some() { style.soft } else { style.total };
    // Its red must not be louder than what is highlighted.
    let today_rgb = if model.highlight.is_some() { style.soft } else { readable_on(TODAY_RGB, ground) };
    for band in &bands {
        let shape = block(format!("{cid}_deco_{}_item", band.id), "chart_item", chart.rect(band), color(band, style.areas[3]));
        under.push(CompiledShape { series_idx: Some(ITEM + band.id as usize), ..shape });
    }
    if set.weekends && 2.0 * chart.day_width() >= MIN_WEEKEND_PT {
        // One comb for all of them: a year has 52, and PowerPoint would be asked about each of them ten times a second.
        let mut comb = Vec::new();
        let mut saturday = Unit::Week.start(chart.from, 1) + Days::new(5);
        while saturday < chart.to {
            let (l, r) = (saturday.max(chart.from), (saturday + Days::new(2)).min(chart.to));
            if l < r {
                let (l, r) = (chart.x(l), chart.x(r));
                comb.extend([(l, body.top), (l, bottom), (r, bottom), (r, body.top)]);
            }
            saturday = saturday + Days::new(7);
        }
        if !comb.is_empty() {
            under.push(freeform(format!("{cid}_weekends"), "chart_weekend", comb, Some(style.areas[2])));
        }
    }

    let small = |id: String, role: &str, left: f64, top: f64, width: f64, text: String, rgb: u32, bold: bool, align: i32| {
        let rect = RectPtBaseline { left, top, width, height: LINE_H };
        make_text_shape(id, role, rect, text, rgb, SMALL_PT, bold, align, None, None)
    };
    let ticks = chart.cells(chart.units.0, false);
    let uppers = chart.units.1.map(|u| chart.cells(u, true)).unwrap_or_default();
    let tick_w = body.width / ticks.len() as f64;
    for (i, (from, to, text)) in uppers.iter().enumerate() {
        let (l, r) = (chart.x(*from), chart.x(*to));
        if i > 0 {
            under.push(line(format!("{cid}_gu_{i}"), "chart_gridline", l, chart.head_top, bottom, style.axis, 0.75, None));
        }
        if text_width(text, SMALL_PT) + 2.0 <= r - l {
            over.push(small(format!("{cid}_up_{i}"), "chart_time_upper", l, chart.head_top, r - l, text.clone(), style.ink, true, 2));
        }
    }
    if tick_w >= 4.0 {
        let widest = ticks.iter().map(|t| text_width(&t.2, SMALL_PT)).fold(0.0, f64::max) + 2.0;
        let every = (widest / tick_w).ceil().max(1.0) as usize;
        for (i, (from, to, text)) in ticks.iter().enumerate() {
            let (l, r) = (chart.x(*from), chart.x(*to));
            if i > 0 && tick_w >= LINE_H {
                under.push(line(format!("{cid}_g_{i}"), "chart_gridline", l, body.top, bottom, style.grid, 0.5, None));
            }
            if i % every == 0 {
                let w = (r - l).max(widest);
                let left = ((l + r - w) / 2.0).clamp(body.left, (right - w).max(body.left));
                let top = body.top - LINE_H;
                over.push(small(format!("{cid}_tick_{i}"), "chart_time_tick", left, top, w, text.clone(), style.soft, false, 2));
            }
        }
    }

    // The table on both sides.
    for c in &chart.columns {
        let (left, width) = (c.left + 4.0, c.width - 8.0);
        let are_marks = chart.lanes.iter().any(|l| indicator_of(&cell_of(data, l, c.col)).is_some());
        let align = if are_marks { 2 } else { 1 };
        let head = fit_text(&c.head, width, SMALL_PT);
        over.push(small(format!("{cid}_col_{}", c.col), "chart_column_head", left, body.top - LINE_H, width, head, style.ink, true, align));
        for (i, lane) in chart.lanes.iter().enumerate() {
            let (id, y) = (format!("{cid}_cell_{i}_{}", c.col), chart.lane_middle(i));
            let value = cell_of(data, lane, c.col);
            let square = |half: f64| RectPtBaseline { left: left + width / 2.0 - half, top: y - half, width: 2.0 * half, height: 2.0 * half };
            let outlined = |kind, half, rgb| CompiledShape {
                kind,
                line_rgb: Some(mark),
                line_weight_pt: 1.0,
                ..block(id.clone(), "chart_cell", square(half), rgb)
            };
            match indicator_of(&value) {
                Some(IndicatorState::HarveyBall { filled, segments }) => {
                    let is_full = filled == segments;
                    under.push(outlined(CompiledShapeKind::Oval, 6.0, if is_full { mark } else { ground }));
                    if filled > 0 && !is_full {
                        let end_deg = -90.0 + 360.0 * f64::from(filled) / f64::from(segments);
                        under.push(CompiledShape {
                            kind: CompiledShapeKind::Wedge,
                            arc: Some(Arc { start_deg: -90.0, end_deg, hole: 0.0 }),
                            ..block(format!("{id}_fill"), "chart_cell", square(6.0), mark)
                        });
                    }
                }
                Some(IndicatorState::Checkbox { state }) => under.push(CompiledShape {
                    text: Some(state.mark().into()),
                    text_rgb: Some(mark),
                    font_size_pt: FONT_PT,
                    bold: true,
                    align: 2,
                    ..outlined(CompiledShapeKind::Rect, 5.5, ground)
                }),
                None => {
                    let text = value.display_string(None);
                    let is_comma = model.decimal_comma && matches!(value, EvalValue::Number(_));
                    let text = fit_text(if is_comma { swap_dot_comma(&text) } else { text }.trim(), width, FONT_PT);
                    let rect = RectPtBaseline { left, top: y - LINE_H / 2.0, width, height: LINE_H };
                    let rgb = if c.col == 0 { style.ink } else { style.soft };
                    if !text.is_empty() || c.col == 0 {
                        over.push(make_text_shape(id, "chart_cell", rect, text, rgb, FONT_PT, c.col == 0, align, None, None));
                    }
                }
            }
        }
    }

    // The items, and the labels that fit in or right above them.
    let mut handles = Vec::new();
    let mut handle = |deco_id: u32, name: String, x: f64, y: f64, bounds_pt: RectPtBaseline| {
        handles.push(DecorationHandle { deco_id, handle: name, bounds_pt, dot_x_pt: x, dot_y_pt: y });
    };
    let mut taken = Vec::new();
    let mut waiting: Vec<(&Item, PointLabel)> = Vec::new();
    for item in &items {
        let (r, part) = (chart.rect(item), Some(ITEM + item.id as usize));
        let (l, t, e, b) = (r.left, r.top, r.left + r.width, r.top + r.height);
        let (cx, cy) = ((l + e) / 2.0, (t + b) / 2.0);
        let is_milestone = !has_ends(item.kind);
        if is_milestone && set.milestone_lines {
            under.push(line(format!("{cid}_deco_{}_line", item.id), "chart_milestone_line", cx, body.top, bottom, style.soft, 0.75, Some(DASH)));
            taken.push(RectPtBaseline { left: cx, width: 0.0, ..body });
        }
        let id = format!("{cid}_deco_{}_item", item.id);
        let shape = |points: Vec<(f64, f64)>, rgb: u32| freeform(id.clone(), "chart_item", points, Some(color(item, rgb)));
        let shape = match item.kind {
            "chevron" => {
                let d = (r.height * 0.45).min(r.width / 2.0);
                shape(vec![(l, t), (e - d, t), (e, cy), (e - d, b), (l, b), (l + d, cy)], style.gain)
            }
            "diamond" => shape(vec![(cx, t), (e, cy), (cx, b), (l, cy)], style.accent),
            "triangle" => shape(vec![(cx, t), (e, b), (l, b)], style.accent),
            "bracket" => CompiledShape {
                line_rgb: Some(color(item, style.soft)),
                line_weight_pt: 1.5,
                ..freeform(id.clone(), "chart_item", vec![(l, b), (l, t), (e, t), (e, b)], None)
            },
            _ => block(id.clone(), "chart_item", r, color(item, style.total)),
        };
        let inside_rgb = shape.fill_rgb.map(text_on);
        under.push(CompiledShape { series_idx: part, ..shape });

        let text = fit_text(&item.label, 150.0, FONT_PT);
        let w = text_width(&text, FONT_PT) + 4.0;
        let free = free_piece(r, items.iter().filter(|i| i.lane == item.lane && !has_ends(i.kind)).map(|i| chart.rect(i)));
        let mut own = |rect, rgb| {
            over.push(make_text_shape(text_shape_id(cid, item.id), "chart_item_label", rect, text.clone(), rgb, FONT_PT, false, 2, part, None));
        };
        let ink = model.lit_text(ITEM + item.id as usize, None, false).unwrap_or(style.ink);
        if !text.is_empty() {
            match item.kind {
                "bracket" => {
                    let left = (cx - w / 2.0).clamp(body.left, (right - w).max(body.left));
                    let rect = RectPtBaseline { left, top: t - TEXT_H - 1.0, width: w, height: TEXT_H };
                    own(rect, ink);
                    taken.push(rect);
                }
                "bar" | "chevron" if w + 8.0 <= free.width => own(free, inside_rgb.unwrap_or(0xFFFFFF)),
                _ => {
                    let (at, radius) = if is_milestone { ((cx, cy), r.width / 2.0) } else { ((e, cy), 0.0) };
                    waiting.push((item, PointLabel { anchor: at, radius, width: w, height: TEXT_H, priority: 0.0 }));
                }
            }
        }
        // Smaller by the space the solver adds, so that a label may stand right beside its item.
        let pad = (LABEL_PAD + 0.1).min(r.width / 2.0).min(r.height / 2.0);
        taken.push(RectPtBaseline { left: l + pad, top: t + pad, width: r.width - 2.0 * pad, height: r.height - 2.0 * pad });

        let grab = RectPtBaseline { left: l.min(cx - 5.0), top: cy - 9.0, width: r.width.max(10.0), height: 18.0 };
        if !is_milestone && item.start >= chart.from {
            handle(item.id, "start".into(), l, cy, RectPtBaseline { left: l - 6.0, width: 8.0, ..grab });
        }
        if !is_milestone && item.end <= chart.to {
            handle(item.id, "end".into(), e, cy, RectPtBaseline { left: e - 2.0, width: 8.0, ..grab });
        }
        handle(item.id, "move".into(), cx, cy, grab);
    }

    let today_x = (set.today && chart.from <= today && today < chart.to).then(|| (chart.x(today) + chart.x(today + Days::new(1))) / 2.0);
    if let Some(x) = today_x {
        under.push(line(format!("{cid}_today"), "chart_today", x, body.top, bottom, today_rgb, 1.25, Some(DASH)));
        taken.push(RectPtBaseline { left: x, width: 0.0, ..body });
    }
    let wanted: Vec<PointLabel> = waiting.iter().map(|w| w.1.clone()).collect();
    for ((item, label), spot) in waiting.into_iter().zip(place_point_labels(&wanted, &taken, &[], body)) {
        let id = text_shape_id(cid, item.id);
        let rect = attach_label(model, &id, spot, label.anchor, label.radius, &mut over);
        let text = fit_text(&item.label, 150.0, FONT_PT);
        let ink = model.lit_text(ITEM + item.id as usize, None, false).unwrap_or(style.ink);
        over.push(make_text_shape(id, "chart_seg_label", rect, text, ink, FONT_PT, false, 2, Some(ITEM + item.id as usize), Some(label.anchor)));
    }

    // Under the lanes: the names of the bands, and Today.
    let mut foot: Vec<(String, String, u32, f64, Option<usize>)> = Vec::new();
    for band in &bands {
        let (r, y) = (chart.rect(band), body.top + body.height / 2.0);
        let part = Some(ITEM + band.id as usize);
        if !band.label.is_empty() {
            let text = fit_text(&band.label, 150.0, SMALL_PT);
            let ink = model.lit_text(ITEM + band.id as usize, None, false).unwrap_or(style.ink);
            foot.push((text_shape_id(cid, band.id), text, ink, r.left + r.width / 2.0, part));
        }
        let (l, e) = (r.left, r.left + r.width);
        let grab = RectPtBaseline { left: l - 6.0, top: y - 9.0, width: 8.0, height: 18.0 };
        if band.start >= chart.from {
            handle(band.id, "start".into(), l, y, grab);
        }
        if band.end <= chart.to {
            handle(band.id, "end".into(), e, y, RectPtBaseline { left: e - 2.0, ..grab });
        }
        handle(band.id, "move".into(), (l + e) / 2.0, y, r);
    }
    foot.extend(today_x.map(|x| (format!("{cid}_today_txt"), "Today".to_string(), today_rgb, x, None)));
    let row: Vec<OneDLabelItem> = foot
        .iter()
        .map(|(id, text, _, x, _)| OneDLabelItem {
            id: id.clone(),
            desired_center: *x,
            size: text_width(text, SMALL_PT) + 4.0,
            seg_min: *x,
            seg_max: *x,
            anchor: *x,
        })
        .collect();
    for place in one_d_solve(&row, 2.0, f64::INFINITY, Some((body.left, right))) {
        let Some((id, text, rgb, _, part)) = foot.iter().find(|f| f.0 == place.id) else { continue };
        let rect = RectPtBaseline { left: place.start, top: bottom + 1.0, width: place.end - place.start, height: TEXT_H };
        over.push(make_text_shape(id.clone(), "chart_item_label", rect, text.clone(), *rgb, SMALL_PT, part.is_none(), 2, *part, None));
    }

    // Pulled onto the calendar, the dot at the start of a lane becomes a bar.
    for i in 0..chart.lanes.len() {
        let (x, y) = (body.left - 5.0, chart.lane_middle(i));
        handle(0, format!("new_{i}"), x, y, RectPtBaseline { left: x - 5.0, top: y - 7.0, width: 9.0, height: 14.0 });
    }
    // The first and the last day of the calendar are pulled at the ends of its header.
    for (name, x) in [("from", body.left), ("to", right)] {
        let y = chart.head_top + LINE_H / 2.0;
        handle(0, name.into(), x, y, RectPtBaseline { left: x - 6.0, top: y - 6.0, width: 12.0, height: 12.0 });
    }
    free_chart(model, body, over, under, handles)
}

/// The plan as it is drawn now. From here on the calendar stays where it is, so that one change does not move everything.
fn hold(model: &mut SequenceChartModel, ds: &Datasheet) -> (SequenceData, Chart) {
    let data = crate::sequence::extract_series_from_datasheet(ds);
    let chart = layout(&model.laid_out(), &data, chrono::Local::now().date_naive());
    if !chart.items.is_empty() {
        model.gantt.range = Some((chart.from, chart.to));
    }
    (data, chart)
}

/// Starts a range set by hand with the days that are on the calendar now.
pub fn keep_range(model: &mut SequenceChartModel, ds: &Datasheet) {
    hold(model, ds);
}

/// An item as a hand can move it. Its days count from the first one of the calendar, and places are points on the slide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanItem {
    row: u32,
    /// Its label, or else its activity.
    name: String,
    first_day: NaiveDate,
    /// How many of them the calendar shows.
    days: i64,
    /// Where the first day starts, and how wide each is.
    left: f64,
    per_day: f64,
    start: i64,
    /// The day after the last one. For a milestone it is the start.
    end: i64,
    has_end: bool,
    /// The calendar was set by hand and does not stretch.
    is_fixed: bool,
    lane: usize,
    lanes: usize,
    lane_top: f64,
    lane_height: f64,
    can_change_lane: bool,
    /// Those without a name, which take no items.
    closed_lanes: Vec<usize>,
}

/// Which of the two dates are worked out.
fn formulas(ds: &Datasheet, row: u32, t: usize) -> [bool; 2] {
    [t + 1, t + 2].map(|col| ds.get_raw(row as usize, col).trim().starts_with('='))
}

/// `None` when the calendar does not show this item.
pub fn plan_item(model: &SequenceChartModel, data: &SequenceData, id: u32) -> Option<PlanItem> {
    let (chart, zoom) = (layout(&model.laid_out(), data, chrono::Local::now().date_naive()), model.zoom());
    let item = chart.items.iter().find(|i| i.id == id)?;
    let (start, has_end) = (chart.number_of(item.start), has_ends(item.kind));
    Some(PlanItem {
        row: id,
        name: name_of(data, id as usize).unwrap_or_default(),
        first_day: chart.from,
        days: chart.number_of(chart.to),
        left: chart.body.left * zoom,
        per_day: chart.day_width() * zoom,
        start,
        end: if has_end { chart.number_of(item.end) } else { start },
        has_end,
        is_fixed: model.gantt.is_range_fixed,
        lane: item.lane,
        lanes: chart.lanes.len(),
        lane_top: chart.body.top * zoom,
        lane_height: chart.lane_h * zoom,
        can_change_lane: item.kind != "band",
        closed_lanes: (0..chart.lanes.len()).filter(|l| chart.lanes[*l].name.is_empty()).collect(),
    })
}

/// What a move did.
pub struct Moved {
    /// In another lane an item has another row.
    pub new_row: Option<u32>,
    /// "Pilot starts" and "19 Aug → 2 Sep".
    pub part: String,
    pub change: String,
    pub lost_formula: bool,
}

/// Gives an item its first day and the one after its last, counted from `first_day`, and another lane. The calendar has to
/// start on that day, or they were counted on another one. `None` when nothing changes, or else why it cannot be.
pub fn move_item(model: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, first_day: &str, (start, end): (i64, i64), lane: Option<usize>) -> Result<Option<Moved>, &'static str> {
    let (data, chart) = hold(model, ds);
    if chart.from.to_string() != first_day {
        return Err("The calendar of this plan has changed. Move the item again.");
    }
    let item = chart.items.iter().find(|i| i.id == id).ok_or("This item is not on the calendar any more.")?;
    let has_end = has_ends(item.kind);
    let end = if has_end { end } else { start.saturating_add(1) };
    let (start, end) = chart.day(start).zip(chart.day(end)).ok_or(TOO_FAR)?;
    let lane = lane.filter(|l| *l != item.lane);
    if (start, end, lane) == (item.start, item.end, None) {
        return Ok(None);
    }
    if lane.is_some_and(|l| !chart.takes(item, l)) {
        return Err("This item cannot go to that lane. A lane needs a name, and a band runs through all of them.");
    }
    let (t, name, one) = (type_col(&data), name_of(&data, id as usize).unwrap_or_default(), Days::new(1));
    let had = formulas(ds, id, t);
    let new_row = put(model, ds, &chart, item, t, (start, end), lane)?;
    let (part, change) = match lane {
        _ if start != item.start => (if has_end { format!("{name} starts") } else { name }, from_to(item.start, start)),
        Some(lane) if end == item.end => (name, format!("{} → {}", chart.lanes[item.lane].name, chart.lanes[lane].name)),
        _ => (format!("{name} ends"), from_to(item.end - one, end - one)),
    };
    Ok(Some(Moved { new_row, part, change, lost_formula: had != formulas(ds, new_row.unwrap_or(id), t) }))
}

/// `19 Aug → 2 Sep`, with the years when they are not the same.
fn from_to(was: NaiveDate, now: NaiveDate) -> String {
    let format = if was.year() == now.year() { "%-d %b" } else { "%-d %b %Y" };
    format!("{} → {}", was.format(format), now.format(format))
}

const TOO_FAR: &str = "A plan can show the years 1900 to 2200.";

/// Writes the first day of an item and the one after its last, and moves it to another lane, which gives it a new row.
fn put(model: &mut SequenceChartModel, ds: &mut Datasheet, chart: &Chart, item: &Item, t: usize, (start, end): (NaiveDate, NaiveDate), lane: Option<usize>) -> Result<Option<u32>, &'static str> {
    if end <= start {
        return Err("An item cannot end before it starts.");
    }
    if !is_sane(start) || !is_sane(end) {
        return Err(TOO_FAR);
    }
    // Out of sight, no mouse could get it back.
    if model.gantt.is_range_fixed && !chart.shows(start, end) {
        return Err("This is not on the calendar, which was set by hand. Pull the dots at the ends of its header to make it longer.");
    }
    let row = item.id as usize;
    set_date(ds, row, t + 1, start);
    if has_ends(item.kind) {
        set_date(ds, row, t + 2, end - Days::new(1));
        // A start that is worked out from the end has gone along.
        set_date(ds, row, t + 1, start);
    }
    Ok(lane.map(|lane| change_lane(model, ds, item.id, t, &chart.lanes[lane].name)))
}

/// Moves an item, one of its ends or an end of the calendar, or draws a new bar with the handle of a lane. The dates and
/// the lane change in the sheet. Gives the row of an item that is new there.
pub fn drag(model: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, handle: &str, x: f64, y: f64) -> Option<u32> {
    let (data, chart) = hold(model, ds);
    let (x, y) = (x / model.zoom(), y / model.zoom());
    let one = Days::new(1);
    if let Some(lane) = handle.strip_prefix("new_") {
        let (lane, start) = (chart.lanes.get(lane.parse::<usize>().ok()?)?, chart.day_at(x));
        let end = start.checked_add_days(one).unwrap_or(start);
        if model.gantt.is_range_fixed && !chart.shows(start, end) {
            return None;
        }
        append(ds, &data, &lane.name, "bar", start, chart.units.0);
        return Some(last_row(ds));
    }
    if let "from" | "to" = handle {
        let (unit, day) = (chart.units.0, chart.unit_at(x));
        let range = if handle == "from" {
            let prev = chart.to.checked_sub_days(one).unwrap_or(chart.to);
            (day.min(unit.start(prev, chart.year_start)), chart.to)
        } else {
            (chart.from, day.max(unit.next(chart.from)))
        };
        if is_sane(range.0) && is_sane(range.1) {
            (model.gantt.range, model.gantt.is_range_fixed) = (Some(range), true);
        }
        return None;
    }
    let item = chart.items.iter().find(|i| i.id == id)?;
    let (start, end) = match handle {
        "start" => (chart.day_at(x).min(item.end.checked_sub_days(one).unwrap_or(item.end)), item.end),
        "end" => (item.start, chart.day_at(x).max(item.start.checked_add_days(one).unwrap_or(item.start))),
        "move" => {
            let r = chart.rect(item);
            let start = chart.day_at(chart.x(item.start) + x - (r.left + r.width / 2.0));
            let months = (start.year() - item.start.year()) * 12 + start.month() as i32 - item.start.month() as i32;
            // From the 1st to the 1st: whole months stay whole, however many days they have.
            let end = if start.day() != item.start.day() {
                item.end.checked_add_signed(start - item.start).unwrap_or(item.end)
            } else if months >= 0 {
                item.end.checked_add_months(Months::new(months as u32)).unwrap_or(item.end)
            } else {
                item.end.checked_sub_months(Months::new(months.unsigned_abs())).unwrap_or(item.end)
            };
            // Three months after January 30 to 31 is April 30 to 30: a day is the least.
            (start, end.max(start.checked_add_days(one).unwrap_or(start)))
        }
        _ => return None,
    };
    let lane = (((y - chart.body.top) / chart.lane_h).max(0.0) as usize).min(chart.lanes.len().saturating_sub(1));
    let lane = Some(lane).filter(|l| handle == "move" && *l != item.lane && chart.takes(item, *l));
    put(model, ds, &chart, item, type_col(&data), (start, end), lane).ok().flatten()
}

/// Moves an item to a row of its own at the end of the sheet, and leaves behind what the table says about its old lane.
fn change_lane(model: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, t: usize, activity: &str) -> u32 {
    let new = last_row(ds) + 1;
    ds.set_cell(new as usize, 0, activity);
    for col in t..t + 4 {
        // A formula counts from its own row, so its result goes along.
        let raw = ds.get_raw(id as usize, col).to_string();
        let text = if raw.starts_with('=') { ds.get_eval(id as usize, col).display_string(None) } else { raw };
        ds.set_cell(new as usize, col, text);
    }
    remap_rows(model, |r| Some(if r == id { new } else { r }));
    remove(model, ds, id);
    last_row(ds)
}

/// Writes a new item under the last row, one unit of the calendar long.
fn append(ds: &mut Datasheet, data: &SequenceData, activity: &str, kind: &str, start: NaiveDate, unit: Unit) {
    let row = last_row(ds) as usize + 1;
    let t = type_col(data);
    ds.set_cell(row, 0, activity);
    ds.set_cell(row, t, kind[..1].to_uppercase() + &kind[1..]);
    set_date(ds, row, t + 1, start);
    if has_ends(kind) {
        set_date(ds, row, t + 2, unit.next(start) - Days::new(1));
    }
    ds.set_cell(row, t + 3, "New");
}

/// The last row with something in it, which is where a new item goes.
pub fn last_row(ds: &Datasheet) -> u32 {
    (0..ds.rows).rev().find(|r| (0..ds.cols).any(|c| !ds.get_raw(*r, c).trim().is_empty())).unwrap_or(0) as u32
}

/// Adds one of [`ADD_KINDS`] in the middle of the calendar, in the lane of the selected item or the last one.
pub fn add(model: &mut SequenceChartModel, ds: &mut Datasheet, kind: &str, selected: Option<usize>) {
    let Some(kind) = kind.strip_prefix("gantt_").and_then(|k| TYPES.into_iter().find(|t| *t == k)) else { return };
    let (data, chart) = hold(model, ds);
    let picked = chart.items.iter().find(|i| Some(ITEM + i.id as usize) == selected).map(|i| i.lane);
    let lane = chart.lanes.get(picked.unwrap_or(usize::MAX)).or(chart.lanes.last());
    let activity = if kind == "band" { "" } else { lane.map_or("New activity", |l| l.name.as_str()) };
    let middle = chart.from + Days::new((chart.to - chart.from).num_days() as u64 / 2);
    append(ds, &data, activity, kind, chart.units.0.start(middle, chart.year_start), chart.units.0);
}

/// Takes an item off the calendar. Its lane stays, with everything the table says about it.
pub fn remove(model: &mut SequenceChartModel, ds: &mut Datasheet, id: u32) {
    let (data, chart) = hold(model, ds);
    let (row, t) = (id as usize, type_col(&data));
    let Some(lane) = chart.lanes.iter().find(|l| l.rows.contains(&row)) else { return };
    // The first row gives a lane its place, so only the row right below can take over from it.
    let Some(&heir) = lane.rows.iter().find(|r| **r != row).filter(|r| **r <= row + 1) else {
        for col in t..t + 4 {
            ds.set_cell(row, col, "");
        }
        remap_rows(model, |r| (r != id).then_some(r));
        return;
    };
    for col in (1..t).chain(t + 4..ds.cols) {
        if ds.get_raw(heir, col).trim().is_empty() {
            let raw = ds.get_raw(row, col).to_string();
            ds.set_cell(heir, col, raw);
        }
    }
    // The rows below without an activity belong to this one.
    if lane.rows.contains(&(row + 1)) && ds.get_raw(row + 1, 0).trim().is_empty() {
        let name = ds.get_raw(row, 0).to_string();
        ds.set_cell(row + 1, 0, name);
    }
    ds.delete_row(row);
    remap_rows(model, |r| match r.cmp(&id) {
        std::cmp::Ordering::Less => Some(r),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(r - 1),
    });
}

/// Turns an item into another of the [`TYPES`].
pub fn set_type(model: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, kind: &str) {
    let (data, chart) = hold(model, ds);
    let Some(item) = chart.items.iter().find(|i| i.id == id).filter(|_| TYPES.contains(&kind)) else { return };
    let (row, t) = (id as usize, type_col(&data));
    ds.set_cell(row, t, kind[..1].to_uppercase() + &kind[1..]);
    if has_ends(kind) && date_of(&ds.get_eval(row, t + 2)).is_none() {
        ds.set_cell(row, t + 2, (chart.units.0.next(item.start) - Days::new(1)).to_string());
    }
}

/// The type of the item in a row; `None` when there is no item.
pub fn type_of(data: &SequenceData, id: u32) -> Option<&'static str> {
    item_of(data, id as usize, 0).map(|i| i.kind)
}

/// The label of the item in a row, or else its activity.
pub fn name_of(data: &SequenceData, row: usize) -> Option<String> {
    let item = item_of(data, row, 0)?;
    // The activity stands on the first row of its lane only.
    let activity = (0..=row).rev().map(|r| text_at(data, r, 0)).find(|a| !a.is_empty());
    Some(item.label).filter(|label| !label.is_empty()).or(activity)
}

/// Moves colors, the highlight and dragged labels along with their rows.
fn remap_rows(model: &mut SequenceChartModel, new_row: impl Fn(u32) -> Option<u32>) {
    let new_part = |part: usize| if part < ITEM { Some(part) } else { Some(ITEM + new_row((part - ITEM) as u32)? as usize) };
    model.part_colors = std::mem::take(&mut model.part_colors).into_iter().filter_map(|(part, rgb)| Some((new_part(part)?, rgb))).collect();
    model.tints = std::mem::take(&mut model.tints).into_iter().filter_map(|(part, tint)| Some((new_part(part)?, tint))).collect();
    model.highlight = model.highlight.and_then(|h| match h {
        Highlight::Series(part) if part >= ITEM => Some(Highlight::Series(ITEM + new_row((part - ITEM) as u32)? as usize)),
        _ => Some(h),
    });
    let offsets = std::mem::take(&mut model.manual_label_offsets);
    let cid = model.chart_id.clone();
    model.manual_label_offsets = offsets
        .into_iter()
        .filter_map(|(id, offset)| match decoration_of_shape(&id) {
            Some(row) => Some((text_shape_id(&cid, new_row(row)?), offset)),
            None => Some((id, offset)),
        })
        .collect();
}

pub(crate) fn follow_sheet(model: &mut SequenceChartModel, old: &SequenceData, new: &SequenceData) {
    // Activity, type and label tell a row from the others; its dates may change.
    let names = |d: &SequenceData| -> Vec<String> {
        let t = type_col(d);
        let mut names: Vec<String> = (0..d.rows.len()).map(|r| [0, t, t + 3].map(|c| text_at(d, r, c)).join("\t")).collect();
        while names.last().is_some_and(|n| n.trim().is_empty()) {
            names.pop();
        }
        names
    };
    let (old, new) = (names(old), names(new));
    remap_rows(model, |row| moved_to(&old, &new, row as usize).map(|r| r as u32));
}

pub(crate) fn options(model: &SequenceChartModel) -> Vec<ChartOption> {
    let set = &model.gantt;
    let option = |id, tip, choices: &[&'static str], selected| ChartOption { id, tip, choices: choices.to_vec(), selected };
    const YEARS: [&str; 12] = [
        "Year from Jan", "Year from Feb", "Year from Mar", "Year from Apr", "Year from May", "Year from Jun",
        "Year from Jul", "Year from Aug", "Year from Sep", "Year from Oct", "Year from Nov", "Year from Dec",
    ];
    vec![
        option("scale", "Scale", &["Days", "Weeks", "Months", "Quarters", "Years"], set.scale as usize),
        option("range", "First and last day. Pull the dots at the ends of the header to set them", &["Range fits plan", "Range by hand"], set.is_range_fixed as usize),
        option("year_start", "First month of the fiscal year", &YEARS, set.year_start.clamp(1, 12) as usize - 1),
        option("weekends", "Weekend shading", &["No weekends", "Weekends"], set.weekends as usize),
        option("today", "Line at today's date", &["No today", "Today"], set.today as usize),
        option("milestone_lines", "Lines through the milestones", &["No lines", "Lines"], set.milestone_lines as usize),
    ]
}

/// `choice` is one of [`options`].
pub(crate) fn set_option(model: &mut SequenceChartModel, id: &str, choice: usize) {
    let set = &mut model.gantt;
    match id {
        "scale" => {
            if let Some(scale) = [TimeScale::Days, TimeScale::Weeks, TimeScale::Months, TimeScale::Quarters, TimeScale::Years].get(choice).copied() {
                set.scale = scale;
                set.range = set.range.filter(|_| set.is_range_fixed);
            }
        }
        "range" => {
            set.is_range_fixed = choice == 1;
            set.range = set.range.filter(|_| set.is_range_fixed);
        }
        "year_start" => {
            if choice < 12 {
                set.year_start = choice as u32 + 1;
            }
        }
        "weekends" => set.weekends = choice == 1,
        "today" => set.today = choice == 1,
        _ => set.milestone_lines = choice == 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::{extract_series_from_datasheet, starter_datasheet, take_typed, CompiledShape, SequenceChartKind};
    use cc_ooxml::persistence::RectPtBaseline;

    const FRAME: RectPtBaseline = RectPtBaseline { left: 36.0, top: 96.0, width: 888.0, height: 360.0 };

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn sheet(rows: &[&[&str]]) -> Datasheet {
        let mut ds = Datasheet::new("s", rows.len(), rows[0].len());
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                ds.set_cell(r, c, *cell);
            }
        }
        ds
    }

    fn model() -> SequenceChartModel {
        let mut m = SequenceChartModel::new("c", SequenceChartKind::Gantt, FRAME);
        m.gantt.today = false;
        m
    }

    /// One bar in one lane, on this scale.
    fn plan(scale: TimeScale, year_start: u32, start: &str, end: &str) -> (SequenceChartModel, Datasheet) {
        let mut m = model();
        (m.gantt.scale, m.gantt.year_start) = (scale, year_start);
        (m, sheet(&[&["Activity", "Type", "Start", "End", "Label"], &["Lane", "Bar", start, end, "Bar"]]))
    }

    fn drawn(m: &SequenceChartModel, ds: &Datasheet) -> CompiledSequenceChart {
        compile_on(m, &extract_series_from_datasheet(ds), day("2026-08-15"))
    }

    fn all(c: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes)
    }

    fn find<'a>(c: &'a CompiledSequenceChart, id: &str) -> Option<&'a CompiledShape> {
        all(c).find(|s| s.cc_shape_id == id)
    }

    fn rect(c: &CompiledSequenceChart, id: &str) -> RectPtBaseline {
        find(c, id).unwrap_or_else(|| panic!("no {id}")).bounds_pt
    }

    /// The texts of one line of the calendar header, from left to right.
    fn texts(c: &CompiledSequenceChart, role: &str) -> Vec<String> {
        let mut hits: Vec<&CompiledShape> = all(c).filter(|s| s.role == role).collect();
        hits.sort_by(|a, b| a.bounds_pt.left.total_cmp(&b.bounds_pt.left));
        hits.iter().filter_map(|s| s.text.clone()).collect()
    }

    fn header(scale: TimeScale, year_start: u32, start: &str, end: &str) -> (Vec<String>, Vec<String>) {
        let (m, ds) = plan(scale, year_start, start, end);
        let c = drawn(&m, &ds);
        (texts(&c, "chart_time_upper"), texts(&c, "chart_time_tick"))
    }

    fn assert_near(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() < 1e-6, "{what}: {a} instead of {b}");
    }

    fn handle(c: &CompiledSequenceChart, id: u32, name: &str) -> DecorationHandle {
        c.handles.iter().find(|h| h.deco_id == id && h.handle == name).unwrap_or_else(|| panic!("no handle {name} of {id}")).clone()
    }

    /// Slide position of the first moment of a day.
    fn x_of(m: &SequenceChartModel, ds: &Datasheet, date: &str) -> f64 {
        layout(m, &extract_series_from_datasheet(ds), day("2026-08-15")).x(day(date))
    }

    /// Drags to `x` without leaving the lane.
    fn slide(m: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, name: &str, x: f64) -> Option<u32> {
        let y = drawn(m, ds).handles.iter().find(|h| h.deco_id == id && h.handle == name).map_or(0.0, |h| h.dot_y_pt);
        drag(m, ds, id, name, x, y)
    }

    /// Drops an item in another lane, at the same dates.
    fn drop_in(m: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, lane: usize) -> Option<u32> {
        let c = drawn(m, ds);
        let y = handle(&c, 0, &format!("new_{lane}")).dot_y_pt;
        drag(m, ds, id, "move", handle(&c, id, "move").dot_x_pt, y)
    }

    fn row(ds: &Datasheet, r: usize) -> Vec<&str> {
        (0..ds.cols).map(|c| ds.get_raw(r, c)).collect()
    }

    fn lane_names(ds: &Datasheet) -> Vec<String> {
        lanes_of(&extract_series_from_datasheet(ds)).into_iter().map(|l| l.name).collect()
    }

    #[test]
    fn five_scales_name_their_units() {
        let (upper, ticks) = header(TimeScale::Days, 1, "2028-02-27", "2028-03-02");
        assert_eq!((upper, ticks), (vec!["Feb 2028".into(), "Mar 2028".into()], ["27", "28", "29", "1", "2"].map(String::from).to_vec()), "2028 has a February 29");
        let (upper, ticks) = header(TimeScale::Months, 1, "2026-11-10", "2027-02-01");
        assert_eq!((upper, ticks), (vec!["2026".into(), "2027".into()], ["Nov", "Dec", "Jan", "Feb"].map(String::from).to_vec()));
        let (upper, ticks) = header(TimeScale::Quarters, 1, "2026-05-10", "2027-01-02");
        assert_eq!((upper, ticks), (vec!["2026".into(), "2027".into()], ["Q2", "Q3", "Q4", "Q1"].map(String::from).to_vec()));
        let (upper, ticks) = header(TimeScale::Years, 1, "2026-05-10", "2028-01-02");
        assert_eq!((upper, ticks), (vec![], ["2026", "2027", "2028"].map(String::from).to_vec()));
    }

    #[test]
    fn iso_week_53_comes_before_week_1_of_the_next_year() {
        let (upper, ticks) = header(TimeScale::Weeks, 1, "2026-12-16", "2027-01-12");
        assert_eq!(ticks, ["W51", "W52", "W53", "W1", "W2"]);
        assert_eq!(upper, ["2026", "2027"]);
        let (m, ds) = plan(TimeScale::Weeks, 1, "2026-12-16", "2027-01-12");
        let c = drawn(&m, &ds);
        let tick = rect(&c, "c_tick_2");
        assert_near(tick.left + tick.width / 2.0, (x_of(&m, &ds, "2026-12-28") + x_of(&m, &ds, "2027-01-04")) / 2.0, "week 53 is Dec 28 to Jan 3");
        // 2025 has 52 weeks, and its last days already belong to week 1.
        assert_eq!(header(TimeScale::Weeks, 1, "2025-12-22", "2026-01-04").1, ["W52", "W1"]);
    }

    #[test]
    fn a_fiscal_year_starts_in_any_month() {
        let (upper, ticks) = header(TimeScale::Quarters, 10, "2026-08-01", "2027-03-31");
        assert_eq!((upper, ticks), (vec!["FY25/26".into(), "FY26/27".into()], ["Q4", "Q1", "Q2"].map(String::from).to_vec()), "Q1 is October to December");
        let (m, ds) = plan(TimeScale::Quarters, 10, "2026-08-01", "2027-03-31");
        assert_near(rect(&drawn(&m, &ds), "c_up_1").left, x_of(&m, &ds, "2026-10-01"), "the year starts on October 1");
        let (upper, ticks) = header(TimeScale::Months, 4, "2026-04-01", "2027-03-31");
        assert_eq!((upper, ticks.len(), &*ticks[0], &*ticks[11]), (vec!["FY26/27".into()], 12, "Apr", "Mar"));
        assert_eq!(header(TimeScale::Years, 7, "2026-06-30", "2026-07-01").1, ["FY25/26", "FY26/27"]);
        assert_eq!(header(TimeScale::Quarters, 2, "2027-01-31", "2027-02-01").1, ["Q4", "Q1"], "every start month");
    }

    #[test]
    fn a_bar_covers_its_last_day_and_dates_may_be_excel_numbers() {
        let (m, mut ds) = plan(TimeScale::Months, 1, "2026-04-01", "2026-06-30");
        let c = drawn(&m, &ds);
        let (bar, plot) = (rect(&c, "c_deco_1_item"), c.plot_rect_pt);
        assert_near(bar.left, plot.left, "from the first day");
        assert_near(bar.width, plot.width, "to the end of the last");
        // 46113 is April 1 of 2026 in Excel.
        ds.set_cell(1, 2, "46113");
        assert_eq!(rect(&drawn(&m, &ds), "c_deco_1_item"), bar);
        for bad in ["", "soon", "2026-13-01", "9999-01-01", "-5"] {
            ds.set_cell(1, 2, bad);
            let c = drawn(&m, &ds);
            assert!(find(&c, "c_deco_1_item").is_none() && find(&c, "c_cell_0_0").is_some(), "{bad:?} is no date, the lane stays");
        }
        ds.set_cell(1, 2, "2026-07-01");
        assert!(rect(&drawn(&m, &ds), "c_deco_1_item").width > 0.0, "ends before it starts");
    }

    #[test]
    fn dragging_a_bar_by_two_months_moves_both_dates_in_the_sheet() {
        let mut m = SequenceChartModel::new("c", SequenceChartKind::Gantt, FRAME);
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let h = handle(&drawn(&m, &ds), 1, "move");
        let two_months = x_of(&m, &ds, "2026-06-01") - x_of(&m, &ds, "2026-04-01");
        // A hand is never exact.
        slide(&mut m, &mut ds, 1, "move", h.dot_x_pt + two_months + 2.0);
        assert_eq!((ds.get_raw(1, 3), ds.get_raw(1, 4)), ("2026-06-01", "2026-08-31"), "whole months stay whole");
        let back = handle(&drawn(&m, &ds), 1, "move").dot_x_pt - two_months;
        slide(&mut m, &mut ds, 1, "move", back);
        assert_eq!((ds.get_raw(1, 3), ds.get_raw(1, 4)), ("2026-04-01", "2026-06-30"), "and back");
        assert_eq!(ds.get_raw(3, 3), "2026-07-01", "nothing else moves");
    }

    #[test]
    fn a_bar_of_one_day_can_go_to_the_end_of_a_short_month() {
        let (mut m, mut ds) = plan(TimeScale::Days, 1, "2026-01-30", "2026-01-30");
        m.gantt.range = Some((day("2026-01-01"), day("2026-06-01")));
        let x = handle(&drawn(&m, &ds), 1, "move").dot_x_pt + x_of(&m, &ds, "2026-04-30") - x_of(&m, &ds, "2026-01-30");
        slide(&mut m, &mut ds, 1, "move", x);
        assert_eq!((ds.get_raw(1, 2), ds.get_raw(1, 3)), ("2026-04-30", "2026-04-30"));
    }

    #[test]
    fn the_ends_and_milestones_move_on_their_own_and_keep_the_form_of_their_date() {
        let (mut m, mut ds) = plan(TimeScale::Months, 1, "46113", "2026-12-31");
        let x = x_of(&m, &ds, "2026-06-01");
        slide(&mut m, &mut ds, 1, "start", x);
        assert_eq!((ds.get_raw(1, 2), ds.get_raw(1, 3)), ("46174", "2026-12-31"), "an Excel number stays one");
        let x = x_of(&m, &ds, "2026-10-01") - 1.0;
        slide(&mut m, &mut ds, 1, "end", x);
        assert_eq!(ds.get_raw(1, 3), "2026-09-30", "ends with the month");
        slide(&mut m, &mut ds, 1, "end", 0.0);
        assert_eq!((ds.get_raw(1, 2), ds.get_raw(1, 3)), ("46174", "2026-06-01"), "a day is the least");

        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let h = handle(&drawn(&m, &ds), 2, "move");
        let x = h.dot_x_pt + x_of(&m, &ds, "2026-07-25") - x_of(&m, &ds, "2026-07-15");
        slide(&mut m, &mut ds, 2, "move", x);
        assert_eq!((ds.get_raw(2, 3), ds.get_raw(2, 4)), ("2026-07-25", ""));
        assert!(!drawn(&m, &ds).handles.iter().any(|h| h.deco_id == 2 && h.handle != "move"), "a milestone has no ends");
    }

    #[test]
    fn a_bar_dropped_in_another_lane_goes_there_and_leaves_the_table_alone() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let lanes = lane_names(&ds);
        let moved = crate::labels::ManualLabelOffset { dx_pt: 20.0, dy_pt: 20.0 };
        m.set_part_color(ITEM + 1, 0x123456);
        m.manual_label_offsets.insert("c_deco_1_txt".into(), moved);
        let id = drop_in(&mut m, &mut ds, 1, 2).expect("a new row");
        assert_eq!(row(&ds, id as usize), ["Build", "", "Bar", "2026-04-01", "2026-06-30", "Baseline", "", "", ""]);
        assert_eq!(row(&ds, 1), ["Diagnose", "Ana", "Diamond", "2026-07-15", "", "Kick-off", "On track", "4/4", "[x]"], "the lane keeps its table");
        let c = drawn(&m, &ds);
        assert_eq!(rect(&c, &format!("c_deco_{id}_item")).top, rect(&c, "c_deco_4_item").top, "beside the pilot");
        assert_eq!((m.part_colors.get(&(ITEM + id as usize)), m.part_colors.len()), (Some(&0x123456), 1), "with its color");
        assert_eq!(m.manual_label_offsets.get(&format!("c_deco_{id}_txt")), Some(&moved));

        // The only item of a lane.
        let id = drop_in(&mut m, &mut ds, 4, 0).unwrap();
        assert_eq!(row(&ds, 4), ["Build", "Chloe", "", "", "", "", "Needs budget", "1/4", "[ ]"]);
        assert_eq!(row(&ds, id as usize), ["Diagnose", "", "Bar", "2026-09-01", "2027-01-31", "Pilot", "", "", ""]);
        assert_eq!(lane_names(&ds), lanes);
    }

    #[test]
    fn lanes_keep_their_order_when_their_first_item_leaves() {
        let head: &[&str] = &["Activity", "Owner", "Type", "Start", "End", "Label"];
        let rows = [head, &["A", "Ana", "Bar", "46113", "=D2+9", "One"], &["B", "Ben", "Bar", "2026-05-01", "2026-05-31", "Two"], &["A", "", "Bar", "2026-06-01", "2026-06-30", "Three"]];
        let (mut m, mut ds) = (model(), sheet(&rows));
        let id = drop_in(&mut m, &mut ds, 1, 1).unwrap() as usize;
        assert_eq!((lane_names(&ds), ds.get_raw(1, 1)), (vec!["A".to_string(), "B".into()], "Ana"));
        assert_eq!(row(&ds, id), ["B", "", "Bar", "46113", "46122", "One"], "a formula about its old row becomes its result");
        let mut ds = sheet(&rows);
        remove(&mut m, &mut ds, 1);
        assert_eq!(lane_names(&ds), ["A", "B"]);
    }

    #[test]
    fn a_shaky_hand_does_not_change_the_lane() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let c = drawn(&m, &ds);
        let (h, lane) = (handle(&c, 1, "move"), handle(&c, 0, "new_1").dot_y_pt - handle(&c, 0, "new_0").dot_y_pt);
        assert_eq!(drag(&mut m, &mut ds, 1, "move", h.dot_x_pt, h.dot_y_pt + 0.4 * lane), None);
        assert_eq!(drag(&mut m, &mut ds, 1, "end", handle(&c, 1, "end").dot_x_pt, h.dot_y_pt + 2.0 * lane), None, "only a whole bar changes lanes");
        assert_eq!(drop_in(&mut m, &mut ds, 7, 0), None, "a band runs through all lanes");
        let untouched = starter_datasheet("s", SequenceChartKind::Gantt);
        assert!((0..ds.rows).all(|r| row(&ds, r) == row(&untouched, r)));
        assert!(drag(&mut m, &mut ds, 1, "move", h.dot_x_pt, 9999.0).is_some(), "below the plan is its last lane");
        assert_eq!(ds.get_raw(last_row(&ds) as usize, 0), "Roll out");
    }

    #[test]
    fn the_ends_of_the_calendar_are_pulled_to_the_wanted_months() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let months = |m: &SequenceChartModel, ds: &Datasheet| texts(&drawn(m, ds), "chart_time_tick");
        // Shorter than the plan.
        let x = x_of(&m, &ds, "2026-06-01") + 9.0;
        slide(&mut m, &mut ds, 0, "from", x);
        let x = x_of(&m, &ds, "2026-10-01") - 9.0;
        slide(&mut m, &mut ds, 0, "to", x);
        assert_eq!(months(&m, &ds), ["Jun", "Jul", "Aug", "Sep"]);
        let c = drawn(&m, &ds);
        let (bar, plot) = (rect(&c, "c_deco_1_item"), c.plot_rect_pt);
        assert_near(bar.left, plot.left, "a bar that started before is cut off");
        assert!(find(&c, "c_deco_4_item").is_none() && find(&c, "c_deco_4_txt").is_none(), "October is not shown");
        assert!(!c.handles.iter().any(|h| h.deco_id == 1 && h.handle == "start"), "its start is out of sight");
        // Dates typed later do not stretch it, and a cut bar still moves by whole months.
        ds.set_cell(5, 4, "2027-06-30");
        assert_eq!(months(&m, &ds).len(), 4);
        let x = handle(&drawn(&m, &ds), 1, "move").dot_x_pt + x_of(&m, &ds, "2026-07-01") - x_of(&m, &ds, "2026-06-01");
        slide(&mut m, &mut ds, 1, "move", x);
        assert_eq!((ds.get_raw(1, 3), ds.get_raw(1, 4)), ("2026-05-01", "2026-07-31"));
        // Nothing is pushed out of sight, where no mouse can get it back.
        slide(&mut m, &mut ds, 1, "move", 9999.0);
        assert_eq!(ds.get_raw(1, 3), "2026-05-01");
        assert_eq!(slide(&mut m, &mut ds, 0, "new_1", 9999.0), None);
        // Longer than the plan, and one unit is the least.
        let x = x_of(&m, &ds, "2026-12-01");
        slide(&mut m, &mut ds, 0, "to", x);
        assert_eq!(months(&m, &ds).last().unwrap(), "Nov");
        slide(&mut m, &mut ds, 0, "to", -9999.0);
        assert_eq!(months(&m, &ds), ["Jun"]);
        // Another scale keeps the range, and it can go back to the plan.
        m.set_option("scale", TimeScale::Quarters as usize);
        assert_eq!(months(&m, &ds), ["Q2"]);
        m.set_option("range", 0);
        assert_eq!(months(&m, &ds), ["Q2", "Q3", "Q4", "Q1", "Q2"]);
    }

    #[test]
    fn a_range_set_by_hand_starts_with_what_is_on_the_calendar() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let before = texts(&drawn(&m, &ds), "chart_time_tick");
        keep_range(&mut m, &ds);
        m.set_option("range", 1);
        ds.set_cell(5, 4, "2028-01-31");
        assert_eq!(texts(&drawn(&m, &ds), "chart_time_tick"), before);
    }

    #[test]
    fn an_end_that_is_a_formula_follows_by_itself() {
        let (mut m, mut ds) = plan(TimeScale::Days, 1, "46113", "=C2+9");
        let x = handle(&drawn(&m, &ds), 1, "move").dot_x_pt + x_of(&m, &ds, "2026-04-04") - x_of(&m, &ds, "2026-04-01");
        slide(&mut m, &mut ds, 1, "move", x);
        assert_eq!((ds.get_raw(1, 2), ds.get_raw(1, 3)), ("46116", "=C2+9"));
    }

    /// What the canvas hears about an item.
    fn offered(m: &SequenceChartModel, ds: &Datasheet, id: u32) -> Option<PlanItem> {
        plan_item(m, &extract_series_from_datasheet(ds), id)
    }

    #[test]
    fn an_item_says_its_days_as_they_are_drawn() {
        let ds = starter_datasheet("s", SequenceChartKind::Gantt);
        for label_pt in [None, Some(12.0)] {
            let m = SequenceChartModel { label_pt, ..model() };
            let c = crate::sequence::compile_sequence_chart(&m, &extract_series_from_datasheet(&ds), None);
            for id in 1..=7 {
                let (item, drawn) = (offered(&m, &ds, id).unwrap(), rect(&c, &format!("c_deco_{id}_item")));
                let at = |day: i64| item.left + day as f64 * item.per_day;
                if item.has_end {
                    assert_near(drawn.left, at(item.start), "from its first day");
                    assert_near(drawn.left + drawn.width, at(item.end), "to the end of the last");
                } else {
                    assert_eq!(item.start, item.end);
                    assert_near(drawn.left + drawn.width / 2.0, (at(item.start) + at(item.start + 1)) / 2.0, "the middle of its day");
                }
                if item.can_change_lane {
                    assert_near(drawn.top + drawn.height / 2.0, item.lane_top + (item.lane as f64 + 0.5) * item.lane_height, "in its lane");
                }
            }
        }
        let pilot = offered(&model(), &ds, 5).unwrap();
        assert_eq!((pilot.row, &*pilot.name, pilot.first_day, pilot.days), (5, "Pilot", day("2026-04-01"), 365));
        assert_eq!((pilot.start, pilot.end, pilot.lane, pilot.lanes, pilot.is_fixed), (153, 306, 2, 4, false));
        assert_eq!([2, 5, 7].map(|id| offered(&model(), &ds, id).unwrap().can_change_lane), [true, true, false], "a band runs through all lanes");
        assert_eq!([0, 8].map(|id| offered(&model(), &ds, id)), [None, None]);
    }

    #[test]
    fn a_calendar_can_start_in_the_middle_of_a_month_or_of_an_item() {
        let (m, ds) = plan(TimeScale::Weeks, 1, "2026-12-16", "2027-01-12");
        let item = offered(&m, &ds, 1).unwrap();
        assert_eq!((item.first_day, item.days, item.start, item.end), (day("2026-12-14"), 35, 2, 30));
        let mut m = model();
        (m.gantt.range, m.gantt.is_range_fixed) = (Some((day("2026-06-01"), day("2026-09-01"))), true);
        let ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let item = offered(&m, &ds, 1).unwrap();
        assert_eq!((item.start, item.end, item.is_fixed), (-61, 30, true));
        assert_eq!(offered(&m, &ds, 6), None, "out of sight");
    }

    #[test]
    fn an_item_says_which_lanes_are_closed() {
        let ds = sheet(&[
            &["Activity", "Type", "Start", "End", "Label"],
            &["", "Bar", "46113", "=C2+9", "One"],
            &["B", "Diamond", "=D2+1", "=C2", ""],
        ]);
        let (one, two) = (offered(&model(), &ds, 1).unwrap(), offered(&model(), &ds, 2).unwrap());
        assert_eq!((&one.closed_lanes, &two.closed_lanes, &*two.name), (&vec![0], &vec![0], "B"));
    }

    type Said = Result<Option<(Option<u32>, String, String, bool)>, &'static str>;

    /// Moves an item by these days at its start and its end.
    fn shift(m: &mut SequenceChartModel, ds: &mut Datasheet, id: u32, (start, end): (i64, i64), lane: Option<usize>) -> Said {
        let item = offered(m, ds, id).unwrap();
        let days = (item.start + start, item.end + end);
        move_item(m, ds, id, &item.first_day.to_string(), days, lane).map(|moved| moved.map(|m| (m.new_row, m.part, m.change, m.lost_formula)))
    }

    fn said(part: &str, change: &str, lost_formula: bool) -> Said {
        Ok(Some((None, part.into(), change.into(), lost_formula)))
    }

    #[test]
    fn an_item_moves_by_days_and_says_what_changed() {
        let starter = || (model(), starter_datasheet("s", SequenceChartKind::Gantt));
        for (id, by, part, change, dates) in [
            (5, (14, 14), "Pilot starts", "1 Sep → 15 Sep", ["2026-09-15", "2027-02-14"]),
            (5, (7, 0), "Pilot starts", "1 Sep → 8 Sep", ["2026-09-08", "2027-01-31"]),
            (5, (0, 14), "Pilot ends", "31 Jan → 14 Feb", ["2026-09-01", "2027-02-14"]),
            (5, (0, -40), "Pilot ends", "31 Jan 2027 → 22 Dec 2026", ["2026-09-01", "2026-12-22"]),
            (2, (14, 0), "Kick-off", "15 Jul → 29 Jul", ["2026-07-29", ""]),
            (1, (-14, -14), "Baseline starts", "1 Apr → 18 Mar", ["2026-03-18", "2026-06-16"]),
        ] {
            let (mut m, mut ds) = starter();
            assert_eq!(shift(&mut m, &mut ds, id, by, None), said(part, change, false));
            let mut wanted = starter().1;
            wanted.set_cell(id as usize, 3, dates[0]);
            wanted.set_cell(id as usize, 4, dates[1]);
            assert_eq!(ds.cells, wanted.cells, "{part}: nothing else");
            assert_eq!(m.gantt.range, Some((day("2026-04-01"), day("2027-04-01"))), "the calendar stays");
        }
        let (mut m, mut ds) = starter();
        shift(&mut m, &mut ds, 1, (-14, -14), None).unwrap();
        assert_eq!(offered(&m, &ds, 1).unwrap().first_day, day("2026-03-01"), "as far as it can: the item has to be seen");
        assert_eq!(shift(&mut m, &mut ds, 5, (0, 0), Some(2)), Ok(None), "back where it was");
    }

    #[test]
    fn a_formula_stays_while_it_gives_the_right_date() {
        for (start, end, by, dates, lost_formula) in [
            ("46113", "=C2+9", (3, 3), ["46116", "=C2+9"], false),
            ("46113", "=C2+9", (3, 0), ["46116", "46122"], true),
            ("=46100+13", "46122", (3, 3), ["46116", "46125"], true),
            ("=46100+13", "46122", (0, 3), ["=46100+13", "46125"], false),
            // Worked out from the end, the start would go along.
            ("=D2-9", "46122", (0, 3), ["46113", "46125"], true),
        ] {
            let (mut m, mut ds) = plan(TimeScale::Days, 1, start, end);
            let lost = shift(&mut m, &mut ds, 1, by, None).unwrap().unwrap().3;
            assert_eq!(([ds.get_raw(1, 2), ds.get_raw(1, 3)], lost), (dates, lost_formula), "{start} {end} {by:?}");
        }
    }

    #[test]
    fn an_item_moves_into_another_lane() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        assert_eq!(shift(&mut m, &mut ds, 5, (0, 0), Some(3)), Ok(Some((Some(8), "Pilot".into(), "Build → Roll out".into(), false))));
        assert_eq!(row(&ds, 8), ["Roll out", "", "Bar", "2026-09-01", "2027-01-31", "Pilot", "", "", ""]);
        // Its row goes, and the one below takes over.
        assert_eq!(shift(&mut m, &mut ds, 1, (7, 7), Some(1)), Ok(Some((Some(8), "Baseline starts".into(), "1 Apr → 8 Apr".into(), false))));
        assert_eq!(row(&ds, 8), ["Design", "", "Bar", "2026-04-08", "2026-07-07", "Baseline", "", "", ""]);
        let (mut m, mut ds) = plan(TimeScale::Days, 1, "46113", "=C2+9");
        ds.set_cell(2, 0, "Other");
        assert_eq!(shift(&mut m, &mut ds, 1, (0, 0), Some(1)), Ok(Some((Some(3), "Bar".into(), "Lane → Other".into(), true))), "a formula does not come along");
    }

    #[test]
    fn a_move_that_cannot_be_says_why_and_writes_nothing() {
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        ds.set_cell(1, 0, "");
        let mut fixed = model();
        (fixed.gantt.range, fixed.gantt.is_range_fixed) = (Some((day("2026-06-01"), day("2026-09-01"))), true);
        let first = "2026-04-01";
        for (what, m, id, first_day, days, lane) in [
            ("another calendar", model(), 5, "2026-03-01", (160, 313), None),
            ("no day", model(), 5, "", (160, 313), None),
            ("no item", model(), 9, first, (160, 313), None),
            ("the end before the start", model(), 5, first, (153, 153), None),
            ("far away", model(), 5, first, (153, 200_000), None),
            ("no day at all", model(), 5, first, (i64::MIN, i64::MAX), None),
            ("a milestone on no day at all", model(), 2, first, (i64::MAX, 0), None),
            ("out of a calendar set by hand", fixed, 1, "2026-06-01", (100, 190), None),
            ("no lane", model(), 5, first, (153, 306), Some(4)),
            ("a lane without a name", model(), 5, first, (153, 306), Some(0)),
            ("a band in a lane", model(), 7, first, (264, 278), Some(1)),
        ] {
            let (mut m, mut now) = (m, ds.clone());
            let answer = move_item(&mut m, &mut now, id, first_day, days, lane);
            assert!(answer.is_err_and(|why| why.ends_with('.')), "{what}");
            assert_eq!(now.cells, ds.cells, "{what}");
        }
    }

    #[test]
    fn a_bar_is_drawn_into_a_lane_with_the_mouse() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        assert_eq!(drawn(&m, &ds).handles.iter().filter(|h| h.handle.starts_with("new_")).count(), 4, "one for each lane");
        let x = x_of(&m, &ds, "2026-11-01") + 1.5;
        slide(&mut m, &mut ds, 0, "new_1", x);
        let row: Vec<&str> = (0..6).map(|c| ds.get_raw(8, c)).collect();
        assert_eq!(row, ["Design", "", "Bar", "2026-11-01", "2026-11-30", "New"]);
        assert!(find(&drawn(&m, &ds), "c_deco_8_item").is_some());
        slide(&mut m, &mut ds, 0, "new_9", x);
        assert_eq!(ds.get_raw(9, 0), "", "there is no such lane");
    }

    #[test]
    fn every_type_can_be_added_changed_and_removed() {
        let mut m = model();
        for (kind, word) in ADD_KINDS.iter().zip(TYPES) {
            let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
            add(&mut m, &mut ds, kind, Some(ITEM + 5));
            assert_eq!(ds.get_raw(8, 0), if word == "band" { "" } else { "Build" }, "in the lane of what is selected");
            let data = extract_series_from_datasheet(&ds);
            assert_eq!(type_of(&data, 8), Some(word));
            assert!(find(&drawn(&m, &ds), "c_deco_8_item").is_some(), "{word}");
            for other in TYPES {
                set_type(&mut m, &mut ds, 8, other);
                assert_eq!(type_of(&extract_series_from_datasheet(&ds), 8), Some(other));
                assert!(find(&drawn(&m, &ds), "c_deco_8_item").is_some(), "{word} as {other}");
            }
            remove(&mut m, &mut ds, 8);
            assert_eq!(type_of(&extract_series_from_datasheet(&ds), 8), None);
        }
        let mut empty = sheet(&[&["Activity", "Type", "Start", "End", "Label"]]);
        add(&mut m, &mut empty, "gantt_bar", None);
        assert!(find(&drawn(&m, &empty), "c_deco_1_item").is_some(), "the first one of an empty plan");
        assert_eq!(type_of(&extract_series_from_datasheet(&empty), 7), None);
    }

    #[test]
    fn removing_an_item_keeps_its_lane_and_the_colors_of_the_others() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        m.set_part_color(ITEM + 5, 0x123456);
        remove(&mut m, &mut ds, 1);
        let row: Vec<&str> = (0..9).map(|c| ds.get_raw(1, c)).collect();
        assert_eq!(row, ["Diagnose", "Ana", "Diamond", "2026-07-15", "", "Kick-off", "On track", "4/4", "[x]"], "the milestone takes over the lane");
        let c = drawn(&m, &ds);
        assert_eq!(find(&c, "c_deco_4_item").unwrap().fill_rgb, Some(0x123456), "the pilot moved up with its color");
        remove(&mut m, &mut ds, 4);
        let row: Vec<&str> = (0..9).map(|c| ds.get_raw(4, c)).collect();
        assert_eq!(row, ["Build", "Chloe", "", "", "", "", "Needs budget", "1/4", "[ ]"], "the last item leaves an empty lane");
        assert!(!m.part_colors.contains_key(&(ITEM + 4)));
    }

    #[test]
    fn only_saturdays_and_sundays_are_shaded() {
        let (mut m, ds) = plan(TimeScale::Days, 1, "2026-05-03", "2026-05-18");
        let c = drawn(&m, &ds);
        let teeth: Vec<f64> = find(&c, "c_weekends").unwrap().points.chunks(4).flat_map(|t| [t[0].0, t[2].0]).collect();
        let want = ["2026-05-03", "2026-05-04", "2026-05-09", "2026-05-11", "2026-05-16", "2026-05-18"].map(|d| x_of(&m, &ds, d));
        assert_eq!(teeth.len(), want.len());
        for (a, b) in teeth.iter().zip(want) {
            assert_near(*a, b, "weekend");
        }
        m.gantt.weekends = false;
        assert!(find(&drawn(&m, &ds), "c_weekends").is_none());
        let (m, ds) = plan(TimeScale::Years, 1, "2020-01-01", "2060-12-31");
        assert!(find(&drawn(&m, &ds), "c_weekends").is_none(), "too thin to see");
    }

    #[test]
    fn weekends_narrower_than_5_pt_are_left_out() {
        // 4.5 pt each over a year, 13 pt over 4 months.
        let (m, ds) = plan(TimeScale::Months, 1, "2026-01-01", "2026-12-31");
        assert!(find(&drawn(&m, &ds), "c_weekends").is_none());
        let (m, ds) = plan(TimeScale::Months, 1, "2026-01-01", "2026-04-30");
        assert!(find(&drawn(&m, &ds), "c_weekends").is_some());
    }

    #[test]
    fn today_has_a_line_only_when_it_is_on_the_calendar() {
        let (mut m, ds) = plan(TimeScale::Months, 1, "2026-08-01", "2026-09-30");
        assert!(find(&drawn(&m, &ds), "c_today").is_none(), "switched off");
        m.gantt.today = true;
        let line = find(&drawn(&m, &ds), "c_today").unwrap().line_endpoints.unwrap();
        assert_near(line.0, (x_of(&m, &ds, "2026-08-15") + x_of(&m, &ds, "2026-08-16")) / 2.0, "the middle of the day");
        assert_near(line.0, line.2, "upright");
        let (mut m, ds) = plan(TimeScale::Months, 1, "2026-09-01", "2026-09-30");
        m.gantt.today = true;
        assert!(find(&drawn(&m, &ds), "c_today").is_none(), "over already");
    }

    #[test]
    fn table_columns_stand_beside_the_calendar_in_line_with_their_lane() {
        let ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let c = drawn(&model(), &ds);
        let middle = |r: RectPtBaseline| r.top + r.height / 2.0;
        let (plot, item) = (c.plot_rect_pt, rect(&c, "c_deco_3_item"));
        for (col, text) in [(0, "Design"), (1, "Ben"), (6, "Two options")] {
            let cell = find(&c, &format!("c_cell_1_{col}")).unwrap();
            assert_eq!(cell.text.as_deref(), Some(text));
            assert_near(middle(cell.bounds_pt), middle(item), text);
            let is_left = cell.bounds_pt.left + cell.bounds_pt.width <= plot.left;
            assert_eq!(is_left, col < 2, "{text} on its side of the calendar");
        }
        let arc = |lane: usize| find(&c, &format!("c_cell_{lane}_7_fill")).and_then(|s| s.arc).map(|a| (a.start_deg, a.end_deg));
        assert_eq!((arc(1), arc(2)), (Some((-90.0, 180.0)), Some((-90.0, 0.0))), "three quarters and one");
        assert_eq!((arc(0), arc(3)), (None, None), "full and empty have no wedge");
        assert_ne!(find(&c, "c_cell_0_7").unwrap().fill_rgb, find(&c, "c_cell_3_7").unwrap().fill_rgb);
        assert_eq!(find(&c, "c_cell_0_8").unwrap().text.as_deref(), Some("✓"));
        assert_eq!(find(&c, "c_cell_1_8").unwrap().text.as_deref(), Some(""));
        assert_near(middle(rect(&c, "c_cell_1_8")), middle(item), "checkbox");
        assert_eq!(texts(&c, "chart_column_head"), ["Activity", "Owner", "Remark", "Progress", "Done"]);
    }

    #[test]
    fn a_milestone_on_a_bar_stays_in_sight_and_off_the_name_of_the_bar() {
        // The milestone comes first in the sheet and stands in the middle of the bar.
        let ds = sheet(&[
            &["Activity", "Type", "Start", "End", "Label"],
            &["A", "Triangle", "2026-05-15", "", ""],
            &["", "Bar", "2026-04-01", "2026-06-30", "Baseline"],
            &["B", "Bar", "2026-04-01", "2026-06-30", "Baseline"],
        ]);
        let c = drawn(&model(), &ds);
        let (mark, name) = (rect(&c, "c_deco_1_item"), rect(&c, "c_deco_2_txt"));
        assert!(name.left >= mark.left + mark.width || name.left + name.width <= mark.left, "{name:?} is clear of {mark:?}");
        assert_near(name.top, rect(&c, "c_deco_2_item").top, "still in the bar");
        assert_eq!(rect(&c, "c_deco_3_txt"), rect(&c, "c_deco_3_item"), "a bar on its own keeps its name in the middle");
        let order: Vec<&str> = all(&c).map(|s| s.cc_shape_id.as_str()).filter(|id| id.ends_with("_item")).collect();
        assert_eq!(order.last(), Some(&"c_deco_1_item"), "on top of the bars");
    }

    #[test]
    fn a_label_typed_on_the_slide_goes_into_the_sheet() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        m.typed_labels.insert(1, "As is".into());
        take_typed(&mut m, &mut ds);
        assert_eq!((ds.get_raw(1, 5), m.typed_labels.len()), ("As is", 0));
        assert_eq!(find(&drawn(&m, &ds), "c_deco_1_txt").unwrap().text.as_deref(), Some("As is"));
    }

    #[test]
    fn colors_and_moved_labels_stay_with_their_row_when_rows_come_and_go() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let old = extract_series_from_datasheet(&ds);
        m.set_part_color(ITEM + 5, 0x123456);
        let moved = crate::labels::ManualLabelOffset { dx_pt: 20.0, dy_pt: 20.0 };
        m.manual_label_offsets.insert("c_deco_5_txt".into(), moved);
        ds.insert_row(2);
        crate::decorations::follow_sheet(&mut m, &old, &extract_series_from_datasheet(&ds));
        assert_eq!(m.part_colors.get(&(ITEM + 6)), Some(&0x123456));
        assert_eq!(m.manual_label_offsets.get("c_deco_6_txt"), Some(&moved));
        assert_eq!((m.part_colors.len(), m.manual_label_offsets.len()), (1, 1));
    }

    #[test]
    fn colors_stay_with_their_row_when_rows_change_places() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        m.set_part_color(ITEM + 3, 0x123456);
        m.highlight = Some(Highlight::Series(ITEM + 6));
        let old = extract_series_from_datasheet(&ds);
        assert!(ds.reorder(false, &[0, 3, 4, 1, 2, 6, 5]));
        let new = extract_series_from_datasheet(&ds);
        crate::decorations::follow_sheet(&mut m, &old, &new);
        assert_eq!((m.part_colors.keys().collect::<Vec<_>>(), m.highlight), (vec![&(ITEM + 1)], Some(Highlight::Series(ITEM + 5))));
        ds.undo();
        crate::decorations::follow_sheet(&mut m, &new, &extract_series_from_datasheet(&ds));
        assert_eq!((m.part_colors.keys().collect::<Vec<_>>(), m.highlight), (vec![&(ITEM + 3)], Some(Highlight::Series(ITEM + 6))));
        // Two rows that nothing tells apart must not break anything.
        let mut twins = sheet(&[&["Activity", "Type", "Start", "End", "Label"], &["A", "Bar", "2026-01-01", "2026-02-01", ""], &["A", "Bar", "2026-03-01", "2026-04-01", ""], &["B", "Bar", "2026-01-01", "2026-02-01", ""]]);
        let old = extract_series_from_datasheet(&twins);
        assert!(twins.reorder(false, &[0, 3, 1, 2]));
        crate::decorations::follow_sheet(&mut m, &old, &extract_series_from_datasheet(&twins));
    }

    #[test]
    fn the_tint_of_a_plan_moves_with_its_row() {
        let (green, tint) = ([(7, 0x15803D)], crate::tint::Tint { slot: 7, pct: 60 });
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        let old = extract_series_from_datasheet(&ds);
        m.set_tint(ITEM + 5, tint, &green);
        m.set_tint(ITEM + 1, tint, &green);
        m.set_tint(0, tint, &green);
        let rgb = m.part_color(ITEM + 5);
        ds.insert_row(2);
        crate::decorations::follow_sheet(&mut m, &old, &extract_series_from_datasheet(&ds));
        assert_eq!(m.tints.keys().copied().collect::<Vec<_>>(), [0, ITEM + 1, ITEM + 6]);
        assert_eq!((m.part_colors.get(&(ITEM + 6)), m.part_colors.len()), (Some(&rgb), 3));
        let id = drop_in(&mut m, &mut ds, 1, 2).expect("a new row");
        assert_eq!(m.tints.get(&(ITEM + id as usize)), Some(&tint), "also into another lane");
        remove(&mut m, &mut ds, id);
        assert_eq!(m.tints.len(), 2, "and goes with it");
    }

    #[test]
    fn a_plan_squeezed_to_nothing_is_still_drawn() {
        // A chart can be pulled very small on the slide, and a damaged deck can hold any frame.
        let ds = starter_datasheet("s", SequenceChartKind::Gantt);
        for (width, height) in [(20.0, 200.0), (432.0, 5.0), (0.0, 0.0), (-50.0, -50.0), (f64::NAN, 200.0)] {
            let frame = RectPtBaseline { left: 36.0, top: 96.0, width, height };
            let c = drawn(&SequenceChartModel::new("c", SequenceChartKind::Gantt, frame), &ds);
            assert!(find(&c, "c_deco_2_item").is_some(), "{width} by {height}");
        }
    }

    #[test]
    fn everything_stays_in_the_frame_on_every_scale() {
        let ds = starter_datasheet("s", SequenceChartKind::Gantt);
        for scale in 0..5 {
            for frame in [FRAME, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 200.0 }] {
                let mut m = SequenceChartModel::new("c", SequenceChartKind::Gantt, frame);
                m.set_option("scale", scale);
                m.set_option("milestone_lines", 1);
                let c = drawn(&m, &ds);
                assert!(find(&c, "c_deco_2_line").is_some() && find(&c, "c_deco_7_txt").is_some());
                for s in all(&c) {
                    let b = s.bounds_pt;
                    let inside = b.left >= frame.left && b.top >= frame.top && b.left + b.width <= frame.left + frame.width && b.top + b.height <= frame.top + frame.height;
                    assert!(inside, "{} at {b:?} in {frame:?}", s.cc_shape_id);
                }
            }
        }
        assert!(!drawn(&model(), &sheet(&[&[""]])).overlay_shapes.is_empty(), "an empty sheet still draws");
    }

    #[test]
    fn every_choice_of_the_toolbar_can_be_picked() {
        let mut m = model();
        let ids: Vec<&str> = m.options().iter().map(|o| o.id).collect();
        assert_eq!(ids, ["scale", "range", "year_start", "weekends", "today", "milestone_lines"]);
        for option in m.options() {
            for choice in 0..option.choices.len() {
                m.set_option(option.id, choice);
                assert_eq!(m.options().iter().find(|o| o.id == option.id).unwrap().selected, choice, "{}", option.id);
            }
        }
        m.set_option("year_start", 3);
        assert_eq!(m.gantt.year_start, 4, "April");
    }

    #[test]
    fn extreme_drag_and_out_of_range_set_option_do_not_panic() {
        let mut m = model();
        let mut ds = starter_datasheet("s", SequenceChartKind::Gantt);
        for x in [-1e12, 1e12, f64::NAN] {
            for handle in ["move", "start", "end", "from", "to", "new_0"] {
                let _ = drag(&mut m, &mut ds, 1, handle, x, 150.0);
            }
        }
        let before = m.gantt.clone();
        set_option(&mut m, "scale", 99);
        set_option(&mut m, "year_start", 99);
        assert_eq!(m.gantt, before);
    }

    #[test]
    fn huge_days_span_bounds_calendar_cells_and_shapes() {
        let mut m = model();
        m.gantt.scale = TimeScale::Days;
        let ds = sheet(&[
            &["Activity", "Type", "Start", "End", "Label"],
            &["Typo", "Bar", "1950-01-01", "2150-01-01", "Wide"],
        ]);
        let start = std::time::Instant::now();
        let c = drawn(&m, &ds);
        assert!(all(&c).count() < 1_000, "too many shapes: {}", all(&c).count());
        assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
    }
}
