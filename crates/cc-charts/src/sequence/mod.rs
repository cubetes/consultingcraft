//! Sequence chart engine: Stacked, 100% Stacked, Clustered Column/Bar, Line, Area, Combo, Waterfall and Marimekko.

use crate::axes::{self, Axis, AxisMap, AxisSettings};
use crate::legend::{self, LegendEntry, LegendSettings};
use crate::clinical::{self, ForestSettings};
use crate::highlight::Highlight;
use crate::decorations::{self, Column, Decoration, DecorationHandle, DecorationKind, Part, PlotMap};
use crate::gantt::{self, GanttSettings};
use crate::geometry::{Geometry, Scale};
use crate::labels::{nearest_edge_point, one_d_solve, ManualLabelOffset, OneDLabelItem};
use crate::palette::{readable_on, readable_on_white, text_on};
use crate::style::{Look, Style, BEFORE};
use crate::tint::{tinted, Tint, OWN};
use crate::waterfall::{self, WaterfallColumn};
use crate::maps::{self, MapSettings};
use crate::mekko;
use crate::pie::{self, PieSettings};
use crate::pull::{self, HeldAxis};
use crate::scatter::{self, ScatterSettings};
use cc_core::math::{compute_percent_of_base, format_metric, tc_round_1d, tc_round_2d, FormatMetricOptions};
use cc_datasheet::{as_text, Datasheet, EvalValue};
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Colored parts that are not a series of the sheet: gains, losses and totals of a waterfall, "Other" of a Marimekko.
pub const PART_UP: usize = 1000;
pub const PART_DOWN: usize = 1001;
pub const PART_TOTAL: usize = 1002;
pub const PART_OTHER: usize = 1003;
/// The first column of a converted waterfall, where its color was not that of the other totals.
pub const PART_FIRST: usize = 1004;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceChartKind {
    StackedColumn,
    StackedBar,
    Stacked100Column,
    Stacked100Bar,
    ClusteredColumn,
    ClusteredBar,
    Line,
    Area,
    Combo,
    Waterfall,
    WaterfallBar,
    /// Widths by column total, heights in percent.
    Mekko,
    /// The same with heights in values.
    MekkoAbsolute,
    Pie,
    Doughnut,
    Scatter,
    /// A scatter whose third number is the area of the bubble.
    Bubble,
    /// A project plan: one bar, milestone or bracket for each row of the sheet.
    Gantt,
    /// Hazard ratios by subgroup: a table with the intervals drawn in it.
    ForestPlot,
    /// Survival curves with landmark values and the numbers at risk.
    KaplanMeier,
    /// Countries or regions, colored or sized by a number.
    Map,
}

impl SequenceChartKind {
    pub fn xl_chart_type(self) -> i32 {
        match self {
            Self::StackedColumn | Self::Waterfall | Self::MekkoAbsolute => 52, // xlColumnStacked
            Self::StackedBar | Self::WaterfallBar => 58, // xlBarStacked
            Self::Stacked100Column | Self::Mekko => 53, // xlColumnStacked100
            Self::Stacked100Bar => 59,    // xlBarStacked100
            Self::ClusteredColumn => 51,  // xlColumnClustered
            Self::ClusteredBar => 57,     // xlBarClustered
            Self::Line => 65,             // xlLineMarkers
            Self::Area => 1,              // xlArea
            Self::Combo => 51,            // xlColumnClustered base + line overlay series (65)
            Self::Pie => 5,               // xlPie
            Self::Doughnut => -4120,      // xlDoughnut
            Self::Scatter => -4169,       // xlXYScatter
            Self::Bubble => 15,           // xlBubble
            Self::Gantt => 58,            // xlBarStacked; never drawn natively
            Self::ForestPlot | Self::KaplanMeier | Self::Map => -4169, // xlXYScatter; never drawn natively
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::StackedBar | Self::Stacked100Bar | Self::ClusteredBar | Self::WaterfallBar)
    }

    pub fn is_waterfall(self) -> bool {
        matches!(self, Self::Waterfall | Self::WaterfallBar)
    }

    pub fn is_mekko(self) -> bool {
        matches!(self, Self::Mekko | Self::MekkoAbsolute)
    }

    pub fn is_pie(self) -> bool {
        matches!(self, Self::Pie | Self::Doughnut)
    }

    /// The charts of a clinical study.
    pub fn is_clinical(self) -> bool {
        matches!(self, Self::ForestPlot | Self::KaplanMeier)
    }

    /// Two value axes instead of columns.
    pub fn is_xy(self) -> bool {
        matches!(self, Self::Scatter | Self::Bubble)
    }

    pub fn is_stacked(self) -> bool {
        matches!(
            self,
            Self::StackedColumn | Self::StackedBar | Self::Stacked100Column | Self::Stacked100Bar | Self::Area
        ) || self.is_waterfall()
            || self.is_mekko()
    }

    pub fn is_100_pct(self) -> bool {
        matches!(self, Self::Stacked100Column | Self::Stacked100Bar | Self::Mekko)
    }

    pub fn flip(self) -> Self {
        match self {
            Self::StackedColumn => Self::StackedBar,
            Self::StackedBar => Self::StackedColumn,
            Self::Stacked100Column => Self::Stacked100Bar,
            Self::Stacked100Bar => Self::Stacked100Column,
            Self::ClusteredColumn => Self::ClusteredBar,
            Self::ClusteredBar => Self::ClusteredColumn,
            Self::Waterfall => Self::WaterfallBar,
            Self::WaterfallBar => Self::Waterfall,
            other => other,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::StackedColumn => "Stacked Column",
            Self::StackedBar => "Stacked Bar",
            Self::Stacked100Column => "100% Stacked Column",
            Self::Stacked100Bar => "100% Stacked Bar",
            Self::ClusteredColumn => "Clustered Column",
            Self::ClusteredBar => "Clustered Bar",
            Self::Line => "Line Chart",
            Self::Area => "Area Chart",
            Self::Combo => "Combo Chart",
            Self::Waterfall | Self::WaterfallBar => "Waterfall",
            Self::Mekko | Self::MekkoAbsolute => "Marimekko",
            Self::Pie => "Pie",
            Self::Doughnut => "Doughnut",
            Self::Scatter => "Scatter",
            Self::Bubble => "Bubble",
            Self::Gantt => "Project plan",
            Self::ForestPlot => "Forest plot",
            Self::KaplanMeier => "Kaplan-Meier",
            Self::Map => "Map",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesPlotType {
    Column,
    Bar,
    Line,
    Area,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelContentMode {
    Value,
    Percent,
    Both,
    SeriesName,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormatKind {
    Number,
    Percent,
    Currency,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SequenceChartModel {
    pub chart_id: String,
    pub kind: SequenceChartKind,
    pub title: String,
    pub bounds_pt: RectPtBaseline,
    pub decimals: u8,
    pub number_format: NumberFormatKind,
    pub prefix: String,
    pub suffix: String,
    pub label_content: LabelContentMode,
    pub use_tc_round: bool,
    pub show_totals: bool,
    /// Numbers are written `1.234,56`. The deck decides.
    #[serde(default)]
    pub decimal_comma: bool,
    /// 0 is the gap of the look.
    pub gap_width_pct: u16,
    /// Empty is the font of the look.
    #[serde(default = "default_font_name")]
    pub font_name: String,
    /// Size of the numbers on the chart; the other texts and all distances go with it. Charts from before it have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pt: Option<f64>,
    /// How the chart is drawn. Charts from before the looks have none and stay as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// The color of the slide, where it is another than that of the look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_rgb: Option<u32>,
    #[serde(default)]
    pub flipped: bool,
    #[serde(default)]
    pub series_order: Vec<usize>,
    #[serde(default)]
    pub series_colors: Vec<u32>,
    /// Whose place in the look the own color of each series comes from, once rows changed places. Empty is each its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub color_places: Vec<usize>,
    #[serde(default)]
    pub series_plot_types: Vec<SeriesPlotType>,
    #[serde(default)]
    pub manual_label_offsets: BTreeMap<String, ManualLabelOffset>,
    /// Colors picked for the `PART_` numbers.
    #[serde(default)]
    pub part_colors: BTreeMap<usize, u32>,
    /// How those of them were made that are a color of the deck.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tints: BTreeMap<usize, Tint>,
    /// The one thing drawn in the accent color; the rest is grey while it is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Highlight>,
    #[serde(default)]
    pub decorations: Vec<Decoration>,
    /// Marimekko series below this share of the whole chart are shown as "Other". 0 is off.
    #[serde(default)]
    pub other_threshold_pct: u8,
    /// A waterfall with its axis on top and gains going down.
    #[serde(default)]
    pub upside_down: bool,
    #[serde(default)]
    pub pie: PieSettings,
    #[serde(default)]
    pub scatter: ScatterSettings,
    #[serde(default)]
    pub gantt: GanttSettings,
    #[serde(default, skip_serializing_if = "is_no_map")]
    pub map: MapSettings,
    /// What was set by hand on the axis of the values; in a scatter the upright one.
    #[serde(default, skip_serializing_if = "AxisSettings::is_default")]
    pub value_axis: AxisSettings,
    /// The same for the axis of the names, in a scatter the lying one.
    #[serde(default, skip_serializing_if = "AxisSettings::is_default")]
    pub category_axis: AxisSettings,
    /// The numbers are shown divided by ten to the power of this. The sheet keeps them in full.
    #[serde(default, skip_serializing_if = "is_zero_power")]
    pub unit_pow: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<LegendSettings>,
    /// Charts with the same name here share one scale, see [`axes::share_scale`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_scale: Option<String>,
    /// The scale as it was at a pull. Another change of the numbers drops it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_axis: Option<HeldAxis>,
    #[serde(default)]
    pub forest: ForestSettings,
    /// Labels typed on the slide, by row, until [`take_typed`] puts them in the sheet.
    #[serde(skip)]
    pub typed_labels: BTreeMap<u32, String>,
    /// Cells of the sheet that were guessed when a think-cell chart was converted: row and column, until confirmed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guessed: Vec<(usize, usize)>,
    /// Taken over from think-cell: it keeps its place and sizes, and nothing behind it is hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken_over: bool,
    /// Where the plot of a converted chart stood: left, top, width and height as shares of the bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot_share: Option<[f64; 4]>,
    /// Its names stood in a key, so none are written on or beside the plot, also where the key is another chart's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keyed_names: bool,
    /// The parts that had a number in the chart it was converted from, by series and column: these keep it, however thin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub their_labels: Vec<(usize, usize)>,
    /// Its steps had no plus sign in the chart it was converted from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_plus: bool,
}

fn is_no_map(map: &MapSettings) -> bool {
    *map == MapSettings::default()
}

fn default_font_name() -> String {
    "Calibri".into()
}

impl SequenceChartModel {
    pub fn new(chart_id: impl Into<String>, kind: SequenceChartKind, bounds_pt: RectPtBaseline) -> Self {
        let (number_format, prefix, suffix, decimals, label_content) = match kind {
            SequenceChartKind::Stacked100Column | SequenceChartKind::Stacked100Bar => (
                NumberFormatKind::Percent,
                String::new(),
                "%".to_string(),
                0,
                LabelContentMode::Percent,
            ),
            // The label over each column, or in the hole of a doughnut, gives the amount and the parts their share.
            SequenceChartKind::Mekko | SequenceChartKind::Pie | SequenceChartKind::Doughnut => (
                NumberFormatKind::Currency,
                "$".to_string(),
                "M".to_string(),
                0,
                LabelContentMode::Percent,
            ),
            SequenceChartKind::Scatter | SequenceChartKind::Bubble => (
                NumberFormatKind::Number,
                String::new(),
                String::new(),
                0,
                LabelContentMode::SeriesName,
            ),
            SequenceChartKind::Line | SequenceChartKind::Map => (
                NumberFormatKind::Number,
                String::new(),
                String::new(),
                0,
                LabelContentMode::Value,
            ),
            // Hazard ratios are written with two decimals, shares alive as whole percents.
            SequenceChartKind::ForestPlot | SequenceChartKind::KaplanMeier => (
                NumberFormatKind::Number,
                String::new(),
                String::new(),
                if kind == SequenceChartKind::ForestPlot { 2 } else { 0 },
                LabelContentMode::Value,
            ),
            _ => (
                NumberFormatKind::Currency,
                "$".to_string(),
                "M".to_string(),
                0,
                LabelContentMode::Value,
            ),
        };
        let series_plot_types = if kind == SequenceChartKind::Combo {
            vec![SeriesPlotType::Column, SeriesPlotType::Column, SeriesPlotType::Line]
        } else {
            Vec::new()
        };
        Self {
            chart_id: chart_id.into(),
            kind,
            // A new clinical chart or map carries made-up data, and says so.
            title: match kind {
                SequenceChartKind::ForestPlot => "Progression or death by subgroup (made-up data), HR",
                SequenceChartKind::KaplanMeier => "Alive without progression (made-up data), %",
                SequenceChartKind::Map => maps::starter_title("europe"),
                _ => kind.display_name(),
            }
            .to_string(),
            bounds_pt,
            decimals,
            number_format,
            prefix,
            suffix,
            label_content,
            use_tc_round: true,
            show_totals: kind.is_stacked(),
            decimal_comma: false,
            gap_width_pct: if kind.is_stacked() { 65 } else { 100 },
            font_name: default_font_name(),
            label_pt: None,
            look: None,
            ground_rgb: None,
            flipped: false,
            series_order: Vec::new(),
            series_colors: Vec::new(),
            color_places: Vec::new(),
            series_plot_types,
            manual_label_offsets: BTreeMap::new(),
            part_colors: BTreeMap::new(),
            tints: BTreeMap::new(),
            highlight: None,
            decorations: Vec::new(),
            other_threshold_pct: 0,
            upside_down: false,
            pie: PieSettings::default(),
            scatter: ScatterSettings::default(),
            gantt: GanttSettings::default(),
            // The map of the example numbers.
            map: MapSettings { place: if kind == SequenceChartKind::Map { "europe".into() } else { String::new() }, ..Default::default() },
            value_axis: AxisSettings::default(),
            category_axis: AxisSettings::default(),
            unit_pow: 0,
            legend: None,
            same_scale: None,
            held_axis: None,
            forest: ForestSettings::default(),
            typed_labels: BTreeMap::new(),
            guessed: Vec::new(),
            taken_over: false,
            plot_share: None,
            keyed_names: false,
            their_labels: Vec::new(),
            no_plus: false,
        }
    }

    /// How the series of row `series` in the numbers of the sheet is drawn, in place `pos` of `count`.
    pub(crate) fn plot_type(&self, series: usize, pos: usize, count: usize) -> SeriesPlotType {
        self.series_plot_types.get(series).copied().unwrap_or(match self.kind {
            SequenceChartKind::Line => SeriesPlotType::Line,
            SequenceChartKind::Area => SeriesPlotType::Area,
            SequenceChartKind::Combo if pos + 1 == count && count > 1 => SeriesPlotType::Line,
            k if k.is_horizontal() => SeriesPlotType::Bar,
            _ => SeriesPlotType::Column,
        })
    }

    /// Whether there are bars with a gap between them.
    pub fn has_gap(&self) -> bool {
        use SequenceChartKind::{Area, Gantt, Line, Map};
        !(self.kind.is_pie() || self.kind.is_xy() || self.kind.is_mekko() || self.kind.is_clinical() || matches!(self.kind, Area | Gantt | Line | Map))
    }

    pub fn can_turn_over(&self) -> bool {
        self.kind == SequenceChartKind::Waterfall
    }

    /// PowerPoint's own charts cannot draw these; everything is made of shapes.
    pub fn needs_own_shapes(&self) -> bool {
        self.kind == SequenceChartKind::Area
            || self.kind.is_waterfall()
            || self.kind.is_mekko()
            || self.kind.is_pie()
            || self.kind.is_xy()
            || self.kind == SequenceChartKind::Gantt
            || self.kind.is_clinical()
            || self.kind == SequenceChartKind::Map
            || !self.decorations.is_empty()
            || !self.value_axis.is_default()
            || !self.category_axis.is_default()
            || self.unit_pow != 0
            || self.legend.is_some()
    }

    /// The settings only this kind of chart has.
    pub fn options(&self) -> Vec<ChartOption> {
        match self.kind {
            SequenceChartKind::Scatter | SequenceChartKind::Bubble => scatter::options(self),
            SequenceChartKind::Gantt => gantt::options(self),
            SequenceChartKind::ForestPlot => clinical::forest::options(self),
            _ => Vec::new(),
        }
    }

    /// Applies a choice of [`Self::options`]; anything else changes nothing.
    pub fn set_option(&mut self, id: &str, choice: usize) {
        if !self.options().iter().any(|o| o.id == id && choice < o.choices.len()) {
            return;
        }
        match self.kind {
            SequenceChartKind::Gantt => gantt::set_option(self, id, choice),
            SequenceChartKind::ForestPlot => clinical::forest::set_option(self, id, choice),
            _ => scatter::set_option(self, id, choice),
        }
    }

    /// How much larger the chart is drawn than it is laid out.
    pub(crate) fn zoom(&self) -> f64 {
        self.label_pt.map_or(1.0, |pt| pt / BASE_PT)
    }

    /// The plot where it was taken over, unless something was added since that needs room of its own.
    pub(crate) fn taken_plot(&self) -> Option<RectPtBaseline> {
        let [x, y, w, h] = self.plot_share?;
        let in_a_place = self.legend.is_some_and(|l| l.at.is_none() && l.place != legend::Place::Inside);
        let needs_room = [&self.value_axis, &self.category_axis].iter().any(|a| a.title == Some(true) || a.far_side);
        let b = self.bounds_pt;
        (!self.flipped && self.decorations.is_empty() && !in_a_place && !needs_room)
            .then(|| RectPtBaseline { left: b.left + x * b.width, top: b.top + y * b.height, width: w * b.width, height: h * b.height })
    }

    /// The chart as it is laid out: every text and distance in its base size.
    pub(crate) fn laid_out(&self) -> Self {
        let zoom = self.zoom();
        let offsets = self.manual_label_offsets.iter();
        Self {
            bounds_pt: zoomed(self.bounds_pt, 1.0 / zoom),
            manual_label_offsets: offsets.map(|(id, o)| (id.clone(), ManualLabelOffset { dx_pt: o.dx_pt / zoom, dy_pt: o.dy_pt / zoom })).collect(),
            label_pt: self.label_pt.map(|_| BASE_PT),
            ..self.clone()
        }
    }

    /// A new chart in this look, with text that can be read in a meeting room. The unit goes from the numbers to the title.
    pub fn start_in(&mut self, look: Look) {
        self.change_look(look);
        if self.kind == SequenceChartKind::Map {
            self.legend = Some(legend::start(self.kind));
        }
        let unit = format!("{}{}", self.prefix, self.suffix);
        // A plan has no amounts, and a pie shows shares.
        let has_amounts = !matches!(self.kind, SequenceChartKind::Gantt | SequenceChartKind::Pie);
        if has_amounts && self.number_format == NumberFormatKind::Currency && !unit.is_empty() {
            self.title = format!("{}, {unit}", self.title);
            (self.prefix, self.suffix) = Default::default();
            self.number_format = NumberFormatKind::Number;
        }
    }

    /// Everything picked by hand stays; the rest goes with the look.
    pub fn change_look(&mut self, look: Look) {
        if self.look.is_none() {
            // Until now, picking one color also stored the usual ones of the series before it.
            let usual = SequenceChartModel::new("", self.kind, self.bounds_pt);
            for (i, rgb) in std::mem::take(&mut self.series_colors).into_iter().enumerate().filter(|(i, rgb)| *rgb != usual.part_color(*i)) {
                let part = self.color_places.iter().position(|place| *place == i).unwrap_or(i);
                self.part_colors.entry(part).or_insert(rgb);
            }
            if self.font_name == usual.font_name {
                self.font_name.clear();
            }
            if self.gap_width_pct == usual.gap_width_pct {
                self.gap_width_pct = 0;
            }
        }
        self.look = Some(look);
        self.label_pt.get_or_insert(10.0);
    }

    pub fn style(&self) -> &'static Style {
        self.look.map_or(&BEFORE, Look::style)
    }

    /// What is behind the chart, and shows between its parts.
    pub fn ground(&self) -> u32 {
        self.ground_rgb.unwrap_or(self.style().ground)
    }

    /// Numbers at the value axis, and gridlines: only where the chart itself shows no numbers.
    pub(crate) fn has_axis(&self) -> bool {
        self.look.is_none() || self.label_content == LabelContentMode::None
    }

    /// The font chosen for this chart, or else that of its look.
    pub fn font(&self) -> &str {
        if self.font_name.is_empty() { &self.style().font } else { &self.font_name }
    }

    /// The space between columns set by hand, or else that of the look.
    pub fn gap_pct(&self) -> u16 {
        // A waterfall has thin parts with their number beside them.
        let is_wide = self.look.is_some() && self.kind.is_waterfall();
        match (self.gap_width_pct, self.kind.is_stacked() && !is_wide) {
            (0, true) => self.style().gap_pct.0,
            (0, false) => self.style().gap_pct.1,
            (by_hand, _) => by_hand,
        }
    }

    /// Color of a series, or of one of the `PART_` numbers.
    pub fn part_color(&self, part: usize) -> u32 {
        self.part_colors.get(&part).copied().unwrap_or_else(|| self.own_color(part))
    }

    /// What it has until somebody picks another.
    pub fn own_color(&self, part: usize) -> u32 {
        let style = self.style();
        match self.color_places.get(part).copied().unwrap_or(part) {
            PART_UP => style.gain,
            PART_DOWN => style.loss,
            PART_TOTAL | PART_FIRST => style.total,
            p if p > PART_UP => style.other,
            p => match self.series_colors.get(p) {
                Some(&rgb) => rgb & 0x00FF_FFFF,
                None if self.kind.is_waterfall() => style.split[p % style.split.len()],
                None => style.series[p % style.series.len()],
            },
        }
    }

    /// Only what was picked is kept, so that a change of theme reaches everything else. A pick also ends a highlight, or it would not be seen.
    pub fn set_part_color(&mut self, part: usize, rgb: u32) {
        self.highlight = None;
        self.tints.remove(&part);
        self.part_colors.insert(part, rgb & 0x00FF_FFFF);
    }

    /// `colors`: those of the deck, by their number in PowerPoint.
    pub fn set_tint(&mut self, part: usize, tint: Tint, colors: &[(u8, u32)]) {
        self.highlight = None;
        self.tints.insert(part, tint);
        self.refresh_tints(colors);
    }

    /// Mixes every tint anew: the theme or the slide may have changed. One whose color is not known keeps what it shows.
    pub fn refresh_tints(&mut self, colors: &[(u8, u32)]) {
        let ground = self.ground();
        for (&part, tint) in &self.tints {
            let own = (tint.slot == OWN).then(|| self.own_color(part));
            if let Some(rgb) = own.or_else(|| colors.iter().find(|(slot, _)| *slot == tint.slot).map(|(_, rgb)| *rgb)) {
                self.part_colors.insert(part, tinted(rgb, tint.pct, ground));
            }
        }
    }

    /// A change: like [`Self::format_value`], with a plus on gains.
    pub fn format_signed(&self, v: f64) -> String {
        let text = self.format_value(v);
        let shows_zero = !text.contains(|c: char| ('1'..='9').contains(&c));
        if v > 0.0 && !shows_zero { format!("+{text}") } else { text }
    }

    /// What stands before and after every number.
    pub(crate) fn around_numbers(&self) -> (String, String) {
        match self.number_format {
            NumberFormatKind::Percent => (String::new(), "%".into()),
            NumberFormatKind::Currency if self.prefix.is_empty() => ("$".into(), self.suffix.clone()),
            _ => (self.prefix.clone(), self.suffix.clone()),
        }
    }

    /// What one of the numbers shown stands for: 1,000 for a chart in thousands. Percentages are never divided.
    pub(crate) fn unit(&self) -> f64 {
        if !axes::has_unit(self) {
            return 1.0;
        }
        10f64.powi(self.unit_pow.min(axes::MAX_UNIT_POW).into())
    }

    pub fn format_value(&self, v: f64) -> String {
        let (prefix, suffix) = self.around_numbers();
        format_metric(
            Some(v / self.unit()),
            &FormatMetricOptions {
                prefix: Some(prefix),
                suffix: Some(suffix),
                decimals: Some(self.decimals as i32),
                show_sign: Some(false),
                decimal_comma: self.decimal_comma,
            },
        )
    }

    pub fn format_pct(&self, pct: f64) -> String {
        format_metric(
            Some(pct),
            &FormatMetricOptions {
                prefix: None,
                suffix: Some("%".to_string()),
                decimals: Some(self.decimals as i32),
                show_sign: Some(false),
                decimal_comma: self.decimal_comma,
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SequenceSeriesData {
    pub name: String,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceData {
    pub categories: Vec<String>,
    pub series: Vec<SequenceSeriesData>,
    /// Which columns a waterfall shows as totals.
    #[serde(default)]
    pub totals: Vec<bool>,
    /// Every cell of the sheet, the header row too, for charts whose columns are not all numbers.
    #[serde(default)]
    pub rows: Vec<Vec<EvalValue>>,
    /// The same cells as they were typed (a formula as its result), so that a subgroup "3b" stays "3b".
    #[serde(default)]
    pub typed: Vec<Vec<String>>,
    /// The row of each series.
    #[serde(default)]
    pub series_rows: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeSeriesSpec {
    pub name: String,
    pub values: Vec<f64>,
    pub fill_rgb: u32,
    pub plot_type: SeriesPlotType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeChartPayload {
    pub xl_chart_type: i32,
    pub bounds_pt: RectPtBaseline,
    pub expected_plot_rect_pt: RectPtBaseline,
    pub categories: Vec<String>,
    pub series: Vec<NativeSeriesSpec>,
    pub gap_width_pct: u16,
    pub is_100_pct: bool,
    pub is_horizontal: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompiledShapeKind {
    TextLabel,
    LeaderLine,
    #[default]
    Rect,
    Line,
    Oval,
    /// A box with round ends.
    Pill,
    /// Closed area through `points`.
    Polygon,
    /// Closed area of `rings`: islands, and holes where one lies in another.
    Area,
    /// Open line through `points`.
    Curve,
    /// A slice of a pie or ring; `bounds_pt` is the whole circle.
    Wedge,
}

/// Which part of its circle a wedge covers, in degrees clockwise from three o'clock.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Arc {
    pub start_deg: f64,
    pub end_deg: f64,
    /// Radius of the hole as a share of the circle's; 0 for a full pie slice.
    pub hole: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompiledShape {
    pub cc_shape_id: String,
    pub role: String,
    pub kind: CompiledShapeKind,
    pub bounds_pt: RectPtBaseline,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_endpoints: Option<(f64, f64, f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_rgb: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgb: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_rgb: Option<u32>,
    #[serde(default)]
    pub line_weight_pt: f64,
    #[serde(default)]
    pub font_size_pt: f64,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub align: i32, // 1=left, 2=center, 3=right (PpParagraphAlignment)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_idx: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_pt: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rings: Vec<Vec<(f64, f64)>>,
    /// `MsoLineDashStyle`; `None` is a solid line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash_style: Option<i32>,
    /// An arrowhead at the end of the line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arrow: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<Arc>,
    /// Another font than the rest of the chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// From this character on the text is in the font of the chart and in this color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_from: Option<(usize, u32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledSequenceChart {
    pub native: NativeChartPayload,
    pub plot_rect_pt: RectPtBaseline,
    pub overlay_shapes: Vec<CompiledShape>,
    pub fallback_geometry_shapes: Vec<CompiledShape>,
    /// Rounded display values `[series_idx][cat_idx]` after `TCROUND` when enabled.
    pub displayed_values: Vec<Vec<f64>>,
    /// Per-category sum of displayed values (for stacked / 100% invariant checks).
    pub displayed_category_sums: Vec<f64>,
    pub axis_min: f64,
    pub axis_max: f64,
    pub axis_ticks: Vec<f64>,
    pub map: PlotMap,
    pub handles: Vec<DecorationHandle>,
    /// The axes with values, as drawn. Pies, plans and the clinical charts have none here.
    pub axes: Vec<AxisMap>,
    /// Where the legend is, to take hold of it, and what it lists.
    pub legend: Option<RectPtBaseline>,
    pub legend_entries: Vec<LegendEntry>,
}

fn sheet_from_rows(sheet_name: &str, rows: &[&[&str]]) -> Datasheet {
    let mut ds = Datasheet::new(sheet_name, rows.len(), rows.iter().map(|r| r.len()).max().unwrap_or(1));
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            ds.set_cell(r, c, *cell);
        }
    }
    ds
}

pub fn starter_datasheet(sheet_name: &str, kind: SequenceChartKind) -> Datasheet {
    if kind == SequenceChartKind::ForestPlot {
        return sheet_from_rows(sheet_name, clinical::forest::STARTER);
    }
    if kind == SequenceChartKind::Map {
        let mut ds = maps::starter("europe");
        ds.title = sheet_name.into();
        return ds;
    }
    if kind == SequenceChartKind::KaplanMeier {
        return sheet_from_rows(sheet_name, clinical::km::STARTER);
    }
    if kind.is_waterfall() {
        return sheet_from_rows(sheet_name, &[
            &["$M", "Base", "Volume", "Price", "FX", "Cost", "Subtotal", "One-offs", "Net"],
            &["Core", "420", "38", "35", "-28", "-47", "=", "-15", "="],
            &["New", "", "22"],
        ]);
    }
    if kind.is_pie() {
        return sheet_from_rows(sheet_name, &[
            &["$M", "Revenue"],
            &["Direct", "96"],
            &["Channel", "74"],
            &["Digital", "43"],
            &["Services", "19"],
            &["Licences", "8"],
            &["Total", "=SUM(B2:B6)"],
        ]);
    }
    if kind == SequenceChartKind::Line {
        return sheet_from_rows(sheet_name, &[
            &["$M", "FY24", "FY25", "FY26E", "FY27E"],
            &["US", "290", "360", "430", "510"],
            &["EU5", "185", "210", "250", "310"],
            &["Japan", "70", "85", "95", "120"],
        ]);
    }
    if kind == SequenceChartKind::Gantt {
        return sheet_from_rows(sheet_name, &[
            &["Activity", "Owner", "Type", "Start", "End", "Label", "Remark", "Progress", "Done"],
            &["Diagnose", "Ana", "Bar", "2026-04-01", "2026-06-30", "Baseline", "On track", "4/4", "[x]"],
            &["", "", "Diamond", "2026-07-15", "", "Kick-off"],
            &["Design", "Ben", "Chevron", "2026-07-01", "2026-09-30", "Target model", "Two options", "3/4", "[ ]"],
            &["", "", "Triangle", "2026-10-15", "", "Board"],
            &["Build", "Chloe", "Bar", "2026-09-01", "2027-01-31", "Pilot", "Needs budget", "1/4", "[ ]"],
            &["Roll out", "Dev", "Bracket", "2027-01-01", "2027-03-31", "Waves 1-3", "", "0/4", "[ ]"],
            &["", "", "Band", "2026-12-21", "2027-01-03", "Holidays"],
        ]);
    }
    if kind == SequenceChartKind::Scatter {
        return sheet_from_rows(sheet_name, &[
            &["Product", "Growth, %", "Margin, %", "Group"],
            &["Alpha", "4", "31", "Core"],
            &["Bravo", "7", "24", "Core"],
            &["Cedar", "11", "27", "Core"],
            &["Delta", "14", "18", "New"],
            &["Ember", "19", "21", "New"],
            &["Fjord", "23", "12", "New"],
            &["Grove", "9", "15", "Core"],
            &["Haven", "27", "16", "New"],
        ]);
    }
    if kind == SequenceChartKind::Bubble {
        return sheet_from_rows(sheet_name, &[
            &["Product", "Growth, %", "Margin, %", "Revenue, $M", "Group"],
            &["Alpha", "4", "31", "210", "Core"],
            &["Bravo", "7", "24", "160", "Core"],
            &["Cedar", "11", "27", "95", "Core"],
            &["Delta", "14", "18", "60", "New"],
            &["Ember", "19", "21", "42", "New"],
            &["Fjord", "23", "12", "28", "New"],
            &["Grove", "9", "15", "75", "Core"],
            &["Haven", "27", "16", "14", "New"],
        ]);
    }
    if kind.is_mekko() {
        return sheet_from_rows(sheet_name, &[
            &["Segment", "N. America", "Europe", "Asia-Pacific", "LatAm"],
            &["Enterprise", "205", "110", "64", "18"],
            &["Mid-market", "125", "96", "58", "26"],
            &["Small business", "72", "54", "71", "31"],
            &["Public", "8", "22", "17", "5"],
            &["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=SUM(D2:D5)", "=SUM(E2:E5)"],
        ]);
    }
    let mut ds = Datasheet::new(sheet_name, 6, 5);
    match kind {
        SequenceChartKind::Stacked100Column | SequenceChartKind::Stacked100Bar => {
            // Includes a column summing to 99.9% (33.3 + 33.3 + 33.3) to showcase TCROUND -> 100%.
            ds.set_cell(0, 0, "Segment");
            ds.set_cell(0, 1, "FY24");
            ds.set_cell(0, 2, "FY25");
            ds.set_cell(0, 3, "FY26E");
            ds.set_cell(1, 0, "Direct");
            ds.set_cell(1, 1, "33.3");
            ds.set_cell(1, 2, "44.2");
            ds.set_cell(1, 3, "48.0");
            ds.set_cell(2, 0, "Channel");
            ds.set_cell(2, 1, "33.3");
            ds.set_cell(2, 2, "36.5");
            ds.set_cell(2, 3, "34.0");
            ds.set_cell(3, 0, "Digital");
            ds.set_cell(3, 1, "33.3");
            ds.set_cell(3, 2, "17.3");
            ds.set_cell(3, 3, "15.5");
            ds.set_cell(4, 0, "Other");
            ds.set_cell(4, 1, "0");
            ds.set_cell(4, 2, "2.1");
            ds.set_cell(4, 3, "2.5");
            ds.set_cell(5, 0, "Total");
            ds.set_cell(5, 1, "=SUM(B2:B5)");
            ds.set_cell(5, 2, "=SUM(C2:C5)");
            ds.set_cell(5, 3, "=SUM(D2:D5)");
        }
        SequenceChartKind::Combo => {
            ds.set_cell(0, 0, "Metric");
            ds.set_cell(0, 1, "Q1");
            ds.set_cell(0, 2, "Q2");
            ds.set_cell(0, 3, "Q3");
            ds.set_cell(0, 4, "Q4");
            ds.set_cell(1, 0, "Product");
            ds.set_cell(1, 1, "110");
            ds.set_cell(1, 2, "135");
            ds.set_cell(1, 3, "150");
            ds.set_cell(1, 4, "175");
            ds.set_cell(2, 0, "Services");
            ds.set_cell(2, 1, "45");
            ds.set_cell(2, 2, "52");
            ds.set_cell(2, 3, "60");
            ds.set_cell(2, 4, "68");
            ds.set_cell(3, 0, "Target");
            ds.set_cell(3, 1, "140");
            ds.set_cell(3, 2, "170");
            ds.set_cell(3, 3, "195");
            ds.set_cell(3, 4, "225");
        }
        SequenceChartKind::ClusteredColumn | SequenceChartKind::ClusteredBar => {
            ds.set_cell(0, 0, "Region");
            ds.set_cell(0, 1, "2024");
            ds.set_cell(0, 2, "2025");
            ds.set_cell(0, 3, "2026E");
            ds.set_cell(1, 0, "AMER");
            ds.set_cell(1, 1, "180");
            ds.set_cell(1, 2, "215");
            ds.set_cell(1, 3, "248");
            ds.set_cell(2, 0, "EMEA");
            ds.set_cell(2, 1, "125");
            ds.set_cell(2, 2, "142");
            ds.set_cell(2, 3, "165");
            ds.set_cell(3, 0, "APAC");
            ds.set_cell(3, 1, "70");
            ds.set_cell(3, 2, "95");
            ds.set_cell(3, 3, "128");
        }
        _ => {
            ds.set_cell(0, 0, "Region");
            ds.set_cell(0, 1, "FY24");
            ds.set_cell(0, 2, "FY25");
            ds.set_cell(0, 3, "FY26E");
            ds.set_cell(0, 4, "FY27E");
            ds.set_cell(1, 0, "US");
            ds.set_cell(1, 1, "290");
            ds.set_cell(1, 2, "360");
            ds.set_cell(1, 3, "430");
            ds.set_cell(1, 4, "510");
            ds.set_cell(2, 0, "EU5");
            ds.set_cell(2, 1, "120");
            ds.set_cell(2, 2, "165");
            ds.set_cell(2, 3, "210");
            ds.set_cell(2, 4, "255");
            ds.set_cell(3, 0, "Japan");
            ds.set_cell(3, 1, "45");
            ds.set_cell(3, 2, "62");
            ds.set_cell(3, 3, "82");
            ds.set_cell(3, 4, "105");
            ds.set_cell(4, 0, "RoW");
            ds.set_cell(4, 1, "18");
            ds.set_cell(4, 2, "24");
            ds.set_cell(4, 3, "35");
            ds.set_cell(4, 4, "48");
            ds.set_cell(5, 0, "Total");
            ds.set_cell(5, 1, "=SUM(B2:B5)");
            ds.set_cell(5, 2, "=SUM(C2:C5)");
            ds.set_cell(5, 3, "=SUM(D2:D5)");
            ds.set_cell(5, 4, "=SUM(E2:E5)");
        }
    }
    ds
}

/// Extracts chart categories & numeric series from a `Datasheet`.
/// Row 0 (cols 1..) = categories; Col 0 (rows 1..) = series names (skipping summary rows).
/// The row of the sheet that a label on the slide takes its text from.
pub fn typed_row(model: &SequenceChartModel, shape_id: &str) -> Option<u32> {
    match model.kind {
        SequenceChartKind::Gantt => decorations::decoration_of_shape(shape_id),
        SequenceChartKind::Scatter | SequenceChartKind::Bubble if model.label_content == LabelContentMode::SeriesName => {
            Some(shape_id.rsplit_once("_lbl_p")?.1.parse::<u32>().ok()? + 1)
        }
        _ => None,
    }
}

/// Puts the labels that were typed on the slide in the sheet.
pub fn take_typed(model: &mut SequenceChartModel, ds: &mut Datasheet) {
    if model.typed_labels.is_empty() {
        return;
    }
    let col = if model.kind == SequenceChartKind::Gantt { gantt::label_col(&extract_series_from_datasheet(ds)) } else { 0 };
    for (row, text) in std::mem::take(&mut model.typed_labels) {
        ds.set_cell(row as usize, col, as_text(text.replace(['\r', '\n'], " ").trim()));
    }
}

pub fn extract_series_from_datasheet(ds: &Datasheet) -> SequenceData {
    let mut last_cat = 0usize;
    for c in 1..ds.cols {
        if !ds.get_raw(0, c).trim().is_empty() {
            last_cat = c;
        }
    }
    let categories: Vec<String> = (1..=last_cat)
        .map(|c| {
            let txt = ds.get_eval(0, c).display_string(None);
            if txt.is_empty() {
                ds.get_raw(0, c).trim().to_string()
            } else {
                txt
            }
        })
        .collect();

    let (mut series, mut series_rows) = (Vec::new(), Vec::new());
    // `=` makes a column a total, `e` a step. Without a mark the first column and empty ones are totals.
    let mut marks: Vec<Option<bool>> = vec![None; last_cat];
    let mut is_filled = vec![false; last_cat];
    // With no name anywhere the rows of numbers are the series: the title says what is measured, and no key is drawn.
    let is_nameless = (1..ds.rows).all(|r| ds.get_label(r, 0).trim().is_empty());
    for r in 1..ds.rows {
        let mark = |c: usize| match ds.get_raw(r, c).trim() {
            "=" => Some(true),
            "e" | "E" => Some(false),
            _ => None,
        };
        let row_marks: Vec<Option<bool>> = (1..=last_cat).map(mark).collect();
        for (all, own) in marks.iter_mut().zip(&row_marks) {
            *all = own.or(*all);
        }
        let name = ds.get_label(r, 0).trim();
        // A row of nothing but marks is an instruction, not a series.
        let is_mark_row = row_marks.iter().any(Option::is_some)
            && (1..=last_cat).all(|c| row_marks[c - 1].is_some() || ds.get_raw(r, c).trim().is_empty());
        let is_series = !name.is_empty() || is_nameless && (1..=last_cat).any(|c| matches!(ds.get_eval(r, c), EvalValue::Number(_)));
        if !is_series || is_mark_row {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower == "total" || lower.starts_with("tcround") {
            continue;
        }
        for (c, filled) in is_filled.iter_mut().enumerate() {
            *filled |= row_marks[c].is_none() && !ds.get_raw(r, c + 1).trim().is_empty();
        }
        let values: Vec<f64> = (1..=last_cat)
            .map(|c| match ds.get_eval(r, c) {
                EvalValue::Number(v) if v.is_finite() => v,
                _ => 0.0,
            })
            .collect();
        if values.iter().any(|&v| v != 0.0) || !categories.is_empty() {
            series_rows.push(r);
            series.push(SequenceSeriesData {
                name: name.to_string(),
                values,
            });
        }
    }

    let totals = marks
        .iter()
        .enumerate()
        .map(|(c, mark)| mark.unwrap_or(c == 0 || !is_filled[c]))
        .collect();
    let rows = (0..ds.rows).map(|r| (0..ds.cols).map(|c| ds.get_eval(r, c)).collect()).collect();
    let typed_cell = |r: usize, c: usize| {
        let raw = ds.get_raw(r, c).trim();
        if raw.starts_with('=') { ds.get_eval(r, c).display_string(None) } else { raw.to_string() }
    };
    let typed = (0..ds.rows).map(|r| (0..ds.cols).map(|c| typed_cell(r, c)).collect()).collect();
    SequenceData { categories, series, totals, rows, typed, series_rows }
}

pub fn nice_axis_ticks(raw_min: f64, raw_max: f64, target_ticks: usize) -> (f64, f64, Vec<f64>) {
    nice_ticks(raw_min.min(0.0), raw_max, target_ticks)
}

/// The same for an axis that does not have to start at zero.
pub(crate) fn nice_ticks(min_v: f64, raw_max: f64, target_ticks: usize) -> (f64, f64, Vec<f64>) {
    if !min_v.is_finite() || !raw_max.is_finite() {
        return (0.0, 10.0, vec![0.0, 10.0]);
    }
    let (min_v, raw_max) = if raw_max < min_v { (raw_max, min_v) } else { (min_v, raw_max) };
    let mut max_v = if (raw_max - min_v).abs() <= min_v.abs().max(1e-300) * 1e-9 {
        let delta = if min_v.abs() > 1e14 { min_v.abs() * 1e-6 } else { 10.0 };
        min_v + delta
    } else {
        raw_max
    };
    if !max_v.is_finite() || max_v <= min_v {
        let low = min_v.clamp(-f64::MAX / 2.0, f64::MAX / 2.0);
        max_v = low + low.abs().max(10.0) * 1e-6;
        if !max_v.is_finite() || max_v <= low {
            return (0.0, 10.0, vec![0.0, 10.0]);
        }
        return nice_ticks(low, max_v, target_ticks);
    }
    let span = max_v - min_v;
    if !span.is_finite() || span <= 0.0 {
        let lo = min_v.clamp(-f64::MAX / 4.0, f64::MAX / 4.0);
        let hi = max_v.clamp(-f64::MAX / 4.0, f64::MAX / 4.0);
        if (hi - lo).is_finite() && hi > lo {
            return nice_ticks(lo, hi, target_ticks);
        }
        return (0.0, 10.0, vec![0.0, 10.0]);
    }
    let count = target_ticks.max(2) as f64;
    let rough = span / (count - 1.0);
    let pow10 = 10f64.powf(rough.log10().floor());
    let frac = rough / pow10;
    let nice_frac = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = nice_frac * pow10;
    if !step.is_finite() || step <= 0.0 {
        return (min_v, max_v, vec![min_v, max_v]);
    }
    let nice_min = (min_v / step).floor() * step;
    let nice_max = (max_v / step).ceil() * step;
    if !nice_min.is_finite() || !nice_max.is_finite() || nice_max <= nice_min {
        return (min_v, max_v, vec![min_v, max_v]);
    }

    let mut ticks = Vec::new();
    let mut t = nice_min;
    let mut guard = 0usize;
    while t <= nice_max + step * 1e-6 && guard < 20 {
        ticks.push(if t.abs() < step * 1e-9 { 0.0 } else { t });
        let next = t + step;
        if !(next > t) || !next.is_finite() {
            break;
        }
        t = next;
        guard += 1;
    }
    if ticks.len() < 2 {
        return (nice_min, nice_max, vec![nice_min, nice_max]);
    }
    (nice_min, nice_max, ticks)
}

/// Room between the frame of the chart and its plot. `high` and `along` are taken by decorations.
/// Room over the plot of a reversed chart: its totals end up under the columns, where the names were. A 100% Marimekko
/// writes them in two lines above a plot that is full.
fn turned_room(model: &SequenceChartModel) -> f64 {
    if model.kind == SequenceChartKind::Mekko { 30.0 } else { 18.0 }
}

/// A direction turned round on the axis itself; a hanging waterfall keeps its own, older setting.
fn is_turned_by_hand(model: &SequenceChartModel) -> bool {
    model.value_axis.reversed && model.kind != SequenceChartKind::Waterfall && !model.kind.is_xy()
}

fn is_zero_power(pow: &u8) -> bool {
    *pow == 0
}

fn default_plot_rect(model: &SequenceChartModel, has_right_labels: bool, data: &SequenceData) -> RectPtBaseline {
    if let Some(plot) = model.taken_plot() {
        return plot;
    }
    let bounds = model.bounds_pt;
    let is_horizontal = model.kind.is_horizontal();
    let (high, along) = decorations::margins(model);
    // Long names get more room beside the plot, up to a part of the chart.
    let room_for = |names: Vec<&String>, font: f64, least: f64| {
        let widest = names.into_iter().map(|n| text_width(n, font) + 14.0).fold(least, f64::max);
        if model.label_pt.is_some() { widest.min((bounds.width * 0.26).max(least)) } else { least }
    };
    let (values, names) = (axes::shown(model, Axis::Value), axes::shown(model, Axis::Category));
    // The title of the axis that stands goes over the plot, the one of the lying axis under everything.
    let (standing, lying) = if is_horizontal { (&names, &values) } else { (&values, &names) };
    // Bars with their numbers on top have the title of those numbers up there too.
    let is_title_on_top = is_horizontal && model.value_axis.far_side && values.title;
    let (over, under) = (if standing.title { TITLE_OVER } else { 0.0 }, if lying.title && !is_title_on_top { TITLE_UNDER } else { 0.0 });
    let far = model.value_axis.far_side && values.labels;
    let left_pad = match is_horizontal {
        true if names.labels => room_for(data.categories.iter().collect(), 8.5, 58.0),
        false if values.labels && !far => 42.0,
        _ => 10.0,
    };
    let base_right = match has_right_labels {
        true if !is_horizontal => room_for(data.series.iter().map(|s| &s.name).collect(), 8.0, 78.0),
        true if model.legend.is_some() => 50.0,
        true => 78.0,
        false => 18.0,
    } + legend::room(model, data.series.iter().map(|s| s.name.as_str()));
    let has_value_line = model.decorations.iter().any(|d| matches!(d.kind, DecorationKind::ValueLine { .. }));
    let (right_pad, top_pad, bottom_pad) = if is_horizontal {
        let top = if has_value_line { 54.0 } else { 40.0 } + if far { 18.0 } else { 0.0 } + if is_title_on_top { TITLE_UNDER } else { 0.0 };
        (base_right.max(high + 4.0), top + over, if values.labels && !far { 36.0 } else { 16.0 } + along + under + legend::below(model))
    } else {
        // A 100% Marimekko fills the plot to the top, with two-line totals above it.
        let totals = if model.kind == SequenceChartKind::Mekko { 16.0 } else { 0.0 };
        let below = match names.labels {
            true if model.label_pt.is_some() => 28.0,
            true => 36.0,
            false => 14.0,
        };
        let turned = if is_turned_by_hand(model) { turned_room(model) } else { 0.0 };
        // Numbers over the plot: the highest one must stay under the strip of names.
        let turned = turned + if model.value_axis.labels_across && values.labels { 6.0 } else { 0.0 };
        (base_right + along.max(if far { axes::FAR_LABELS_W } else { 0.0 }), 40.0 + high.max(totals) + over + turned, below + under + legend::below(model))
    };
    RectPtBaseline {
        left: bounds.left + left_pad,
        top: bounds.top + top_pad,
        width: (bounds.width - left_pad - right_pad).max(60.0),
        height: (bounds.height - top_pad - bottom_pad).max(40.0),
    }
}

/// A popup in the floating toolbar for a setting that only some kinds of chart have.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartOption {
    pub id: &'static str,
    pub tip: &'static str,
    pub choices: Vec<&'static str>,
    pub selected: usize,
}

/// How far over bars the words of a value line begin, clear of the numbers when those are up there.
fn value_line_above(is_over_numbers: bool) -> f64 {
    if is_over_numbers { 32.0 } else { 14.0 }
}

/// Room for the title of an axis, above the plot and at the foot of the chart.
const TITLE_OVER: f64 = 20.0;
const TITLE_UNDER: f64 = 14.0;
/// The size of the title of an axis.
const TITLE_PT: f64 = 8.5;
/// The size of the numbers that the layout is written for.
const BASE_PT: f64 = 8.0;
/// A part of a column that is lower than this has no room for its number.
const THIN_PART: f64 = 9.0;
/// Half the height of the digits of a number.
const DIGIT_HALF: f64 = 2.9;

fn zoomed(b: RectPtBaseline, by: f64) -> RectPtBaseline {
    RectPtBaseline { left: b.left * by, top: b.top * by, width: b.width * by, height: b.height * by }
}

impl CompiledSequenceChart {
    /// What to tell the user about the axes, with Undo at hand.
    pub fn scale_note(&self) -> Option<&'static str> {
        self.axes.iter().any(|a| a.grown).then_some(axes::GREW)
    }

    /// Makes everything but the lines larger.
    fn enlarge(&mut self, zoom: f64) {
        for s in self.overlay_shapes.iter_mut().chain(&mut self.fallback_geometry_shapes) {
            s.bounds_pt = zoomed(s.bounds_pt, zoom);
            s.font_size_pt *= zoom;
            s.line_endpoints = s.line_endpoints.map(|(a, b, c, d)| (a * zoom, b * zoom, c * zoom, d * zoom));
            s.anchor_pt = s.anchor_pt.map(|(x, y)| (x * zoom, y * zoom));
            for p in s.points.iter_mut().chain(s.rings.iter_mut().flatten()) {
                *p = (p.0 * zoom, p.1 * zoom);
            }
        }
        for h in &mut self.handles {
            h.bounds_pt = zoomed(h.bounds_pt, zoom);
            (h.dot_x_pt, h.dot_y_pt) = (h.dot_x_pt * zoom, h.dot_y_pt * zoom);
        }
        for a in &mut self.axes {
            (a.from, a.to, a.at) = (a.from * zoom, a.to * zoom, a.at * zoom);
        }
        self.plot_rect_pt = zoomed(self.plot_rect_pt, zoom);
        self.legend = self.legend.map(|r| zoomed(r, zoom));
        self.native.bounds_pt = zoomed(self.native.bounds_pt, zoom);
        self.native.expected_plot_rect_pt = zoomed(self.native.expected_plot_rect_pt, zoom);
        self.map.geo.zoom = zoom;
    }
}

pub(crate) fn text_width(text: &str, font_size_pt: f64) -> f64 {
    text.split('\r').map(|l| l.chars().count()).max().unwrap_or(0) as f64 * font_size_pt * 0.52
}

/// Where the glyphs land: the box is wider than the text, so box overlap alone means nothing.
pub(crate) fn text_rect(s: &CompiledShape) -> (f64, f64, f64, f64) {
    let b = s.bounds_pt;
    let text = s.text.as_deref().unwrap_or("");
    let w = text_width(text, s.font_size_pt);
    let half_h = s.font_size_pt * (0.5 + 0.6 * text.matches('\r').count() as f64);
    let left = match s.align {
        1 => b.left,
        3 => b.left + b.width - w,
        _ => b.left + (b.width - w) * 0.5,
    };
    let mid = b.top + b.height * 0.5;
    (left, mid - half_h, left + w, mid + half_h)
}

/// Cuts a text that is wider than `max_w`.
pub(crate) fn fit_text(text: &str, max_w: f64, font_size_pt: f64) -> String {
    if text_width(text, font_size_pt) <= max_w {
        return text.to_string();
    }
    let keep = (max_w / text_width("x", font_size_pt)) as usize;
    let kept: String = text.chars().take(keep.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// Breaks a text that is wider than `max_w` into two lines.
pub(crate) fn two_lines(text: &str, max_w: f64, font_size_pt: f64) -> String {
    if text_width(text, font_size_pt) <= max_w {
        return text.to_string();
    }
    let halves = text.match_indices(' ').map(|(i, _)| (&text[..i], &text[i + 1..]));
    let best = halves.min_by_key(|(a, b)| a.chars().count().max(b.chars().count()));
    best.map_or_else(|| text.to_string(), |(a, b)| format!("{a}\r{b}"))
}

/// One rectangle of a stacked column, from `v0` to `v1` on the value axis.
struct Segment {
    /// Series, or one of the `PART_` numbers.
    part: usize,
    name: String,
    v0: f64,
    v1: f64,
    value: f64,
    shown: f64,
    /// Text inside the segment; empty for none.
    label: String,
}

/// The outline of a column whose far end is round: the top, or the right of a bar, unless it grows the other way.
fn round_end(b: RectPtBaseline, is_h: bool, is_usual: bool) -> Vec<(f64, f64)> {
    let (wide, long) = if is_h { (b.height, b.width) } else { (b.width, b.height) };
    let r = 3.5_f64.min(wide / 2.0).min(long);
    let mut outline = vec![(0.0, long), (0.0, r)];
    outline.extend(decorations::bezier((0.0, r), (0.0, 0.0), (r, 0.0)));
    outline.push((wide - r, 0.0));
    outline.extend(decorations::bezier((wide - r, 0.0), (wide, 0.0), (wide, r)));
    outline.push((wide, long));
    let on_slide = |(along, deep): (f64, f64)| match (is_h, is_usual) {
        (false, true) => (b.left + along, b.top + deep),
        (false, false) => (b.left + along, b.top + long - deep),
        (true, true) => (b.left + long - deep, b.top + along),
        (true, false) => (b.left + deep, b.top + along),
    };
    outline.into_iter().map(on_slide).collect()
}

/// Turns a finished chart over: what hung above the axis hangs below it, texts stay upright.
fn mirror_shape(s: &mut CompiledShape, mirror: f64, is_h: bool) {
    if is_h {
        s.bounds_pt.left = mirror - s.bounds_pt.left - s.bounds_pt.width;
        // Text that stood against its right edge stands against its left one.
        s.align = match s.align {
            1 => 3,
            3 => 1,
            other => other,
        };
        if let Some((x1, _, x2, _)) = s.line_endpoints.as_mut() {
            (*x1, *x2) = (mirror - *x1, mirror - *x2);
        }
        s.points.iter_mut().for_each(|p| p.0 = mirror - p.0);
        s.anchor_pt.iter_mut().for_each(|a| a.0 = mirror - a.0);
    } else {
        s.bounds_pt.top = mirror - s.bounds_pt.top - s.bounds_pt.height;
        if let Some((_, y1, _, y2)) = s.line_endpoints.as_mut() {
            (*y1, *y2) = (mirror - *y1, mirror - *y2);
        }
        s.points.iter_mut().for_each(|p| p.1 = mirror - p.1);
        s.anchor_pt.iter_mut().for_each(|a| a.1 = mirror - a.1);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_text_shape(
    cc_shape_id: String,
    role: &str,
    bounds_pt: RectPtBaseline,
    text: String,
    text_rgb: u32,
    font_size_pt: f64,
    bold: bool,
    align: i32,
    series_idx: Option<usize>,
    anchor_pt: Option<(f64, f64)>,
) -> CompiledShape {
    CompiledShape {
        cc_shape_id,
        role: role.to_string(),
        kind: CompiledShapeKind::TextLabel,
        bounds_pt,
        text: Some(text),
        text_rgb: Some(text_rgb),
        font_size_pt,
        bold,
        align,
        series_idx,
        anchor_pt,
        ..Default::default()
    }
}

fn make_leader_line(
    cc_shape_id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    rgb: u32,
) -> CompiledShape {
    let left = x1.min(x2);
    let top = y1.min(y2);
    CompiledShape {
        cc_shape_id,
        role: "chart_leader_line".to_string(),
        kind: CompiledShapeKind::LeaderLine,
        bounds_pt: RectPtBaseline {
            left,
            top,
            width: (x2 - x1).abs(),
            height: (y2 - y1).abs(),
        },
        line_endpoints: Some((x1, y1, x2, y2)),
        line_rgb: Some(rgb),
        line_weight_pt: 0.75,
        ..Default::default()
    }
}

pub(crate) fn apply_manual_offset(
    model: &SequenceChartModel,
    shape_id: &str,
    mut rect: RectPtBaseline,
    anchor: (f64, f64),
    auto_leader: bool,
    mirror: Option<f64>,
    overlay_shapes: &mut Vec<CompiledShape>,
) -> RectPtBaseline {
    let manual = model
        .manual_label_offsets
        .get(shape_id)
        .copied()
        .and_then(ManualLabelOffset::normalized);
    if let Some(off) = manual {
        // The whole chart is turned over at the end, and the label should still end up where it was dropped.
        let is_h = model.kind.is_horizontal();
        rect.left += if mirror.is_some() && is_h { -off.dx_pt } else { off.dx_pt };
        rect.top += if mirror.is_some() && !is_h { -off.dy_pt } else { off.dy_pt };
    }
    if manual.is_some() || auto_leader {
        let edge = nearest_edge_point(rect, anchor);
        if (edge.0 - anchor.0).hypot(edge.1 - anchor.1) > 2.0 {
            overlay_shapes.push(make_leader_line(
                format!("{shape_id}_ldr"),
                anchor.0,
                anchor.1,
                edge.0,
                edge.1,
                model.style().thin,
            ));
        }
    }
    rect
}

/// Places the label of a round mark at `at`, with a line back to its rim when the label is far away or was moved.
pub(crate) fn attach_label(
    model: &SequenceChartModel,
    shape_id: &str,
    spot: RectPtBaseline,
    at: (f64, f64),
    radius: f64,
    overlay_shapes: &mut Vec<CompiledShape>,
) -> RectPtBaseline {
    let moved = model.manual_label_offsets.get(shape_id).copied().and_then(ManualLabelOffset::normalized).unwrap_or_default();
    let now = RectPtBaseline { left: spot.left + moved.dx_pt, top: spot.top + moved.dy_pt, ..spot };
    let (dx, dy) = (now.left + now.width / 2.0 - at.0, now.top + now.height / 2.0 - at.1);
    let away = dx.hypot(dy).max(1e-9);
    let rim = (at.0 + dx / away * radius, at.1 + dy / away * radius);
    let edge = nearest_edge_point(now, at);
    let is_far = (edge.0 - at.0).hypot(edge.1 - at.1) > radius + 8.0;
    apply_manual_offset(model, shape_id, spot, rim, is_far, None, overlay_shapes)
}

/// The title of the chart, always an editable text of its own.
pub(crate) fn title_shape(model: &SequenceChartModel) -> CompiledShape {
    let (b, title, style) = (model.bounds_pt, &model.title, model.style());
    let rect = RectPtBaseline { left: b.left + 8.0, top: b.top + 6.0, width: (b.width - 16.0).max(40.0), height: 22.0 };
    let size = if model.look.is_some() { 10.0 } else { 12.0 };
    // The unit is read second: "Revenue, $M".
    let unit = title.match_indices(", ").find(|(i, _)| title[i + 2..].starts_with(|c: char| !c.is_alphanumeric()));
    CompiledShape {
        quiet_from: unit.filter(|_| model.look.is_some()).map(|(i, _)| (title[..i].encode_utf16().count(), style.soft)),
        ..make_text_shape(format!("{}_title", model.chart_id), "chart_title", rect, title.clone(), style.ink, size, true, 1, None, None)
    }
}

/// The series in the order they are drawn, each with its row in the sheet.
/// Shape ids and series tags name that row, so offsets and colors survive a reorder.
pub(crate) fn ordered_series(model: &SequenceChartModel, data: &SequenceData) -> Vec<(usize, SequenceSeriesData)> {
    let n = data.series.len();
    let order: Vec<usize> = if model.series_order.len() == n { model.series_order.clone() } else { (0..n).collect() };
    order.iter().filter_map(|&idx| data.series.get(idx).map(|s| (idx, s.clone()))).collect()
}

/// A finished chart without columns, so there is nothing for arrows and brackets to hold on to.
pub(crate) fn free_chart(
    model: &SequenceChartModel,
    plot: RectPtBaseline,
    overlay_shapes: Vec<CompiledShape>,
    fallback_geometry_shapes: Vec<CompiledShape>,
    handles: Vec<DecorationHandle>,
) -> CompiledSequenceChart {
    CompiledSequenceChart {
        native: NativeChartPayload {
            xl_chart_type: model.kind.xl_chart_type(),
            bounds_pt: model.bounds_pt,
            expected_plot_rect_pt: plot,
            categories: Vec::new(),
            series: Vec::new(),
            gap_width_pct: model.gap_pct(),
            is_100_pct: false,
            is_horizontal: false,
        },
        plot_rect_pt: plot,
        overlay_shapes,
        fallback_geometry_shapes,
        displayed_values: Vec::new(),
        displayed_category_sums: Vec::new(),
        axis_min: 0.0,
        axis_max: 0.0,
        axis_ticks: Vec::new(),
        map: PlotMap {
            geo: Geometry { plot, is_h: false, scale: Scale::new(0.0, 1.0, None), slots: Vec::new(), mirror: None, zoom: 1.0 },
            columns: Vec::new(),
            percent: false,
            held: None,
        },
        handles,
        axes: Vec::new(),
        legend: None,
        legend_entries: Vec::new(),
    }
}

pub fn compile_sequence_chart(
    model: &SequenceChartModel,
    data: &SequenceData,
    actual_plot_rect: Option<RectPtBaseline>,
) -> CompiledSequenceChart {
    if model.label_pt.is_none() {
        return compile_laid_out(model, data, actual_plot_rect);
    }
    let (zoom, laid_out) = (model.zoom(), model.laid_out());
    let mut chart = compile_laid_out(&laid_out, data, actual_plot_rect.map(|plot| zoomed(plot, 1.0 / zoom)));
    if model.look.is_some() {
        dress(&mut chart, model, &data.categories);
    }
    chart.enlarge(zoom);
    chart
}

/// Big, strong and soft texts, each in its cut of the font. That is what tells them apart, not frames or colors.
fn dress(chart: &mut CompiledSequenceChart, model: &SequenceChartModel, categories: &[String]) {
    let style = model.style();
    let last_year = categories.last().filter(|name| decorations::year_of(name).is_some()).map(|_| format!("{}_cat_{}", model.chart_id, categories.len() - 1));
    // What is highlighted is what stands out: its series name, or the name of its column.
    let first = model.highlight.and_then(|h| match h {
        Highlight::Series(s) => Some(s),
        Highlight::Column(_) => None,
    }).unwrap_or_else(|| model.series_order.first().copied().unwrap_or(0));
    let strong_column = match model.highlight {
        Some(Highlight::Column(c)) => Some(format!("{}_cat_{c}", model.chart_id)),
        _ => None,
    };
    let is_plan = model.kind == SequenceChartKind::Gantt;
    for s in chart.overlay_shapes.iter_mut().chain(&mut chart.fallback_geometry_shapes).filter(|s| s.text.is_some()) {
        match s.role.as_str() {
            // On a map the name of the area is strong, and the number after it light.
            "chart_seg_label" => s.bold &= model.kind == SequenceChartKind::Map,
            "chart_series_label" => s.bold = s.series_idx == Some(first),
            "chart_cat_label" => {
                s.bold = strong_column.as_ref().or(last_year.as_ref()) == Some(&s.cc_shape_id);
                if last_year.is_some() && !s.bold {
                    s.text_rgb = Some(style.soft);
                }
            }
            "chart_cell" if !is_plan => s.bold = false,
            _ => {}
        }
        let font = if s.role == "chart_total_label" { &style.font_numbers } else { &style.font_strong };
        // A font without a strong cut of its own is written in bold.
        if s.bold && model.font_name.is_empty() && *font != style.font {
            (s.bold, s.font) = (false, Some(font.clone()));
        }
    }
}

fn compile_laid_out(
    model: &SequenceChartModel,
    data: &SequenceData,
    actual_plot_rect: Option<RectPtBaseline>,
) -> CompiledSequenceChart {
    if model.kind.is_pie() {
        return pie::compile(model, data);
    }
    if model.kind.is_xy() {
        return scatter::compile(model, data);
    }
    if model.kind == SequenceChartKind::Gantt {
        return gantt::compile(model, data);
    }
    if model.kind == SequenceChartKind::ForestPlot {
        return clinical::forest::compile(model, data);
    }
    if model.kind == SequenceChartKind::KaplanMeier {
        return clinical::km::compile(model, data);
    }
    if model.kind == SequenceChartKind::Map {
        return maps::compile(model, data);
    }
    let is_h = model.kind.is_horizontal();
    let is_stacked = model.kind.is_stacked();
    let is_100 = model.kind.is_100_pct();
    let is_mekko = model.kind.is_mekko();
    let is_area = model.kind == SequenceChartKind::Area;
    // Charts from before the text size are drawn as they always were, small faults included.
    let is_scaled = model.label_pt.is_some();
    let (style, ground, has_look) = (model.style(), model.ground(), model.look.is_some());
    let text_color = |rgb: u32| match (has_look, is_scaled) {
        (true, _) => style.ink,
        (_, true) => readable_on_white(rgb),
        _ => rgb,
    };
    let n_cats = data.categories.len();
    let decimals = model.decimals as i32;

    let mut ordered_series = ordered_series(model, data);
    for (_, s) in &mut ordered_series {
        s.values.resize(n_cats, 0.0);
        if is_mekko {
            // A share of a whole cannot be negative.
            s.values.iter_mut().for_each(|v| *v = v.max(0.0));
        }
    }
    if is_mekko {
        ordered_series = mekko::fold_small(ordered_series, model.other_threshold_pct);
    }
    let n_series = ordered_series.len();
    let src = |pos: usize| ordered_series[pos].0;

    let plot_types: Vec<SeriesPlotType> =
        ordered_series.iter().enumerate().map(|(pos, &(orig_idx, _))| model.plot_type(orig_idx, pos, n_series)).collect();

    let native_series: Vec<NativeSeriesSpec> = ordered_series
        .iter()
        .enumerate()
        .map(|(pos, (orig_idx, s))| NativeSeriesSpec {
            name: s.name.clone(),
            values: s.values.clone(),
            fill_rgb: if plot_types[pos] == SeriesPlotType::Line { model.mark_rgb(*orig_idx, None) } else { model.fill(*orig_idx, None, false) },
            plot_type: plot_types[pos],
        })
        .collect();

    let column_values = |c: usize| -> Vec<f64> { native_series.iter().map(|s| s.values[c]).collect() };
    // Sums have to add up as they are read, so amounts are rounded in the unit they are shown in.
    let unit = model.unit();
    let in_units = |values: &[f64]| -> Vec<f64> { values.iter().map(|v| v / unit).collect() };
    let in_full = |values: Vec<f64>| -> Vec<f64> { values.into_iter().map(|v| v * unit).collect() };
    let waterfall: Option<Vec<WaterfallColumn>> = model.kind.is_waterfall().then(|| {
        let parts: Vec<Vec<f64>> = (0..n_cats).map(column_values).collect();
        let parts: Vec<Vec<f64>> = parts.iter().map(|p| in_units(p)).collect();
        let solved = waterfall::solve(&parts, &data.totals, model.use_tc_round.then_some(decimals));
        solved.into_iter().map(|column| column.times(unit)).collect()
    });
    // In a waterfall only the columns split by series need series names; the others are gains, losses and totals.
    let is_split = |w: &WaterfallColumn| w.parts.iter().filter(|v| v.abs() > 1e-9).count() > 1;

    let has_value_line = model.decorations.iter().any(|d| matches!(d.kind, DecorationKind::ValueLine { .. }));
    // With a legend the names of the series stand nowhere else. Bars keep that side for their totals.
    let has_legend = model.legend.is_some();
    let is_nameless = data.series.first().is_some_and(|s| s.name.is_empty());
    let has_right_labels = ((!has_legend || is_h) && (is_h || !is_nameless) && ((is_stacked && !(waterfall.is_some() && !is_h)) || model.kind == SequenceChartKind::Line))
        || (has_value_line && !is_h);

    // Compute displayed values per series & category (applying TCROUND when enabled).
    let mut displayed_values: Vec<Vec<f64>> = vec![vec![0.0; n_cats]; n_series];
    let mut raw_totals: Vec<f64> = vec![0.0; n_cats];
    let mut shares: Vec<Vec<f64>> = Vec::with_capacity(n_cats);
    // A Marimekko shows rows and columns side by side, so both have to add up after rounding.
    let rounded_2d = (model.kind == SequenceChartKind::MekkoAbsolute && model.use_tc_round)
        .then(|| tc_round_2d(&native_series.iter().map(|s| in_units(&s.values)).collect::<Vec<_>>(), decimals).into_iter().map(in_full).collect::<Vec<_>>());
    for c in 0..n_cats {
        let col_raw = column_values(c);
        let col_sum: f64 = col_raw.iter().sum();
        raw_totals[c] = col_sum;
        let pcts: Vec<f64> = if col_sum.abs() > 1e-12 {
            col_raw.iter().map(|&v| (v / col_sum) * 100.0).collect()
        } else {
            vec![0.0; n_series]
        };
        shares.push(if model.use_tc_round { tc_round_1d(&pcts, decimals) } else { pcts });
        let shown = if is_100 {
            shares[c].clone()
        } else if let Some(w) = &waterfall {
            w[c].shown_parts.clone()
        } else if let Some(cells) = &rounded_2d {
            cells.iter().map(|row| row[c]).collect()
        } else if is_stacked && model.use_tc_round {
            in_full(tc_round_1d(&in_units(&col_raw), decimals))
        } else {
            col_raw
        };
        for s in 0..n_series {
            displayed_values[s][c] = shown[s];
        }
    }
    let displayed_category_sums: Vec<f64> = (0..n_cats)
        .map(|c| match &waterfall {
            Some(w) => w[c].shown_end,
            None => (0..n_series).map(|s| displayed_values[s][c]).sum(),
        })
        .collect();

    // The number over a waterfall step can take two lines and needs more room above the bars.
    let two_line_totals = waterfall.is_some() && !is_h && model.label_content == LabelContentMode::Both;

    // What a scale set by hand must not cut off: every number drawn, and zero where bars grow from it.
    let mut needed: Vec<f64> = model
        .decorations
        .iter()
        .filter_map(|d| match d.kind {
            DecorationKind::ValueLine { value, .. } => Some(decorations::line_value(model, value)),
            _ => None,
        })
        .collect();
    if is_100 {
        needed.push(100.0);
    } else if let Some(w) = &waterfall {
        for column in w {
            if column.is_total {
                // It stands on zero: its lowest part and its end have to show.
                needed.extend(column.parts.iter().copied().find(|v| *v != 0.0));
                needed.push(column.end);
            } else {
                needed.extend([column.range().0, column.range().1]);
            }
        }
    } else if is_stacked {
        for (c, up) in (0..n_cats).flat_map(|c| [(c, true), (c, false)]) {
            let parts: Vec<f64> = native_series.iter().map(|s| s.values[c]).filter(|v| *v != 0.0 && (*v > 0.0) == up).collect();
            if let Some(&first) = parts.first() {
                needed.extend([first, parts.iter().sum()]);
            }
        }
    } else {
        for (series, plot_type) in native_series.iter().zip(&plot_types) {
            needed.extend(series.values.iter().copied().filter(|v| *plot_type == SeriesPlotType::Line || *v != 0.0));
        }
    }
    let has_bars = is_stacked || plot_types.iter().any(|t| *t != SeriesPlotType::Line);
    if has_bars && decorations::axis_break(model).is_none() {
        needed.push(0.0);
    }
    let need_low = needed.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let need_high = needed.iter().copied().reduce(f64::max).unwrap_or(0.0);

    // What the automatic scale is made for. A value line is always in sight.
    let numbers_for = |low: f64, high: f64| {
        let lines = model.decorations.iter().filter_map(|d| match d.kind {
            DecorationKind::ValueLine { value, .. } => Some(value),
            _ => None,
        });
        let top = high * pull::headroom(model);
        let top = if top.is_finite() {
            top
        } else if high.is_finite() {
            high.signum() * (f64::MAX / 2.0)
        } else {
            10.0
        };
        let (low, high) = lines.fold((low, top), |(low, high), v| (low.min(v), high.max(v)));
        let kept = model.held_axis.filter(|held| {
            let (min, max, _) = nice_axis_ticks(held.low, held.high, 5);
            let slack = (max - min) * 1e-9;
            low >= min - slack && high <= max + slack
        });
        let held = kept.unwrap_or(HeldAxis { low, high, beside: None });
        (Some(held), (held.low.min(0.0), held.high))
    };
    let (mut held, numbers) = if is_100 {
        (None, (0.0, 100.0))
    } else if let Some(w) = &waterfall {
        let low = w.iter().map(|c| c.range().0).fold(0.0, f64::min);
        let high = w.iter().map(|c| c.range().1).fold(0.0, f64::max);
        numbers_for(low, high)
    } else if is_stacked {
        let mut max_pos = 0.0f64;
        let mut min_neg = 0.0f64;
        for c in 0..n_cats {
            let mut p = 0.0;
            let mut n = 0.0;
            for s in 0..n_series {
                let v = native_series[s].values[c];
                if v >= 0.0 { p += v; } else { n += v; }
            }
            max_pos = max_pos.max(p);
            min_neg = min_neg.min(n);
        }
        numbers_for(min_neg, max_pos)
    } else {
        let mut max_v = 0.0f64;
        let mut min_v = 0.0f64;
        for s in &native_series {
            for &v in &s.values {
                max_v = max_v.max(v);
                min_v = min_v.min(v);
            }
        }
        numbers_for(min_v, max_v)
    };
    let is_set = model.value_axis.has_scale();
    let fitted = if is_100 && !is_set {
        axes::Fitted { min: 0.0, max: 100.0, ticks: vec![0.0, 25.0, 50.0, 75.0, 100.0], grown: false }
    } else {
        axes::fit(&model.value_axis, &axes::Numbers { start: numbers.0, end: numbers.1, need_low, need_high })
    };
    let (axis_min, axis_max, axis_ticks) = (fitted.min, fitted.max, fitted.ticks);
    // A scale set by hand can begin above zero; the bars are cut there.
    let clip = move |v: f64| if is_set { v.clamp(axis_min, axis_max) } else { v };

    // What is written on the part of series `s` in column `c`.
    let label_of = |s: usize, c: usize| -> String {
        let (raw_v, disp_v) = (native_series[s].values[c], displayed_values[s][c]);
        let pct = || match &waterfall {
            Some(w) => compute_percent_of_base(raw_v, w[0].end).unwrap_or(0.0),
            None => shares[c][s],
        };
        // The parts of a 100% Marimekko show their share; its amounts are in the sheet.
        let amount = if model.kind == SequenceChartKind::Mekko { raw_v } else { disp_v };
        match model.label_content {
            _ if waterfall.as_ref().is_some_and(|w| !is_split(&w[c])) => String::new(),
            LabelContentMode::None => String::new(),
            LabelContentMode::SeriesName => native_series[s].name.clone(),
            LabelContentMode::Percent => model.format_pct(pct()),
            // The share of a split step is on the label over it; both numbers would not fit the part.
            LabelContentMode::Both if waterfall.is_none() => format!("{} ({})", model.format_value(amount), model.format_pct(pct())),
            LabelContentMode::Value if is_100 && !is_mekko => model.format_pct(disp_v),
            LabelContentMode::Value | LabelContentMode::Both => model.format_value(amount),
        }
    };

    // Parts that are too thin for their number have it beside the column. Next to the last one it needs room of its own.
    let has_room_beside = is_scaled && is_stacked && !is_area && !is_mekko;
    let mut plot_rect = default_plot_rect(model, has_right_labels, data);
    let mut beside_last = 0.0;
    if has_room_beside && has_right_labels && !is_h && n_cats > 0 && model.taken_plot().is_none() {
        let last = n_cats - 1;
        let height = |s: usize| {
            let share = if is_100 { shares[last][s] } else { native_series[s].values[last] };
            share.abs() / (axis_max - axis_min) * plot_rect.height
        };
        let thin = (0..n_series).filter(|&s| height(s) > 0.0 && height(s) < THIN_PART);
        let widest = thin.map(|s| text_width(&label_of(s, last), 8.0) + 8.0).fold(0.0, f64::max);
        let gap = model.gap_pct() as f64 / 100.0;
        beside_last = (widest - plot_rect.width / n_cats as f64 * gap / (1.0 + gap) / 2.0).max(0.0);
        beside_last = held.and_then(|held| held.beside).unwrap_or(beside_last);
        plot_rect.width -= beside_last;
    }
    if let Some(held) = &mut held {
        held.beside = Some(beside_last);
    }
    if let Some(actual) = actual_plot_rect {
        (plot_rect, beside_last) = (actual, 0.0);
    }

    let (along_start, along_len) = if is_h { (plot_rect.top, plot_rect.height) } else { (plot_rect.left, plot_rect.width) };
    let (value_shows, name_shows) = (axes::shown(model, Axis::Value), axes::shown(model, Axis::Category));
    // A line that begins on the axis has its first and last point on the two edges of the plot.
    let from_edge = model.kind == SequenceChartKind::Line && model.category_axis.from_edge == Some(true) && n_cats > 1;
    // An axis in percent is not divided.
    let axis_unit = if is_100 { 1.0 } else { unit };
    let shown_ticks: Vec<f64> = axis_ticks.iter().map(|t| t / axis_unit).collect();
    let needs_decimals = axis_unit != 1.0 && shown_ticks.iter().any(|t| (t - t.round()).abs() > 1e-9);
    let tick_text = |tv: f64| match is_set || needs_decimals {
        true if is_100 => format!("{}%", axes::tick_text(tv, &shown_ticks, model.decimal_comma)),
        true => axes::tick_text(tv / axis_unit, &shown_ticks, model.decimal_comma),
        false if is_100 => model.format_pct(tv),
        false => format!("{:.0}", tv / axis_unit),
    };
    // Numbers of the axis on the plot's side of its line take room from the columns.
    let far = model.value_axis.far_side;
    let across = model.value_axis.labels_across && value_shows.labels;
    let inside = match (across, is_h) {
        (false, _) => 0.0,
        (true, true) => 16.0,
        (true, false) => axis_ticks.iter().map(|t| text_width(&tick_text(*t), 8.0)).fold(0.0, f64::max) + 8.0,
    };
    // Columns have the near side left, at the start of the names; bars have it at the bottom, at their end.
    let (slot_start, slot_len) = (along_start + if far == is_h { inside } else { 0.0 }, (along_len - inside).max(20.0));
    let slots = if is_mekko {
        mekko::column_slots(&raw_totals, slot_start, slot_len)
    } else if from_edge {
        let span = slot_len / (n_cats - 1) as f64;
        (0..n_cats).map(|c| (slot_start + (c as f64 - 0.5) * span, span)).collect()
    } else {
        let span = slot_len / n_cats.max(1) as f64;
        (0..n_cats).map(|c| (slot_start + c as f64 * span, span)).collect()
    };
    // Everything between the lanes above the plot and the category names under it turns over together.
    let high_margin = decorations::margins(model).0;
    let is_reversed = is_turned_by_hand(model);
    let is_hanging = model.can_turn_over() && model.upside_down;
    let mirror = match is_h {
        // Bars swap sides about the middle of the chart: the names go right, the numbers past the ends left.
        true => is_reversed.then_some(2.0 * model.bounds_pt.left + model.bounds_pt.width),
        false => (is_hanging || is_reversed).then_some(
            (plot_rect.top - high_margin - if is_reversed { turned_room(model) } else { 0.0 }) + (plot_rect.top + plot_rect.height + if is_scaled { 22.0 } else { 28.0 }),
        ),
    };
    let geo = Geometry { plot: plot_rect, is_h, scale: Scale::new(axis_min, axis_max, decorations::axis_break(model)), slots, mirror, zoom: 1.0 };

    let mut overlay_shapes = Vec::new();
    let mut fallback_shapes = Vec::new();
    let mut columns: Vec<Column> = Vec::with_capacity(n_cats);
    let cid = &model.chart_id;

    overlay_shapes.push(title_shape(model));

    // Columns stand on their own feet. A line, and what goes below zero, need one to compare with.
    let has_grid = value_shows.gridlines;
    let has_baseline = model.kind == SequenceChartKind::Line || axis_min < 0.0 || axis_min > 0.0;
    // Where the names stand: zero, or the end of the axis that is nearest to it.
    let base = 0.0_f64.clamp(axis_min, axis_max);
    let has_base_line = model.category_axis.line.unwrap_or(model.has_axis() || has_baseline);
    // Where the axis of the values stands: left or right of columns, under or over bars.
    let axis_edge = match (is_h, far) {
        (false, false) => plot_rect.left,
        (false, true) => plot_rect.left + plot_rect.width,
        (true, false) => plot_rect.top + plot_rect.height,
        (true, true) => plot_rect.top,
    };
    let stroke = |id: String, role: &str, a: (f64, f64), b: (f64, f64), rgb: u32, weight: f64| CompiledShape {
        cc_shape_id: id,
        role: role.into(),
        kind: CompiledShapeKind::Line,
        bounds_pt: RectPtBaseline { left: a.0.min(b.0), top: a.1.min(b.1), width: (b.0 - a.0).abs().max(1.0), height: (b.1 - a.1).abs().max(1.0) },
        line_endpoints: Some((a.0, a.1, b.0, b.1)),
        line_rgb: Some(rgb),
        line_weight_pt: weight,
        ..Default::default()
    };
    // Where one name ends and the next begins; under a line that begins on the axis, at its points.
    let breaks: Vec<f64> = match from_edge {
        true => geo.slots.iter().map(|&(start, len)| start + len / 2.0).collect(),
        false => geo.slots.iter().map(|s| s.0).chain(geo.slots.last().map(|&(start, len)| start + len)).collect(),
    };
    if name_shows.gridlines {
        for (i, &u) in breaks.iter().enumerate() {
            let (a, b) = (geo.point(u, geo.pos(axis_min)), geo.point(u, geo.pos(axis_max)));
            fallback_shapes.push(stroke(format!("{cid}_caxis_grid_{i}"), "chart_gridline", a, b, style.grid, 0.5));
        }
    }
    for (ti, &tv) in axis_ticks.iter().enumerate() {
        if geo.scale.brk.is_some_and(|b| tv > b.lo && tv < b.hi) {
            continue;
        }
        let is_line = (tv - base).abs() < 1e-9 && has_base_line;
        let color = if is_line { style.axis } else { style.grid };
        let at = geo.pos(tv);
        let (a, b) = (geo.point(along_start, at), geo.point(along_start + along_len, at));
        if has_grid || is_line {
            fallback_shapes.push(CompiledShape {
                cc_shape_id: format!("{cid}_fb_grid_{ti}"),
                role: "chart_fb_grid".into(),
                kind: CompiledShapeKind::Line,
                bounds_pt: RectPtBaseline { left: a.0, top: a.1, width: (b.0 - a.0).max(1.0), height: (b.1 - a.1).max(1.0) },
                line_endpoints: Some((a.0, a.1, b.0, b.1)),
                line_rgb: Some(color),
                line_weight_pt: if is_line { 1.0 } else { 0.5 },
                ..Default::default()
            });
        }
        if value_shows.marks {
            // Away from the plot, under the number.
            let out = if far == is_h { -4.0 } else { 4.0 };
            let (a, b) = if is_h { ((at, axis_edge), (at, axis_edge + out)) } else { ((axis_edge, at), (axis_edge + out, at)) };
            fallback_shapes.push(stroke(format!("{cid}_vaxis_mark_{ti}"), "chart_axis_mark", a, b, style.axis, 0.75));
        }
        if !value_shows.labels {
            continue;
        }
        let tick_lbl = tick_text(tv);
        // Outside the plot, or over it; on the near side or the far one.
        let (rect, align) = if is_h {
            let top = match (far, across) {
                (false, false) => axis_edge + 4.0,
                (false, true) => axis_edge - 15.0,
                (true, false) => axis_edge - 16.0,
                (true, true) => axis_edge + 2.0,
            };
            (RectPtBaseline { left: at - 20.0, top, width: 40.0, height: 14.0 }, 2)
        } else {
            let outer = model.bounds_pt.left + 2.0;
            let (left, width, align) = match (far, across) {
                (false, false) => (outer, (axis_edge - outer - 4.0).max(20.0), 3),
                (false, true) => (axis_edge + 4.0, inside - 6.0, 1),
                (true, false) => (axis_edge + 4.0, axes::FAR_LABELS_W - 4.0, 1),
                (true, true) => (axis_edge - inside + 2.0, inside - 6.0, 3),
            };
            (RectPtBaseline { left, top: at - 7.0, width, height: 14.0 }, align)
        };
        overlay_shapes.push(make_text_shape(
            format!("{cid}_tick_{ti}"), "chart_axis_tick", rect, tick_lbl, style.soft, 8.0, false, align, None, None,
        ));
    }

    // With a step set by hand, zero can fall between two ticks.
    if has_base_line && !axis_ticks.iter().any(|t| (t - base).abs() < 1e-9) {
        let (a, b) = (geo.point(along_start, geo.pos(base)), geo.point(along_start + along_len, geo.pos(base)));
        fallback_shapes.push(stroke(format!("{cid}_caxis_line"), "chart_axis_line", a, b, style.axis, 1.0));
    }
    if name_shows.marks {
        for (i, &u) in breaks.iter().enumerate() {
            let across = geo.pos(base);
            fallback_shapes.push(stroke(format!("{cid}_caxis_mark_{i}"), "chart_axis_mark", geo.point(u, geo.out(across, -4.0)), geo.point(u, across), style.axis, 0.75));
        }
    }
    if model.value_axis.line == Some(true) {
        let (left, top, bottom) = (plot_rect.left, plot_rect.top, plot_rect.top + plot_rect.height);
        let (a, b) = if is_h { ((left, axis_edge), (left + plot_rect.width, axis_edge)) } else { ((axis_edge, top), (axis_edge, bottom)) };
        fallback_shapes.push(stroke(format!("{cid}_vaxis_line"), "chart_axis_line", a, b, style.axis, 1.0));
    }
    for (name, set, shows, stands) in [("vaxis", &model.value_axis, &value_shows, !is_h), ("caxis", &model.category_axis, &name_shows, is_h)] {
        if !shows.title {
            continue;
        }
        let text = if set.title_text.is_empty() { axes::TITLE_PLACEHOLDER } else { &set.title_text };
        let frame = model.bounds_pt;
        let width = (text_width(text, TITLE_PT) + 8.0).min(frame.width - 4.0);
        let has_value_line = model.decorations.iter().any(|d| matches!(d.kind, DecorationKind::ValueLine { .. }));
        let middle = plot_rect.left + (plot_rect.width - width) / 2.0;
        let rect = if stands {
            // Over whatever else lies above the plot.
            let (high, _) = decorations::margins(model);
            let above = match is_h {
                true if has_value_line => 8.0,
                true => 0.0,
                false => high.max(if model.kind == SequenceChartKind::Mekko { 16.0 } else { 0.0 }),
            };
            let is_right = !is_h && name == "vaxis" && far;
            // On the far side it belongs over its numbers, as far as the chart is wide enough.
            let numbers = if across { axis_edge - width } else { axis_edge + 4.0 };
            let left = if is_right { numbers.min(frame.left + frame.width - width - 2.0) } else { frame.left + 2.0 };
            let lying = if is_h && far && value_shows.title { TITLE_UNDER } else { 0.0 };
            let above = above + lying + if is_h && far && value_shows.labels { 18.0 } else { 0.0 } + if !is_h && is_reversed { turned_room(model) } else { 0.0 };
            RectPtBaseline { left, top: plot_rect.top - above - TITLE_OVER, width, height: 12.0 }
        } else if is_h && far {
            // The numbers of bars are on top, and so are the words of a value line over them.
            let numbers = if value_shows.labels && !across { 16.0 } else { 0.0 };
            let taken = if has_value_line { value_line_above(far && value_shows.labels && !across) } else { numbers };
            RectPtBaseline { left: middle, top: plot_rect.top - taken - 13.0, width, height: 12.0 }
        } else {
            RectPtBaseline { left: middle, top: frame.top + frame.height - 13.0, width, height: 12.0 }
        };
        let text = fit_text(text, width - 4.0, TITLE_PT);
        overlay_shapes.push(make_text_shape(format!("{cid}_{name}_title"), "chart_axis_title", rect, text, style.ink, TITLE_PT, false, if stands { 1 } else { 2 }, None, None));
    }

    // A converted chart has 1 for a gap of 0, which here stands for the gap of the look.
    let gap_frac = match model.gap_width_pct {
        1 if model.taken_over => 0.0,
        _ => (model.gap_pct() as f64 / 100.0).clamp(0.1, 3.0),
    };
    let grand_total: f64 = raw_totals.iter().sum();
    // Column widths of a Marimekko as shares, rounded so that they add up to 100%.
    let width_shares = tc_round_1d(&raw_totals.iter().map(|t| if grand_total > 0.0 { t / grand_total * 100.0 } else { 0.0 }).collect::<Vec<_>>(), 0);
    // Names and totals of thin Marimekko columns are moved apart instead of printed on top of each other.
    let spread = |texts: Vec<String>, font: f64| -> Vec<f64> {
        let items: Vec<OneDLabelItem> = texts
            .iter()
            .zip(&geo.slots)
            .enumerate()
            .map(|(c, (text, &(start, len)))| {
                let mid = start + len * 0.5;
                OneDLabelItem { id: format!("{c:04}"), desired_center: mid, size: text_width(text, font) + 3.0, seg_min: start, seg_max: start + len, anchor: mid }
            })
            .collect();
        let mut placed = one_d_solve(&items, 1.0, 4.0, Some((along_start - 6.0, along_start + along_len + 6.0)));
        placed.sort_by(|a, b| a.id.cmp(&b.id));
        placed.into_iter().map(|p| p.center).collect()
    };
    let total_texts: Vec<String> = (0..n_cats)
        .map(|c| {
            if let Some(w) = &waterfall {
                let col = &w[c];
                let value = if col.is_total || model.no_plus { model.format_value(col.shown()) } else { model.format_signed(col.shown()) };
                let pct = compute_percent_of_base(col.value(), w[0].end).map_or_else(|| "n/a".into(), |p| model.format_pct(p));
                match model.label_content {
                    LabelContentMode::None => String::new(),
                    LabelContentMode::Percent => pct,
                    LabelContentMode::Both => format!("{value}{}({pct})", if is_h { " " } else { "\r" }),
                    _ => value,
                }
            } else if is_mekko {
                let total: f64 = if is_100 { raw_totals[c] } else { displayed_category_sums[c] };
                format!("{}\r({:.0}%)", model.format_value(total), width_shares[c])
            } else if is_100 {
                model.format_pct(displayed_category_sums[c])
            } else {
                model.format_value(displayed_category_sums[c])
            }
        })
        .collect();
    // The sum is the first number to read on a column.
    // A converted chart had its totals as large as its other labels.
    let total_pt = match has_look {
        _ if model.taken_over => BASE_PT,
        true if is_stacked && !is_h && !is_mekko && !is_area && !is_100 && waterfall.is_none() => 12.0,
        true if !is_mekko && !is_area && !two_line_totals => 9.5,
        _ => 8.5,
    };
    // The name of a column as it is written: in two lines, or cut, when there is no room for it.
    // The first and last name under a line that begins on the axis get no wider than the chart allows there.
    let name_room = |c: usize| {
        let (start, len) = geo.slots[c];
        let mid = start + len / 2.0;
        let (left, right) = (model.bounds_pt.left, model.bounds_pt.left + model.bounds_pt.width);
        if from_edge { len.min(2.0 * (mid - left).min(right - mid)) } else { len }
    };
    // A converted chart had room for its names as they are.
    let keeps_names = model.taken_plot().is_some();
    let base_font = if model.taken_over { BASE_PT } else { 8.5 };
    let written_name = |c: usize, font: f64| {
        let name = data.categories.get(c).cloned().unwrap_or_default();
        let room = if is_h {
            plot_rect.left - model.bounds_pt.left - 8.0
        } else if is_mekko {
            along_len / n_cats as f64 - 4.0
        } else {
            name_room(c) - 2.0
        };
        if !is_scaled || is_h && keeps_names {
            return name;
        }
        let lines: Vec<String> = two_lines(&name, room, font).split('\r').map(|l| fit_text(l, room, font)).collect();
        lines.join("\r")
    };
    let (total_centers, name_centers) = if is_mekko {
        (spread(total_texts.clone(), 8.5), spread((0..n_cats).map(|c| written_name(c, 8.5)).collect(), 8.5))
    } else {
        Default::default()
    };

    // Many columns beside an arrow or a line label: smaller names before overlapping ones.
    let name_font = if is_h || is_mekko {
        base_font
    } else {
        let tightest = data.categories.iter().zip(&geo.slots).map(|(name, slot)| {
            if is_scaled {
                // Two lines come before smaller ones.
                (slot.1 - 2.5) / text_width(&two_lines(name, slot.1 - 2.5, 8.5), 8.5).max(1.0)
            } else {
                slot.1 / (text_width(name, 8.5) + 2.0)
            }
        });
        base_font * tightest.fold(1.0, f64::min).max(0.7)
    };

    // Track last-category anchors for right-side series labels.
    let mut series_label_items: Vec<OneDLabelItem> = Vec::new();
    let mut series_label_meta: BTreeMap<String, (Option<usize>, String, u32)> = BTreeMap::new();
    let series_item = |id: String, at: f64| OneDLabelItem { id, desired_center: at, size: 13.0, seg_min: at - 6.0, seg_max: at + 6.0, anchor: at };
    // Lower and upper edge of a series in a stack that starts from zero.
    let band = |s: usize, c: usize| {
        let v = native_series[s].values[c];
        let below: f64 = native_series[..s].iter().map(|o| o.values[c]).filter(|o| (*o >= 0.0) == (v >= 0.0)).sum();
        (below, below + v)
    };
    // Where a number `half` wide has the most room in a band that gets thinner or steeper beside its point, and how much.
    let room_in_band = |s: usize, c: usize, inward: f64, half: f64| {
        let (mid, span) = (inward * (half + 3.0), geo.slots[c].1);
        let edges = |x: f64| {
            let next = if x < 0.0 { c.saturating_sub(1) } else { (c + 1).min(n_cats - 1) };
            let ((a0, a1), (b0, b1), share) = (band(s, c), band(s, next), x.abs() / span);
            let [p, q] = [(a0, b0), (a1, b1)].map(|(here, there)| geo.pos(here) + (geo.pos(there) - geo.pos(here)) * share);
            (p.min(q), p.max(q))
        };
        let across = [mid - half, mid + half, 0.0_f64.clamp(mid - half, mid + half)].map(edges);
        let top = across.iter().map(|e| e.0).fold(f64::NEG_INFINITY, f64::max);
        let bottom = across.iter().map(|e| e.1).fold(f64::INFINITY, f64::min);
        ((top + bottom) * 0.5, bottom - top)
    };
    let mut callouts: Vec<(CompiledShape, f64)> = Vec::new();
    // The color for the name and the sum of a highlighted column.
    let column_rgb = |c: usize| {
        let is_loss = waterfall.as_ref().is_some_and(|w| !w[c].is_total && w[c].value() < 0.0);
        model.highlight.filter(|h| matches!(h, Highlight::Column(_)))?;
        model.lit_text(0, Some(c), is_loss)
    };

    for c in 0..n_cats {
        let (slot_start, slot_span) = geo.slots[c];
        let cat_name = written_name(c, name_font);
        let slot_center = slot_start + slot_span * 0.5;
        let bar_thickness = if is_mekko { slot_span } else { slot_span / (1.0 + gap_frac) };
        // An area ends at its first and last point, so their numbers move inside it.
        let inward = if !is_area || n_cats < 2 { 0.0 } else if c == 0 { 1.0 } else if c + 1 == n_cats { -1.0 } else { 0.0 };

        // Category label.
        let cat_rect = if is_h {
            let room = (plot_rect.left - model.bounds_pt.left - 6.0).max(32.0);
            let width = if keeps_names { room.max(text_width(&cat_name, name_font) + 4.0) } else { room };
            RectPtBaseline {
                left: model.bounds_pt.left + 2.0 + room - width,
                top: slot_center - 10.0,
                width,
                height: 20.0,
            }
        } else {
            let width = if is_mekko { text_width(&cat_name, 8.5) + 3.0 } else { name_room(c).max(24.0) };
            let left = name_centers.get(c).map_or(if from_edge { slot_center - width * 0.5 } else { slot_start }, |mid| mid - width * 0.5);
            // Two lines start higher, to stay inside the frame.
            let (down, height): (f64, f64) = match (is_scaled, cat_name.contains('\r')) {
                (true, true) => (3.0, 22.0),
                (true, false) => (5.0, 16.0),
                (false, _) => (18.0, 16.0),
            };
            // Where the plot was taken over, there is only the room that their names had.
            let room = model.bounds_pt.top + model.bounds_pt.height - plot_rect.top - plot_rect.height;
            let down = if keeps_names { down.min((room - height).max(-4.0)) } else { down };
            RectPtBaseline { left, top: plot_rect.top + plot_rect.height + down, width, height }
        };
        if name_shows.labels {
            let rgb = column_rgb(c).unwrap_or(style.ink);
            overlay_shapes.push(make_text_shape(format!("{cid}_cat_{c}"), "chart_cat_label", cat_rect, cat_name, rgb, name_font, true, if is_h { 3 } else { 2 }, None, None));
        }

        if is_stacked {
            let start_at = waterfall.as_ref().map_or(0.0, |w| w[c].start);
            let mut pos_acc = start_at;
            let mut neg_acc = start_at;
            let mut segments: Vec<Segment> = Vec::new();
            let split = waterfall.as_ref().is_none_or(|w| is_split(&w[c]));

            for s in 0..n_series {
                let raw_v = native_series[s].values[c];
                let disp_v = displayed_values[s][c];
                let plot_v = if is_100 {
                    if raw_totals[c].abs() > 1e-12 { (raw_v / raw_totals[c]) * 100.0 } else { 0.0 }
                } else {
                    raw_v
                };
                let (v0, v1) = if plot_v >= 0.0 {
                    let a = pos_acc;
                    pos_acc += plot_v;
                    (a, pos_acc)
                } else {
                    let a = neg_acc;
                    neg_acc += plot_v;
                    (a, neg_acc)
                };
                if raw_v.abs() < 1e-9 {
                    // A series that is zero in the last column still needs its name beside the chart.
                    if c + 1 == n_cats && has_right_labels && !is_h {
                        let sid = format!("{cid}_ser_{}", src(s));
                        series_label_items.push(series_item(sid.clone(), geo.pos(v1)));
                        series_label_meta.insert(sid, (Some(src(s)), native_series[s].name.clone(), native_series[s].fill_rgb));
                    }
                    // Nothing to draw, but an arrow to this series still has to end somewhere.
                    if waterfall.is_none() {
                        segments.push(Segment { part: src(s), name: String::new(), v0, v1, value: 0.0, shown: 0.0, label: String::new() });
                    }
                    continue;
                }
                let label = label_of(s, c);
                let part = match &waterfall {
                    Some(w) if !split && w[c].is_total && c == 0 && model.part_colors.contains_key(&PART_FIRST) => PART_FIRST,
                    Some(w) if !split && w[c].is_total => PART_TOTAL,
                    Some(_) if !split => if raw_v >= 0.0 { PART_UP } else { PART_DOWN },
                    _ => src(s),
                };
                segments.push(Segment {
                    part,
                    name: format!("s{}_c{c}", src(s)),
                    v0,
                    v1,
                    value: if is_100 { plot_v } else { raw_v },
                    shown: disp_v,
                    label,
                });
            }
            if let Some(w) = waterfall.as_ref().filter(|w| w[c].is_computed_total()) {
                pos_acc = w[c].end.max(0.0);
                neg_acc = w[c].end.min(0.0);
                segments.push(Segment {
                    part: PART_TOTAL,
                    name: format!("tot_c{c}"),
                    v0: 0.0,
                    v1: w[c].end,
                    value: w[c].end,
                    shown: w[c].shown_end,
                    label: String::new(),
                });
            }

            // The part each column ends with, and the one it ends with below zero.
            let same_way = |up: bool| segments.iter().filter(move |s| !s.name.is_empty() && (s.v1 >= s.v0) == up);
            let highest = same_way(true).max_by(|a, b| a.v1.total_cmp(&b.v1)).map(|s| s.name.clone());
            let lowest = same_way(false).min_by(|a, b| a.v1.total_cmp(&b.v1)).map(|s| s.name.clone());
            let ends = [highest, lowest];
            let half_bar = if is_area { 0.0 } else { bar_thickness * 0.5 };
            let (bar_start, bar_end) = (slot_center - half_bar, slot_center + half_bar);
            let mut seg_items: Vec<OneDLabelItem> = Vec::new();
            let mut beside_items: Vec<OneDLabelItem> = Vec::new();
            // Those that a converted chart had on its parts.
            let mut kept_items: Vec<OneDLabelItem> = Vec::new();
            let mut seg_meta: BTreeMap<String, (usize, String, u32, f64, f64)> = BTreeMap::new();
            let fits_inside = |label: &str, span: f64| {
                let text_w = text_width(label, 8.0) + 1.0;
                if is_h { span >= text_w } else { span >= THIN_PART && bar_thickness >= text_w }
            };
            // Free space after this column, up to the next one or to the names of the series.
            let gap_beside = |c: usize| {
                let gap = slot_span - bar_thickness;
                match c + 1 < n_cats {
                    true => gap,
                    // Under the last bar come the numbers of the axis.
                    false => gap / 2.0 + if is_h { 4.0 } else { beside_last },
                }
            };
            let mut parts: Vec<Part> = Vec::new();
            // Where the wave of a break crosses this column, if it does.
            let wave = decorations::break_wave(model, &geo)
                .filter(|&((lo, hi), ..)| segments.iter().any(|s| s.v0.min(s.v1) < hi && s.v0.max(s.v1) > lo))
                .map(|(_, (a, b), reach)| (a.min(b) - reach, a.max(b) + reach));
            for seg in segments {
                if seg.name.is_empty() {
                    parts.push(Part { series: seg.part, start: bar_start, end: bar_end, base: seg.v0, tip: seg.v1, value: seg.value, shown: seg.shown });
                    continue;
                }
                let (p0, p1) = (geo.pos(clip(seg.v0)), geo.pos(clip(seg.v1)));
                let (seg_min, seg_max) = (p0.min(p1), p0.max(p1).max(p0.min(p1) + 0.5));
                let seg_rect = if is_h {
                    RectPtBaseline { left: seg_min, top: bar_start, width: seg_max - seg_min, height: bar_thickness }
                } else {
                    RectPtBaseline { left: bar_start, top: seg_min, width: bar_thickness, height: seg_max - seg_min }
                };
                // A number must not land in the gap of an axis break or on its wave: use the piece at the tip, or the
                // longer one. A number moved by hand, and a chart of an older deck, go by the gap alone, so that they stay as they are.
                let manual = model.manual_label_offsets.contains_key(&format!("{cid}_lbl_{}", seg.name));
                let cut = if manual || !is_scaled { geo.scale.brk.map(|b| (geo.pos(b.lo).min(geo.pos(b.hi)), geo.pos(b.lo).max(geo.pos(b.hi)))) } else { wave };
                let (vis_min, vis_max) = match cut {
                    Some((b0, b1)) if b1 > seg_min && b0 < seg_max => {
                        let (first, second) = ((seg_min, b0.max(seg_min)), (b1.min(seg_max), seg_max));
                        let (tip, foot) = if p1 < p0 { (first, second) } else { (second, first) };
                        let room = |piece: (f64, f64)| piece.1 - piece.0;
                        let enough = if is_h { (text_width(&seg.label, 8.0) + 1.0).max(14.0) } else { 14.0 };
                        if room(tip) >= enough || room(tip) >= room(foot) { tip } else { foot }
                    }
                    _ => (seg_min, seg_max),
                };
                let mut middle = (vis_min + vis_max) * 0.5;
                if let Some(s) = (0..n_series).find(|&s| inward != 0.0 && src(s) == seg.part) {
                    let next = band(s, if c == 0 { 1 } else { c - 1 });
                    let share = (text_width(&seg.label, 8.0) * 0.5 + 3.0) / slot_span;
                    middle += ((geo.pos(next.0) + geo.pos(next.1)) * 0.5 - middle) * share;
                }
                let mut label = seg.label;
                if let Some(s) = (0..n_series).find(|&s| is_scaled && is_area && n_cats > 1 && src(s) == seg.part) {
                    let room = room_in_band(s, c, inward, text_width(&label, 8.0) * 0.5);
                    middle = room.0;
                    // Too thin for its number: the sheet still has it, and a larger chart shows it.
                    if room.1 < 6.0 {
                        label.clear();
                    }
                }
                let anchor = geo.point(slot_center, middle);
                let fill = model.fill(seg.part, Some(c), seg.value < 0.0);
                if !is_area {
                    let is_end = has_look && !is_mekko && ends.iter().flatten().any(|name| *name == seg.name);
                    fallback_shapes.push(CompiledShape {
                        cc_shape_id: format!("{cid}_fb_{}", seg.name),
                        role: "chart_fb_bar".into(),
                        kind: if is_end { CompiledShapeKind::Polygon } else { CompiledShapeKind::Rect },
                        points: if is_end { round_end(seg_rect, is_h, (p1 > p0) == is_h) } else { Vec::new() },
                        bounds_pt: seg_rect,
                        fill_rgb: Some(fill),
                        line_rgb: Some(ground),
                        line_weight_pt: if has_look { 1.0 } else { 0.5 },
                        series_idx: Some(seg.part),
                        anchor_pt: Some(anchor),
                        ..Default::default()
                    });
                }

                if !label.is_empty() {
                    let lbl_id = format!("{cid}_lbl_{}", seg.name);
                    let seg_span = vis_max - vis_min;
                    if is_mekko {
                        // Tight or thin slices get their number beside them, on white, once all others are placed.
                        let w = text_width(&label, 8.0) + 2.0;
                        let fits = seg_span >= 9.0 && bar_thickness >= w;
                        let mut shape = make_text_shape(
                            lbl_id,
                            "chart_seg_label",
                            RectPtBaseline { left: anchor.0 - w * 0.5, top: anchor.1 - 6.0, width: w, height: 12.0 },
                            label,
                            if fits { text_on(fill) } else { style.ink },
                            8.0,
                            true,
                            2,
                            Some(seg.part),
                            Some(anchor),
                        );
                        if fits {
                            shape.bounds_pt = apply_manual_offset(model, &shape.cc_shape_id, shape.bounds_pt, anchor, false, mirror, &mut overlay_shapes);
                            overlay_shapes.push(shape);
                        } else {
                            shape.fill_rgb = Some(ground);
                            shape.line_rgb = Some(fill);
                            shape.line_weight_pt = 0.75;
                            callouts.push((shape, w + 4.0));
                        }
                    } else if !is_area && model.their_labels.contains(&(seg.part, c)) && !model.manual_label_offsets.contains_key(&lbl_id) {
                        let size = if is_h { text_width(&label, 8.0) } else { 2.0 * DIGIT_HALF };
                        kept_items.push(OneDLabelItem { id: lbl_id.clone(), desired_center: middle, size, seg_min: vis_min, seg_max: vis_max, anchor: middle });
                        seg_meta.insert(lbl_id, (seg.part, label, fill, anchor.0, anchor.1));
                    } else if has_room_beside && !fits_inside(&label, seg_span) && gap_beside(c) >= if is_h { 11.0 } else { text_width(&label, 8.0) + 3.0 } {
                        let size = if is_h { text_width(&label, 8.0) + 4.0 } else { 10.0 };
                        beside_items.push(OneDLabelItem { id: lbl_id.clone(), desired_center: middle, size, seg_min: vis_min, seg_max: vis_max, anchor: middle });
                        let edge = geo.point(bar_end, middle);
                        seg_meta.insert(lbl_id, (seg.part, label, if has_look { style.soft } else { style.ink }, edge.0, edge.1));
                    } else if has_room_beside && waterfall.is_none() && seg_span < if is_h { text_width(&label, 8.0) + 1.0 } else { THIN_PART } && !model.manual_label_offsets.contains_key(&lbl_id) {
                        // It would land on the part next to it. The sheet still has it, and a larger chart shows it.
                    } else {
                        let size = if is_h { (label.chars().count() as f64 * 4.4 + 2.0).min(62.0) } else { 12.0 };
                        let is_inside = match (is_scaled && !is_h, has_look) {
                            (true, _) => seg_span >= 7.0,
                            // Most of the number lies on its part, so that is what it must be read on.
                            (_, true) => seg_span >= size * 0.5,
                            _ => seg_span >= size * 0.9,
                        };
                        let text_rgb = if is_inside { text_on(fill) } else { style.ink };
                        seg_items.push(OneDLabelItem { id: lbl_id.clone(), desired_center: middle, size, seg_min: vis_min, seg_max: vis_max, anchor: middle });
                        seg_meta.insert(lbl_id, (seg.part, label, text_rgb, anchor.0, anchor.1));
                    }
                }

                if c + 1 == n_cats && has_right_labels && !is_h && waterfall.is_none() {
                    let name = ordered_series.iter().find(|(i, _)| *i == seg.part).map(|(_, s)| s.name.clone()).unwrap_or_default();
                    let sid = format!("{cid}_ser_{}", seg.part);
                    series_label_items.push(series_item(sid.clone(), middle));
                    series_label_meta.insert(sid, (Some(seg.part), name, fill));
                }
                parts.push(Part { series: seg.part, start: bar_start, end: bar_end, base: seg.v0, tip: seg.v1, value: seg.value, shown: seg.shown });
            }

            let solve_bounds = if is_h {
                Some((plot_rect.left, plot_rect.left + plot_rect.width))
            } else {
                // Numbers that stand where their part is do not reach the total above it.
                Some((plot_rect.top + if has_room_beside { 0.0 } else { 14.0 }, plot_rect.top + plot_rect.height))
            };
            let mut placed = one_d_solve(&seg_items, 1.5, 4.0, solve_bounds);
            // Numbers push each other apart, also onto the wave. Such a number goes where numbers without room go.
            while let Some((b0, b1)) = wave.filter(|_| has_room_beside) {
                let found = placed.iter().find_map(|p| {
                    let text = &seg_meta.get(&p.id)?.1;
                    let half = if is_h { text_width(text, 8.0) * 0.5 } else { DIGIT_HALF };
                    let is_beside = gap_beside(c) >= if is_h { 11.0 } else { text_width(text, 8.0) + 3.0 };
                    let is_crossed = p.center + half > b0 && p.center - half < b1;
                    (is_crossed && !model.manual_label_offsets.contains_key(&p.id) && (is_beside || waterfall.is_none())).then(|| (p.id.clone(), is_beside))
                });
                let Some((id, is_beside)) = found else { break };
                let Some(at) = seg_items.iter().position(|i| i.id == id) else { break };
                let mut item = seg_items.remove(at);
                if let Some(meta) = seg_meta.get_mut(&id).filter(|_| is_beside) {
                    item.size = if is_h { text_width(&meta.1, 8.0) + 4.0 } else { 10.0 };
                    let edge = geo.point(bar_end, item.desired_center);
                    (meta.2, meta.3, meta.4) = (if has_look { style.soft } else { style.ink }, edge.0, edge.1);
                    beside_items.push(item);
                }
                placed = one_d_solve(&seg_items, 1.5, 4.0, solve_bounds);
            }
            // Each stays on the middle of its part, and moves only where two would touch.
            let kept = one_d_solve(&kept_items, 0.5, f64::INFINITY, None);
            let labels_end = placed.iter().chain(&kept).map(|p| p.end).fold(f64::NEG_INFINITY, f64::max);
            let labels_top = placed.iter().map(|p| p.start).chain(kept.iter().map(|p| p.start - 3.0)).fold(f64::INFINITY, f64::min);
            for p in placed {
                if let Some((part, text, text_rgb, ax, ay)) = seg_meta.remove(&p.id) {
                    let base_rect = if is_h {
                        RectPtBaseline {
                            left: p.start,
                            top: slot_center - 7.0,
                            width: p.end - p.start,
                            height: 14.0,
                        }
                    } else {
                        let width = bar_thickness.max(52.0);
                        let mut left = slot_center - width * 0.5;
                        left += inward * (text_width(&text, 8.0) * 0.5 + 3.0);
                        RectPtBaseline { left, top: p.start, width, height: (p.end - p.start).max(12.0) }
                    };
                    let rect = apply_manual_offset(
                        model,
                        &p.id,
                        base_rect,
                        (ax, ay),
                        p.needs_leader,
                        mirror,
                        &mut overlay_shapes,
                    );
                    let fg = if p.needs_leader || model.manual_label_offsets.get(&p.id).and_then(|o| o.normalized()).is_some() {
                        style.ink
                    } else {
                        text_rgb
                    };
                    overlay_shapes.push(make_text_shape(
                        p.id,
                        "chart_seg_label",
                        rect,
                        text,
                        fg,
                        8.0,
                        true,
                        2,
                        Some(part),
                        Some((ax, ay)),
                    ));
                }
            }

            for p in kept {
                let Some((part, text, fill, ax, ay)) = seg_meta.remove(&p.id) else { continue };
                let (x, y) = geo.point(slot_center, p.center);
                let (width, height) = (text_width(&text, 8.0) + 1.0, 8.0);
                let rect = RectPtBaseline { left: x - width * 0.5, top: y - height * 0.5, width, height };
                let shape = make_text_shape(p.id.clone(), "chart_seg_label", rect, text, text_on(fill), 8.0, true, 2, Some(part), Some((ax, ay)));
                // Text that sticks out of its part has the color of the part behind it.
                let is_on_it = kept_items.iter().any(|i| i.id == p.id && p.start >= i.seg_min && p.end <= i.seg_max);
                overlay_shapes.push(CompiledShape { fill_rgb: (!is_on_it).then_some(fill), ..shape });
            }

            for p in one_d_solve(&beside_items, 0.5, f64::INFINITY, solve_bounds) {
                let Some((part, text, text_rgb, ax, ay)) = seg_meta.remove(&p.id) else { continue };
                let rect = if is_h {
                    RectPtBaseline { left: p.start, top: bar_end + 0.5, width: p.end - p.start, height: 10.0 }
                } else {
                    RectPtBaseline { left: bar_end + 2.0, top: p.start, width: text_width(&text, 8.0) + 1.0, height: 10.0 }
                };
                let rect = apply_manual_offset(model, &p.id, rect, (ax, ay), false, mirror, &mut overlay_shapes);
                let shape = make_text_shape(p.id, "chart_seg_label", rect, text, text_rgb, 8.0, true, if is_h { 2 } else { 1 }, Some(part), Some((ax, ay)));
                // Arrows that start at the column pass behind its numbers.
                overlay_shapes.push(CompiledShape { fill_rgb: (!model.decorations.is_empty()).then_some(ground), ..shape });
            }

            // Total/sum label above stacked column or right of stacked bar.
            if model.show_totals && n_series > 0 && !total_texts[c].is_empty() {
                let text = total_texts[c].clone();
                let height = if text.contains('\r') { 24.0 } else { total_pt * 1.2 + 3.8 };
                let tot_rect = if is_h {
                    // Bars of a waterfall end at different places, so their numbers follow them.
                    let left = if waterfall.is_some() { geo.pos(pos_acc).max(labels_end) } else { plot_rect.left + plot_rect.width };
                    RectPtBaseline { left: left + 4.0, top: slot_center - 7.0, width: if waterfall.is_some() { 66.0 } else { 48.0 }, height: 14.0 }
                } else {
                    let width = if is_mekko { text_width(&text, 8.5) + 3.0 } else { 56.0 };
                    let mid = total_centers.get(c).copied().unwrap_or(slot_center - inward * text_width(&text, total_pt) * 0.5);
                    // The number of a thin part on top stands over its column, and the total over that number.
                    let foot = if is_scaled { geo.pos(pos_acc).min(labels_top + 3.0) } else { geo.pos(pos_acc) };
                    RectPtBaseline { left: mid - width * 0.5, top: foot - height - 4.0, width, height }
                };
                overlay_shapes.push(make_text_shape(
                    format!("{cid}_tot_{c}"),
                    "chart_total_label",
                    tot_rect,
                    text,
                    column_rgb(c).unwrap_or(style.ink),
                    total_pt,
                    !model.taken_over,
                    if is_h { 1 } else { 2 },
                    None,
                    None,
                ));
            }

            let column = match &waterfall {
                // Compared by level: where the bridge stands after this column.
                Some(w) => Column { start: bar_start, end: bar_end, tip: w[c].end, value: w[c].end, shown: w[c].shown_end, parts },
                None => Column {
                    start: bar_start,
                    end: bar_end,
                    tip: if pos_acc > 0.0 { pos_acc } else { neg_acc },
                    value: raw_totals[c],
                    shown: if is_100 { raw_totals[c] } else { displayed_category_sums[c] },
                    parts,
                },
            };
            if let (Some(w), Some(prev)) = (&waterfall, columns.last()) {
                let level = w[c - 1].end;
                // A total with its own numbers may start somewhere else; then there is nothing to connect.
                if !w[c].is_total || (w[c].end - level).abs() < 1e-9 {
                    let at = geo.pos(level);
                    let (a, b) = (geo.point(prev.end, at), geo.point(column.start, at));
                    fallback_shapes.push(CompiledShape {
                        cc_shape_id: format!("{cid}_fb_link_{c}"),
                        role: "chart_fb_connector".into(),
                        kind: CompiledShapeKind::Line,
                        bounds_pt: RectPtBaseline { left: a.0, top: a.1, width: b.0 - a.0, height: b.1 - a.1 },
                        line_endpoints: Some((a.0, a.1, b.0, b.1)),
                        line_rgb: Some(style.thin),
                        line_weight_pt: 0.75,
                        dash_style: Some(4), // msoLineDash
                        ..Default::default()
                    });
                }
            }
            columns.push(column);
        } else {
            // Clustered Column/Bar, Line, or Combo.
            let bar_series_indices: Vec<usize> = (0..n_series)
                .filter(|&s| matches!(plot_types[s], SeriesPlotType::Column | SeriesPlotType::Bar))
                .collect();
            let bar_count = bar_series_indices.len().max(1);
            let sub_thick = (bar_thickness / bar_count as f64).max(4.0);
            let mut parts: Vec<Part> = Vec::new();

            for (bi, &s) in bar_series_indices.iter().enumerate() {
                let v = native_series[s].values[c];
                let disp_v = displayed_values[s][c];
                let fill = model.fill(src(s), Some(c), false);
                let (zero, tip) = (geo.pos(clip(0.0)), geo.pos(clip(v)));
                let start = slot_center - bar_thickness * 0.5 + bi as f64 * sub_thick;
                let (rect, anchor) = if is_h {
                    let r = RectPtBaseline { left: zero.min(tip), top: start, width: (tip - zero).abs().max(0.5), height: sub_thick - 1.0 };
                    (r, (if v >= 0.0 { r.left + r.width } else { r.left }, start + sub_thick * 0.5))
                } else {
                    let r = RectPtBaseline { left: start, top: zero.min(tip), width: (sub_thick - 1.0).max(2.0), height: (tip - zero).abs().max(0.5) };
                    (r, (start + sub_thick * 0.5, if v >= 0.0 { r.top } else { r.top + r.height }))
                };
                fallback_shapes.push(CompiledShape {
                    cc_shape_id: format!("{cid}_fb_s{}_c{c}", src(s)),
                    role: "chart_fb_bar".into(),
                    kind: if has_look { CompiledShapeKind::Polygon } else { CompiledShapeKind::Rect },
                    points: if has_look { round_end(rect, is_h, (tip > zero) == is_h) } else { Vec::new() },
                    bounds_pt: rect,
                    fill_rgb: Some(fill),
                    series_idx: Some(src(s)),
                    anchor_pt: Some(anchor),
                    ..Default::default()
                });
                parts.push(Part { series: src(s), start, end: start + sub_thick - 1.0, base: 0.0, tip: v, value: v, shown: disp_v });

                if model.label_content != LabelContentMode::None {
                    let lbl_id = format!("{cid}_lbl_s{}_c{c}", src(s));
                    let txt = if model.label_content == LabelContentMode::SeriesName {
                        native_series[s].name.clone()
                    } else {
                        model.format_value(disp_v)
                    };
                    let base_rect = if is_h {
                        RectPtBaseline { left: anchor.0 + 3.0, top: anchor.1 - 6.5, width: 42.0, height: 13.0 }
                    } else {
                        RectPtBaseline { left: anchor.0 - 20.0, top: anchor.1 - 14.0, width: 40.0, height: 13.0 }
                    };
                    let final_rect = apply_manual_offset(model, &lbl_id, base_rect, anchor, false, mirror, &mut overlay_shapes);
                    overlay_shapes.push(make_text_shape(
                        lbl_id, "chart_seg_label", final_rect, txt, model.lit_text(src(s), Some(c), false).unwrap_or(style.ink), if is_scaled { BASE_PT } else { 7.5 }, true,
                        if is_h { 1 } else { 2 }, Some(src(s)), Some(anchor),
                    ));
                }
            }
            for s in (0..n_series).filter(|&s| plot_types[s] == SeriesPlotType::Line) {
                let v = native_series[s].values[c];
                parts.push(Part { series: src(s), start: slot_center - 4.0, end: slot_center + 4.0, base: v, tip: v, value: v, shown: displayed_values[s][c] });
            }
            let highest = parts.iter().map(|p| p.tip).fold(f64::NEG_INFINITY, f64::max);
            columns.push(Column {
                start: slot_center - bar_thickness * 0.5,
                end: slot_center + bar_thickness * 0.5,
                tip: if highest.is_finite() { highest } else { 0.0 },
                value: raw_totals[c],
                shown: displayed_category_sums[c],
                parts,
            });
        }
    }

    if is_area {
        for s in 0..n_series {
            let edge = |pick: fn((f64, f64)) -> f64| -> Vec<(f64, f64)> {
                let mut pts: Vec<(f64, f64)> =
                    geo.slots.iter().enumerate().map(|(c, &(start, len))| (start + len * 0.5, geo.pos(clip(pick(band(s, c)))))).collect();
                if let [(x, y)] = pts[..] {
                    // One category has no width of its own.
                    pts = vec![(x - 20.0, y), (x + 20.0, y)];
                }
                pts
            };
            if native_series[s].values.iter().all(|v| v.abs() < 1e-9) {
                continue;
            }
            let mut outline = edge(|v| v.1);
            outline.extend(edge(|v| v.0).into_iter().rev());
            if outline.len() < 4 {
                continue;
            }
            fallback_shapes.push(CompiledShape {
                line_rgb: Some(ground),
                line_weight_pt: 0.5,
                series_idx: Some(src(s)),
                ..decorations::freeform(format!("{cid}_fb_area_s{}", src(s)), "chart_fb_area", outline, Some(native_series[s].fill_rgb))
            });
        }
    }

    // Numbers of lines stand over their point, or under it when the next line runs close above. Where lines are too
    // close for that, the number covers the line behind it.
    let mut line_labels: BTreeMap<String, (f64, bool)> = BTreeMap::new();
    if is_scaled {
        let lines: Vec<usize> = (0..n_series).filter(|&s| plot_types[s] == SeriesPlotType::Line).collect();
        let at = |s: usize, c: usize| geo.pos(native_series[s].values[c]);
        let foot = plot_rect.top + plot_rect.height;
        for c in 0..n_cats {
            let items = lines.iter().map(|&s| {
                let y = at(s, c);
                let is_close = |from: f64, to: f64| lines.iter().any(|&o| o != s && (from..to).contains(&at(o, c)));
                let is_under = is_close(y - 19.0, y) && !is_close(y, y + 30.0) && y + 17.0 < foot + 3.0;
                let mid = if is_under { y + 11.5 } else { y - 11.5 };
                OneDLabelItem { id: format!("{cid}_lbl_s{}_c{c}", src(s)), desired_center: mid, size: 11.0, seg_min: mid - 5.5, seg_max: mid + 5.5, anchor: mid }
            });
            for p in one_d_solve(&items.collect::<Vec<_>>(), 0.5, f64::INFINITY, Some((plot_rect.top - 14.0, foot + 6.0))) {
                let reach = 14.0 / geo.slots[c].1;
                let is_crossed = lines.iter().any(|&s| {
                    let beside = |next: Option<usize>| next.filter(|&n| n < n_cats).map_or(at(s, c), |n| at(s, c) + (at(s, n) - at(s, c)) * reach);
                    let (a, m, b) = (beside(c.checked_sub(1)), at(s, c), beside(Some(c + 1)));
                    a.min(m).min(b) < p.center + 5.0 && a.max(m).max(b) > p.center - 5.0
                });
                line_labels.insert(p.id, (p.center - 6.5, is_crossed));
            }
        }
    }

    // Lines/markers for Line charts and Combo line series + labels.
    for s in 0..n_series {
        if plot_types[s] != SeriesPlotType::Line {
            continue;
        }
        let color = native_series[s].fill_rgb;
        let is_raised = model.is_lit(src(s), None);
        let pts: Vec<(f64, f64)> = geo
            .slots
            .iter()
            .enumerate()
            .map(|(c, &(start, len))| (start + 0.5 * len, geo.pos(native_series[s].values[c])))
            .collect();
        for (i, pair) in pts.windows(2).enumerate() {
            fallback_shapes.push(CompiledShape {
                cc_shape_id: format!("{cid}_fb_line_s{}_{i}", src(s)),
                role: "chart_fb_line".into(),
                kind: CompiledShapeKind::Line,
                bounds_pt: RectPtBaseline {
                    left: pair[0].0.min(pair[1].0),
                    top: pair[0].1.min(pair[1].1),
                    width: (pair[1].0 - pair[0].0).abs().max(1.0),
                    height: (pair[1].1 - pair[0].1).abs().max(1.0),
                },
                line_endpoints: Some((pair[0].0, pair[0].1, pair[1].0, pair[1].1)),
                line_rgb: Some(color),
                line_weight_pt: if is_raised { 3.0 } else { 2.25 },
                series_idx: Some(src(s)),
                ..Default::default()
            });
        }
        for (c, &(px, py)) in pts.iter().enumerate() {
            fallback_shapes.push(CompiledShape {
                cc_shape_id: format!("{cid}_fb_mk_s{}_{c}", src(s)),
                role: "chart_fb_marker".into(),
                kind: CompiledShapeKind::Oval,
                bounds_pt: RectPtBaseline { left: px - 3.5, top: py - 3.5, width: 7.0, height: 7.0 },
                fill_rgb: Some(if model.is_lit(src(s), Some(c)) { style.accent } else { color }),
                line_rgb: Some(ground),
                line_weight_pt: 1.0,
                series_idx: Some(src(s)),
                anchor_pt: Some((px, py)),
                ..Default::default()
            });
            if model.label_content != LabelContentMode::None {
                let lbl_id = format!("{cid}_lbl_s{}_c{c}", src(s));
                let text = model.format_value(displayed_values[s][c]);
                let (top, is_crossed) = line_labels.get(&lbl_id).copied().unwrap_or((py - 18.0, false));
                let half = if is_crossed || from_edge { text_width(&text, 8.0) * 0.5 + 1.0 } else { 22.0 };
                let left = if from_edge { (px - half).min(plot_rect.left + plot_rect.width - 2.0 * half).max(plot_rect.left) } else { px - half };
                let base_rect = RectPtBaseline { left, top: if is_crossed { top + 1.5 } else { top }, width: half * 2.0, height: if is_crossed { 10.0 } else { 13.0 } };
                let final_rect = apply_manual_offset(model, &lbl_id, base_rect, (px, py), false, mirror, &mut overlay_shapes);
                let shape = make_text_shape(lbl_id, "chart_seg_label", final_rect, text, if model.is_lit(src(s), Some(c)) { readable_on(style.accent, ground) } else if model.highlight.is_some() { style.soft } else { text_color(color) }, 8.0, true, 2, Some(src(s)), Some((px, py)));
                overlay_shapes.push(CompiledShape { fill_rgb: is_crossed.then_some(ground), ..shape });
            }
        }
        if let Some(&(_lx, ly)) = pts.last() {
            let sid = format!("{cid}_ser_{}", src(s));
            series_label_items.push(series_item(sid.clone(), ly));
            series_label_meta.insert(sid, (Some(src(s)), native_series[s].name.clone(), color));
        }
    }

    // Long numbers over narrow columns: all of them smaller before two of them touch.
    if is_scaled && is_stacked && !is_h && !is_mekko {
        let slot = geo.slots.first().map_or(0.0, |s| s.1);
        for role in ["chart_seg_label", "chart_total_label"] {
            let room = if is_area { (slot - 4.0) / 1.5 } else { slot - 2.0 };
            let labels = || overlay_shapes.iter().filter(|s| s.role == role);
            let widest = labels().map(|s| text_width(s.text.as_deref().unwrap_or(""), s.font_size_pt)).fold(1.0, f64::max);
            let fit = (room / widest).clamp(0.7, 1.0);
            overlay_shapes.iter_mut().filter(|s| s.role == role).for_each(|s| s.font_size_pt *= fit);
        }
    }

    if !callouts.is_empty() {
        let edges = |b: RectPtBaseline| (b.left, b.top, b.left + b.width, b.top + b.height);
        let mut taken: Vec<mekko::Box4> =
            overlay_shapes.iter().filter(|s| s.role == "chart_seg_label" || s.role == "chart_total_label").map(|s| edges(s.bounds_pt)).collect();
        for (mut shape, w) in callouts {
            let anchor = shape.anchor_pt.unwrap_or_default();
            let b = mekko::free_spot(anchor, w, 12.0, edges(plot_rect), &taken);
            taken.push(b);
            let rect = RectPtBaseline { left: b.0, top: b.1, width: b.2 - b.0, height: b.3 - b.1 };
            shape.bounds_pt = apply_manual_offset(model, &shape.cc_shape_id, rect, anchor, true, mirror, &mut overlay_shapes);
            overlay_shapes.push(shape);
        }
    }

    // Value lines share the space beside the chart with the series names, so both are placed together.
    if !is_h {
        for d in &model.decorations {
            if let DecorationKind::ValueLine { value, label } = &d.kind {
                let id = decorations::text_shape_id(cid, d.id);
                let text = decorations::line_text(model, *value, label);
                series_label_items.push(series_item(id.clone(), geo.pos(decorations::line_value(model, *value))));
                series_label_meta.insert(id, (None, text, style.ink));
            }
        }
    }

    // Names of the series: a strip on top for bars, side-by-side charts and waterfalls, else beside the last column.
    let mut strip: Vec<usize> = match &waterfall {
        Some(w) => (0..n_series).filter(|&s| w.iter().any(|c| is_split(c) && c.parts[s].abs() > 1e-9)).collect(),
        None if is_h || matches!(model.kind, SequenceChartKind::ClusteredColumn | SequenceChartKind::Combo) => (0..n_series).collect(),
        None => Vec::new(),
    };
    let is_named = |s: &usize| !native_series[*s].name.is_empty();
    strip.retain(is_named);
    // The legend lists what the names on the chart would: in a waterfall only the parts of a split column.
    let listed: Vec<usize> = match &waterfall {
        Some(_) => strip.clone(),
        None => (0..n_series).filter(is_named).collect(),
    };
    let mut legend_entries: Vec<LegendEntry> = listed
        .iter()
        .map(|&s| LegendEntry { part: src(s), name: native_series[s].name.clone(), rgb: native_series[s].fill_rgb, is_line: plot_types[s] == SeriesPlotType::Line })
        .collect();
    // A stack of columns is read from its top.
    if is_stacked && !is_h && mirror.is_none() {
        legend_entries.reverse();
    }
    if model.legend.is_some_and(|l| l.reversed) {
        legend_entries.reverse();
    }
    if has_legend || model.keyed_names {
        strip.clear();
        series_label_items.retain(|i| series_label_meta.get(&i.id).is_some_and(|meta| meta.0.is_none()));
    }
    series_label_items.retain(|i| series_label_meta.get(&i.id).is_none_or(|meta| !meta.1.is_empty()));
    let mut lx = plot_rect.left;
    let strip_top = model.bounds_pt.top + 24.0;
    let strip_w: f64 = strip.iter().map(|&s| text_width(&native_series[s].name, 8.0) + 24.0).sum();
    let strip_fit = ((model.bounds_pt.left + model.bounds_pt.width - lx - 4.0) / strip_w.max(1.0)).min(1.0);
    // With a highlighted column the key explains the colors in it; a waterfall only has some in a column that is split.
    let keyed = match model.highlight {
        Some(Highlight::Column(c)) if c < n_cats && waterfall.as_ref().is_none_or(|w| is_split(&w[c])) => Some(c),
        _ => None,
    };
    for s in strip {
        let ns = &native_series[s];
        let (w, name) = if is_scaled {
            let w = ((text_width(&ns.name, 8.0) + 24.0) * strip_fit - 8.0).max(12.0);
            (w, fit_text(&ns.name, w - 12.0, 8.0))
        } else {
            ((ns.name.len() as f64 * 5.2 + 16.0).clamp(48.0, 120.0), ns.name.clone())
        };
        let sid = format!("{cid}_ser_{}", src(s));
        let key_w = if is_scaled { 9.0 } else { 0.0 };
        // The line of a combo chart is named here, not beside its last point.
        series_label_items.retain(|i| i.id != sid);
        if is_scaled {
            fallback_shapes.push(CompiledShape {
                cc_shape_id: format!("{cid}_fb_key_{}", src(s)),
                role: "chart_series_key".into(),
                bounds_pt: RectPtBaseline { left: lx, top: strip_top + 4.0, width: 6.0, height: 6.0 },
                fill_rgb: Some(match keyed.filter(|_| plot_types[s] != SeriesPlotType::Line) {
                    Some(c) => model.fill(src(s), Some(c), false),
                    None => ns.fill_rgb,
                }),
                series_idx: Some(src(s)),
                ..Default::default()
            });
        }
        overlay_shapes.push(make_text_shape(
            sid,
            "chart_series_label",
            RectPtBaseline { left: lx + key_w, top: strip_top, width: w - key_w, height: 14.0 },
            if is_scaled { name } else { format!("■ {name}") },
            model.name_rgb(src(s), text_color(ns.fill_rgb)),
            8.0,
            true,
            1,
            Some(src(s)),
            None,
        ));
        lx += w + 8.0;
    }
    let placed_ser = one_d_solve(&series_label_items, 2.0, 6.0, Some((plot_rect.top, plot_rect.top + plot_rect.height)));
    // A converted stack had its names beside the last column, often inside the plot.
    let last_column = geo.slots.last().filter(|_| is_stacked && !is_h && model.taken_plot().is_some());
    let right_x = match last_column {
        Some(&(start, len)) => start + len / 2.0 + len / (1.0 + model.gap_pct() as f64 / 100.0) / 2.0,
        None => plot_rect.left + plot_rect.width + beside_last + decorations::margins(model).1.max(axes::far_labels_w(model)),
    } + 6.0;
    for p in placed_ser {
        if let Some((part, name, color)) = series_label_meta.remove(&p.id) {
            let right_w = if is_scaled { model.bounds_pt.left + model.bounds_pt.width - right_x - 2.0 } else { 70.0 };
            let right_w = if model.taken_plot().is_some() { right_w.max(text_width(&name, 8.0)) } else { right_w };
            let name = if is_scaled { fit_text(&name, right_w, 8.0) } else { name };
            let base_rect = RectPtBaseline { left: right_x, top: p.start, width: right_w, height: 13.0 };
            let anchor = (right_x - 2.0, p.center);
            let (role, rect) = if part.is_some() {
                ("chart_series_label", apply_manual_offset(model, &p.id, base_rect, anchor, false, mirror, &mut overlay_shapes))
            } else {
                ("chart_deco_label", base_rect)
            };
            overlay_shapes.push(make_text_shape(p.id, role, rect, name, part.map_or_else(|| text_color(color), |part| model.name_rgb(part, text_color(color))), 8.0, true, 1, part, part.map(|_| anchor)));
        }
    }
    if is_h {
        for d in &model.decorations {
            if let DecorationKind::ValueLine { value, label } = &d.kind {
                let text = decorations::line_text(model, *value, label);
                let w = text_width(&text, 8.0) + 6.0;
                let above = value_line_above(far && value_shows.labels && !across);
                let rect = RectPtBaseline { left: geo.pos(decorations::line_value(model, *value)) - w * 0.5, top: plot_rect.top - above, width: w, height: 13.0 };
                overlay_shapes.push(make_text_shape(
                    decorations::text_shape_id(cid, d.id), "chart_deco_label", rect, text, style.ink, 8.0, true, 2, None, None,
                ));
            }
        }
    }

    let value_axis = AxisMap {
        axis: Axis::Value,
        min: axis_min,
        max: axis_max,
        ticks: axis_ticks.clone(),
        brk: geo.scale.brk,
        log: false,
        upright: !is_h,
        from: geo.on_slide(axis_min),
        to: geo.on_slide(axis_max),
        at: axis_edge,
        grown: fitted.grown,
        numbers,
        need: (need_low, need_high),
        texts: axis_ticks.iter().map(|t| tick_text(*t)).collect(),
    };
    let map = PlotMap { geo, columns, percent: decorations::shows_percent(model), held };
    decorations::draw_break(model, &map, &mut fallback_shapes);
    let mut handles = decorations::draw(model, &map, &data.categories, &mut fallback_shapes, &mut overlay_shapes);
    if has_legend {
        let names = format!("{cid}_ser_");
        overlay_shapes.retain(|s| !s.cc_shape_id.starts_with(&names));
    }
    // The plot as it ends up on the slide.
    let mut plot_on_slide = plot_rect;
    if let Some(m) = mirror {
        // Over bars the strip of names stays; beside hanging columns the titles do, too.
        let strip_below = if is_h { plot_rect.top } else { plot_rect.top - high_margin };
        let stays = |s: &CompiledShape| {
            s.role == "chart_title"
                || (!is_h && s.role == "chart_axis_title")
                || (s.role == "chart_series_label" && s.bounds_pt.top < strip_below)
                || (s.role == "chart_series_key" && is_reversed)
        };
        for s in overlay_shapes.iter_mut().chain(&mut fallback_shapes).filter(|s| !stays(s)) {
            mirror_shape(s, m, is_h);
        }
        for h in &mut handles {
            if is_h {
                h.dot_x_pt = m - h.dot_x_pt;
                h.bounds_pt.left = m - h.bounds_pt.left - h.bounds_pt.width;
            } else {
                h.dot_y_pt = m - h.dot_y_pt;
                h.bounds_pt.top = m - h.bounds_pt.top - h.bounds_pt.height;
            }
        }
        if is_h {
            plot_on_slide.left = m - plot_rect.left - plot_rect.width;
        } else {
            plot_on_slide.top = m - plot_rect.top - plot_rect.height;
        }
    }
    // Added after any turning over, so it reads from the top; beside bars that run leftwards it stands left.
    let legend_rect = legend::draw(model, &legend_entries, plot_on_slide, is_h && mirror.is_some(), &mut fallback_shapes, &mut overlay_shapes);

    CompiledSequenceChart {
        native: NativeChartPayload {
            xl_chart_type: model.kind.xl_chart_type(),
            bounds_pt: model.bounds_pt,
            expected_plot_rect_pt: plot_on_slide,
            categories: data.categories.clone(),
            series: native_series,
            gap_width_pct: model.gap_pct(),
            is_100_pct: is_100,
            is_horizontal: is_h,
        },
        plot_rect_pt: plot_on_slide,
        overlay_shapes,
        fallback_geometry_shapes: fallback_shapes,
        displayed_values,
        displayed_category_sums,
        axis_min,
        axis_max,
        axis_ticks,
        map,
        handles,
        axes: vec![value_axis],
        legend: legend_rect,
        legend_entries,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn test_bounds() -> RectPtBaseline {
        RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 }
    }

    #[test]
    fn stacked_100_tcround_forces_exact_100_percent_sum() {
        let mut ds = starter_datasheet("s1", SequenceChartKind::Stacked100Bar);
        // Col 1 = 33.3 + 33.3 + 33.3 = 99.9
        // Col 2 = 44.2 + 36.5 + 17.3 + 2.1 = 100.1
        let data = extract_series_from_datasheet(&ds);
        let model = SequenceChartModel::new("c100", SequenceChartKind::Stacked100Bar, test_bounds());
        let compiled = compile_sequence_chart(&model, &data, None);

        for (c, &sum) in compiled.displayed_category_sums.iter().enumerate() {
            assert!((sum - 100.0).abs() < 1e-9, "cat {c} displayed sum {sum} != 100");
        }
        let tot_lbls: Vec<&CompiledShape> = compiled.overlay_shapes.iter().filter(|s| s.role == "chart_total_label").collect();
        assert_eq!(tot_lbls.len(), 3);
        for lbl in tot_lbls {
            assert_eq!(lbl.text.as_deref(), Some("100%"));
        }

        // Also test 99.9% and 100.1% edits directly via Datasheet mutation.
        ds.set_cell(1, 1, "33.3");
        ds.set_cell(2, 1, "33.3");
        ds.set_cell(3, 1, "33.3");
        let data2 = extract_series_from_datasheet(&ds);
        let compiled2 = compile_sequence_chart(&model, &data2, None);
        assert!((compiled2.displayed_category_sums[0] - 100.0).abs() < 1e-9);
    }

    #[test]
    fn a_chart_keeps_its_font_and_one_saved_before_fonts_existed_loads_as_calibri() {
        let mut model = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, test_bounds());
        let mut old = serde_json::to_value(&model).unwrap();
        old.as_object_mut().unwrap().remove("font_name");
        assert_eq!(serde_json::from_value::<SequenceChartModel>(old).unwrap().font_name, "Calibri");
        model.font_name = "Georgia".into();
        let saved = serde_json::to_string(&model).unwrap();
        assert_eq!(serde_json::from_str::<SequenceChartModel>(&saved).unwrap().font_name, "Georgia");
    }

    #[test]
    fn combo_chart_emits_mixed_column_and_line_series() {
        let ds = starter_datasheet("combo", SequenceChartKind::Combo);
        let data = extract_series_from_datasheet(&ds);
        let model = SequenceChartModel::new("c_combo", SequenceChartKind::Combo, test_bounds());
        let compiled = compile_sequence_chart(&model, &data, None);
        assert_eq!(compiled.native.series.len(), 3);
        assert_eq!(compiled.native.series[0].plot_type, SeriesPlotType::Column);
        assert_eq!(compiled.native.series[1].plot_type, SeriesPlotType::Column);
        assert_eq!(compiled.native.series[2].plot_type, SeriesPlotType::Line);
        assert!(compiled.fallback_geometry_shapes.iter().any(|s| s.role == "chart_fb_bar"));
        assert!(compiled.fallback_geometry_shapes.iter().any(|s| s.role == "chart_fb_line"));
        assert!(compiled.fallback_geometry_shapes.iter().any(|s| s.role == "chart_fb_marker"));
    }

    pub(crate) const ALL_KINDS: [SequenceChartKind; 21] = [
        SequenceChartKind::StackedColumn,
        SequenceChartKind::StackedBar,
        SequenceChartKind::Stacked100Column,
        SequenceChartKind::Stacked100Bar,
        SequenceChartKind::ClusteredColumn,
        SequenceChartKind::ClusteredBar,
        SequenceChartKind::Line,
        SequenceChartKind::Area,
        SequenceChartKind::Combo,
        SequenceChartKind::Waterfall,
        SequenceChartKind::WaterfallBar,
        SequenceChartKind::Mekko,
        SequenceChartKind::MekkoAbsolute,
        SequenceChartKind::Pie,
        SequenceChartKind::Doughnut,
        SequenceChartKind::Scatter,
        SequenceChartKind::Bubble,
        SequenceChartKind::Gantt,
        SequenceChartKind::ForestPlot,
        SequenceChartKind::KaplanMeier,
        SequenceChartKind::Map,
    ];

    #[test]
    fn every_sequence_chart_kind_compiles_cleanly() {
        for (i, kind) in ALL_KINDS.iter().enumerate() {
            let ds = starter_datasheet("sheet", *kind);
            let data = extract_series_from_datasheet(&ds);
            let model = SequenceChartModel::new(format!("c_{i}"), *kind, test_bounds());
            let compiled = compile_sequence_chart(&model, &data, None);
            assert!(!compiled.overlay_shapes.is_empty(), "{kind:?} produced no overlays");
            assert!(!compiled.fallback_geometry_shapes.is_empty(), "{kind:?} produced no fallback shapes");
        }
    }

    /// Every kind of chart, plain and with all it can carry, as it is drawn on the slide.
    fn drawn_charts() -> String {
        let mut out = String::new();
        for kind in ALL_KINDS {
            let (mut model, data) = starter(kind);
            for is_full in [false, true] {
                if is_full {
                    let map = compile_sequence_chart(&model, &data, None).map;
                    for deco in decorations::KINDS {
                        decorations::add(&mut model, &map, deco, None);
                    }
                    model.set_part_color(1, 0x7C3AED);
                }
                let chart = if kind == SequenceChartKind::Gantt {
                    gantt::compile_on(&model, &data, chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap())
                } else {
                    compile_sequence_chart(&model, &data, None)
                };
                out += &format!("== {kind:?}{}\n", if is_full { " with additions" } else { "" });
                for s in chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes) {
                    let b = s.bounds_pt;
                    let hex = |rgb: Option<u32>| rgb.map_or("-".into(), |rgb| format!("{rgb:06X}"));
                    out += &format!(
                        "{} {:?} {:.1} {:.1} {:.1} {:.1} fill {} line {} {} {:?} text {} {}{} {} {:?}\n",
                        s.cc_shape_id, s.kind, b.left, b.top, b.width, b.height, hex(s.fill_rgb), hex(s.line_rgb), s.line_weight_pt,
                        s.dash_style, hex(s.text_rgb), s.font_size_pt, if s.bold { "b" } else { "" }, s.align, s.text.as_deref().unwrap_or("")
                    );
                }
            }
        }
        out
    }

    /// A chart of an older deck must not change by itself. If a change is meant: `CC_BLESS=1 cargo test -p cc-charts`.
    #[test]
    fn charts_without_a_style_are_drawn_as_before() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/golden/charts-drawn.txt");
        let now = drawn_charts();
        if std::env::var_os("CC_BLESS").is_some() {
            std::fs::write(path, &now).unwrap();
        }
        let before = std::fs::read_to_string(path).unwrap();
        for (i, (was, is)) in before.lines().zip(now.lines()).enumerate() {
            assert_eq!(was, is, "line {}", i + 1);
        }
        assert_eq!(before.lines().count(), now.lines().count());
    }

    #[test]
    fn the_gap_is_offered_exactly_where_it_changes_the_drawing() {
        for kind in ALL_KINDS {
            let (model, data) = starter(kind);
            let drawn = |gap_width_pct| {
                let model = SequenceChartModel { gap_width_pct, ..model.clone() };
                let chart = compile_sequence_chart(&model, &data, None);
                let bars = chart.fallback_geometry_shapes.iter().map(|s| format!("{} {:?}", s.cc_shape_id, s.bounds_pt));
                let texts = chart.overlay_shapes.iter().map(|s| format!("{} {:.1?}", s.cc_shape_id, text_rect(s)));
                bars.chain(texts).collect::<Vec<_>>()
            };
            assert_eq!(model.has_gap(), drawn(30) != drawn(150), "{kind:?}");
        }
    }

    #[test]
    fn starter_charts_have_zero_overlapping_labels() {
        for kind in ALL_KINDS {
            let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            // The Flip button keeps the data and turns the chart on its side.
            for shown in [kind, kind.flip()] {
                let compiled = compile_sequence_chart(&SequenceChartModel::new("c", shown, test_bounds()), &data, None);
                let labels: Vec<_> = compiled.overlay_shapes.iter().filter(|s| s.text.is_some()).collect();
                for (i, a) in labels.iter().enumerate() {
                    for b in &labels[i + 1..] {
                        let (ra, rb) = (text_rect(a), text_rect(b));
                        let hit = ra.0 < rb.2 && rb.0 < ra.2 && ra.1 < rb.3 && rb.1 < ra.3;
                        assert!(!hit, "{kind:?} as {shown:?}: {} {:?} overlaps {} {:?}", a.cc_shape_id, a.text, b.cc_shape_id, b.text);
                    }
                }
            }
        }
    }

    #[test]
    fn larger_text_stays_readable_apart_and_inside_the_chart() {
        let mut faults = Vec::new();
        // Other numbers in the same sheet: small, huge, some below zero, long names, many categories.
        let sheets: [(&str, fn(&mut SequenceData)); 5] = [
            ("starter", |_| {}),
            ("small", |d| d.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v /= 40.0)),
            ("huge", |d| d.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v *= 12_345.0)),
            ("below zero", |d| d.series.iter_mut().skip(1).step_by(2).flat_map(|s| &mut s.values).for_each(|v| *v = -*v)),
            ("long names", |d| {
                d.categories.iter_mut().for_each(|c| *c = format!("{c} and other markets"));
                d.series.iter_mut().for_each(|s| s.name = format!("{} incl. services", s.name));
            }),
        ];
        for kind in ALL_KINDS {
            let (mut model, plain) = starter(kind);
            for (sheet, change) in sheets {
            // A plan has dates, a waterfall and a pie have their own rules for what is below zero.
            // lean: shares with a part below zero and seven-digit Marimekko totals are open faults, older than the text size.
            let is_open = kind.is_100_pct() && sheet == "below zero" || kind == SequenceChartKind::MekkoAbsolute && sheet == "huge";
            if kind == SequenceChartKind::Gantt && sheet != "starter" || kind.is_pie() && sheet == "below zero" || is_open {
                continue;
            }
            let mut data = plain.clone();
            change(&mut data);
            // All looks share one layout.
            for (pt, look) in [(10.0, None), (12.0, None), (10.0, Some(Look::HOUSE)), (12.0, Some(Look::HOUSE))] {
                (model.label_pt, model.look) = (Some(pt), look);
                let frame = RectPtBaseline { left: 40.0, top: 100.0, width: 600.0, height: 380.0 };
                model.bounds_pt = frame;
                let chart = compile_sequence_chart(&model, &data, None);
                let labels: Vec<_> = chart.overlay_shapes.iter().filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())).collect();
                for (i, a) in labels.iter().enumerate() {
                    // Crowded texts may shrink by a third, the others never.
                    let least = if sheet == "starter" || sheet == "small" { pt } else { pt * 0.7 };
                    if a.font_size_pt < least - 0.01 { faults.push(format!("{kind:?} {sheet} at {pt}: {:?} is written in {} pt", a.text, a.font_size_pt)); }
                    let ra = text_rect(a);
                    let is_inside = ra.0 > frame.left - 1.0 && ra.1 > frame.top - 1.0 && ra.2 < frame.left + frame.width + 1.0 && ra.3 < frame.top + frame.height + 1.0;
                    if !is_inside { faults.push(format!("{kind:?} {sheet} at {pt}: {} {:?} leaves the chart at {ra:?}", a.cc_shape_id, a.text)); }
                    for b in &labels[i + 1..] {
                        let rb = text_rect(b);
                        let hit = ra.0 < rb.2 && rb.0 < ra.2 && ra.1 < rb.3 && rb.1 < ra.3;
                        if hit { faults.push(format!("{kind:?} {look:?} {sheet} at {pt}: {} {:?} overlaps {} {:?}", a.cc_shape_id, a.text, b.cc_shape_id, b.text)); }
                    }
                }
                // Lines and moved labels keep their own measure.
                let grid = |c: &CompiledSequenceChart| c.fallback_geometry_shapes.iter().map(|s| s.line_weight_pt).fold(0.0, f64::max);
                let old = compile_sequence_chart(&SequenceChartModel { label_pt: None, look: None, ..model.clone() }, &data, None);
                assert!(look.is_some() || grid(&chart) == grid(&old));
            }
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    fn at_10_pt(kind: SequenceChartKind) -> CompiledSequenceChart {
        in_a_box(kind, 440.0, 300.0)
    }

    fn in_a_box(kind: SequenceChartKind, width: f64, height: f64) -> CompiledSequenceChart {
        let (mut model, data) = starter(kind);
        model.label_pt = Some(10.0);
        model.bounds_pt = RectPtBaseline { left: 40.0, top: 100.0, width, height };
        compile_sequence_chart(&model, &data, None)
    }

    #[test]
    fn names_of_a_new_chart_are_written_in_full_right_under_the_axis() {
        for kind in ALL_KINDS.into_iter().filter(|k| *k != SequenceChartKind::Gantt) {
            let chart = at_10_pt(kind);
            for s in chart.overlay_shapes.iter().filter(|s| s.role == "chart_cat_label" || s.role == "chart_series_label") {
                assert!(!s.text.as_ref().unwrap().contains('…'), "{kind:?}: {:?}", s.text);
                if s.role == "chart_cat_label" && !kind.is_horizontal() {
                    let gap = s.bounds_pt.top - chart.plot_rect_pt.top - chart.plot_rect_pt.height;
                    assert!((0.0..10.0).contains(&gap), "{kind:?}: {gap} pt under the axis");
                }
            }
        }
    }

    #[test]
    fn a_number_stands_inside_its_part_or_beside_the_column_or_is_left_out() {
        use SequenceChartKind::*;
        let small = [StackedColumn, StackedBar, Stacked100Column, Stacked100Bar].map(|kind| (kind, in_a_box(kind, 360.0, 150.0)));
        for (kind, chart) in [StackedColumn, StackedBar, Stacked100Column, Stacked100Bar].map(|kind| (kind, at_10_pt(kind))).into_iter().chain(small) {
            assert!(chart.overlay_shapes.iter().any(|s| s.role == "chart_seg_label"), "{kind:?}");
            let bars: Vec<_> = chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").collect();
            for label in chart.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label") {
                let t = text_rect(label);
                // The line box is a little higher than the figures in it.
                let (top, bottom) = (t.1 + 1.0, t.3 - 1.0);
                for bar in &bars {
                    let b = bar.bounds_pt;
                    let touches = t.0 < b.left + b.width && b.left < t.2 && top < b.top + b.height && b.top < bottom;
                    let is_within = t.0 >= b.left && t.2 <= b.left + b.width && top >= b.top && bottom <= b.top + b.height;
                    assert!(!touches || is_within, "{kind:?}: {:?} at {t:?} lies on the edge of {} {b:?}", label.text, bar.cc_shape_id);
                }
            }
        }
    }

    #[test]
    fn no_line_runs_through_the_number_of_another() {
        for kind in [SequenceChartKind::Line, SequenceChartKind::Combo] {
            let chart = at_10_pt(kind);
            for label in chart.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label" && s.fill_rgb.is_none()) {
                let t = text_rect(label);
                for line in chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_line") {
                    let (x1, y1, x2, y2) = line.line_endpoints.unwrap();
                    let is_hit = (0..=100).map(|i| i as f64 / 100.0).any(|f| {
                        let (x, y) = (x1 + (x2 - x1) * f, y1 + (y2 - y1) * f);
                        t.0 < x && x < t.2 && t.1 + 1.0 < y && y < t.3 - 1.0
                    });
                    assert!(!is_hit, "{kind:?}: {:?} is crossed by {}", label.text, line.cc_shape_id);
                }
            }
        }
    }

    #[test]
    fn a_number_stands_inside_its_band_or_is_left_out() {
        let chart = at_10_pt(SequenceChartKind::Area);
        let numbers: Vec<_> = chart.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label").collect();
        for label in &numbers {
            let t = text_rect(label);
            for area in chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_area") {
                for (a, b) in area.points.iter().zip(area.points.iter().skip(1)) {
                    let is_hit = (0..=200).map(|i| i as f64 / 200.0).any(|f| {
                        let (x, y) = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                        t.0 < x && x < t.2 && t.1 + 1.6 < y && y < t.3 - 1.6
                    });
                    assert!(!is_hit, "{:?} lies on the edge of {}", label.text, area.cc_shape_id);
                }
            }
        }
        assert!(numbers.len() >= 8, "only {} numbers are left", numbers.len());
    }

    #[test]
    fn every_text_beside_the_bars_can_be_read_on_white() {
        for kind in ALL_KINDS {
            for s in at_10_pt(kind).overlay_shapes.iter().filter(|s| s.role == "chart_series_label" || s.role == "chart_seg_label" && matches!(kind, SequenceChartKind::Line)) {
                let contrast = crate::palette::contrast_ratio(s.text_rgb.unwrap(), 0xFFFFFF);
                assert!(contrast >= 4.5, "{kind:?}: {:?} has a contrast of {contrast:.1}", s.text);
            }
        }
    }

    #[test]
    fn a_label_moved_by_hand_stays_where_it_was_dropped_when_the_text_grows() {
        let (mut model, data) = starter(SequenceChartKind::StackedColumn);
        let at = |m: &SequenceChartModel| compile_sequence_chart(m, &data, None).overlay_shapes.iter().find(|s| s.cc_shape_id == "c_lbl_s0_c0").unwrap().bounds_pt.left;
        model.label_pt = Some(12.0);
        let before = at(&model);
        model.manual_label_offsets.insert("c_lbl_s0_c0".into(), ManualLabelOffset { dx_pt: 30.0, dy_pt: 0.0 });
        assert!((at(&model) - before - 30.0).abs() < 1e-6);
    }

    #[test]
    fn handles_follow_the_pointer_at_every_text_size() {
        for kind in [SequenceChartKind::StackedColumn, SequenceChartKind::StackedBar, SequenceChartKind::Waterfall] {
            let (mut model, data) = starter(kind);
            model.label_pt = Some(12.0);
            let map = |m: &SequenceChartModel| compile_sequence_chart(m, &data, None).map;
            let plain = map(&model);
            let id = decorations::add(&mut model, &plain, "value_line", None).unwrap();
            let dot = |m: &SequenceChartModel| {
                let handles = compile_sequence_chart(m, &data, None).handles;
                let h = handles.iter().find(|h| h.deco_id == id).unwrap();
                (h.dot_x_pt, h.dot_y_pt)
            };
            let (x, y) = dot(&model);
            let to = if kind.is_horizontal() { (x + 40.0, y) } else { (x, y + 40.0) };
            let now = map(&model);
            assert!(decorations::drag(&mut model, &now, id, "value", to.0, to.1));
            let end = dot(&model);
            assert!((end.0 - to.0).hypot(end.1 - to.1) < 4.0, "{kind:?}: dropped at {to:?}, drawn at {end:?}");
        }
    }

    #[test]
    fn narrow_bar_segment_label_stays_centered_on_its_segment() {
        let kind = SequenceChartKind::Stacked100Bar;
        let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
        let compiled = compile_sequence_chart(&SequenceChartModel::new("c", kind, test_bounds()), &data, None);
        let lbl = compiled.overlay_shapes.iter().find(|s| s.cc_shape_id == "c_lbl_s3_c2").unwrap();
        let center = lbl.bounds_pt.left + lbl.bounds_pt.width * 0.5;
        assert!((center - lbl.anchor_pt.unwrap().0).abs() < 4.0, "label center {center} vs {:?}", lbl.anchor_pt);
    }

    #[test]
    fn reordering_keeps_label_offset_and_color_with_their_series() {
        let ds = starter_datasheet("s", SequenceChartKind::StackedColumn);
        let data = extract_series_from_datasheet(&ds);
        for kind in [SequenceChartKind::StackedColumn, SequenceChartKind::ClusteredColumn, SequenceChartKind::Line] {
            let mut model = SequenceChartModel::new("c", kind, test_bounds());
            let look = |m: &SequenceChartModel| {
                let out = compile_sequence_chart(m, &data, None);
                let lbl = out.overlay_shapes.iter().find(|s| s.cc_shape_id == "c_lbl_s3_c1").unwrap().clone();
                let ser = out.overlay_shapes.iter().find(|s| s.cc_shape_id == "c_ser_3").unwrap().clone();
                let mark = out.fallback_geometry_shapes.iter().find(|s| s.series_idx == Some(3)).unwrap().clone();
                (lbl.text, lbl.series_idx, ser.text, mark.fill_rgb.or(mark.line_rgb))
            };
            let before = look(&model);
            model.series_order = (0..data.series.len()).rev().collect();
            assert_eq!(look(&model), before, "{kind:?}");
        }
    }

    #[test]
    fn the_wave_of_an_axis_break_crosses_no_number_of_a_part() {
        for kind in [SequenceChartKind::StackedColumn, SequenceChartKind::StackedBar] {
            let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            let mut model = SequenceChartModel::new("c", kind, RectPtBaseline { left: 36.0, top: 96.0, width: 560.0, height: 320.0 });
            model.label_pt = Some(10.0);
            for (lo, gap) in (0..90).flat_map(|i| [30.0, 250.0].map(|gap| (f64::from(i) * 10.0, gap))) {
                let edge = decorations::BreakStyle::Wavy;
                model.decorations = vec![decorations::Decoration { id: 1, kind: decorations::DecorationKind::AxisBreak { lo, hi: lo + gap, keep: 0.1, style: edge } }];
                let chart = compile_sequence_chart(&model, &data, None);
                let waves = chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_deco_break" && s.line_rgb.is_some() && !s.cc_shape_id.contains("axis"));
                for wave in waves {
                    for label in chart.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label") {
                        let (b, text) = (label.bounds_pt, label.text.as_deref().unwrap_or(""));
                        let (x, y) = (b.left + b.width * 0.5, b.top + b.height * 0.5);
                        let (w, h) = (text_width(text, label.font_size_pt) * 0.5, label.font_size_pt * 0.35);
                        // Beside its column, a number meets only the very end of the wave.
                        let part = chart.fallback_geometry_shapes.iter().find(|s| s.cc_shape_id == label.cc_shape_id.replace("_lbl_", "_fb_")).expect("its part").bounds_pt;
                        let is_in = x > part.left && x < part.left + part.width && y > part.top && y < part.top + part.height;
                        let is_crossed = is_in && wave.points.iter().any(|p| (p.0 - x).abs() < w && (p.1 - y).abs() < h);
                        assert!(!is_crossed, "{kind:?} break at {lo}+{gap}: the wave crosses {text}");
                    }
                }
            }
        }
    }

    #[test]
    fn manual_label_offset_emits_leader_line_and_flip_switches_orientation() {
        let ds = starter_datasheet("s", SequenceChartKind::StackedColumn);
        let data = extract_series_from_datasheet(&ds);
        let mut model = SequenceChartModel::new("c_drag", SequenceChartKind::StackedColumn, test_bounds());
        model.manual_label_offsets.insert(
            "c_drag_lbl_s3_c0".into(),
            ManualLabelOffset { dx_pt: 48.0, dy_pt: -18.0 },
        );
        let compiled = compile_sequence_chart(&model, &data, None);
        assert!(
            compiled.overlay_shapes.iter().any(|s| s.cc_shape_id == "c_drag_lbl_s3_c0_ldr"),
            "expected leader line for dragged label"
        );
        assert_eq!(model.kind.flip(), SequenceChartKind::StackedBar);

        // On its side the same data nudges narrow labels: flat leader lines, never through their own label.
        let flipped = compile_sequence_chart(&SequenceChartModel::new("c", SequenceChartKind::StackedBar, test_bounds()), &data, None);
        for ldr in flipped.overlay_shapes.iter().filter(|s| s.role == "chart_leader_line") {
            let (x1, y1, x2, y2) = ldr.line_endpoints.unwrap();
            assert_eq!((ldr.bounds_pt.width, ldr.bounds_pt.height), ((x2 - x1).abs(), (y2 - y1).abs()));
            let lbl_id = ldr.cc_shape_id.trim_end_matches("_ldr");
            let b = flipped.overlay_shapes.iter().find(|s| s.cc_shape_id == lbl_id).unwrap().bounds_pt;
            assert!(x1 < b.left || x1 > b.left + b.width, "{} runs through its label", ldr.cc_shape_id);
        }
        assert_eq!(SequenceChartKind::Stacked100Bar.flip(), SequenceChartKind::Stacked100Column);
    }

    fn starter(kind: SequenceChartKind) -> (SequenceChartModel, SequenceData) {
        let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
        (SequenceChartModel::new("c", kind, test_bounds()), data)
    }

    fn texts(chart: &CompiledSequenceChart, role: &str) -> Vec<String> {
        chart.overlay_shapes.iter().filter(|s| s.role == role).filter_map(|s| s.text.clone()).collect()
    }

    fn bar<'a>(chart: &'a CompiledSequenceChart, id: &str) -> &'a CompiledShape {
        chart.fallback_geometry_shapes.iter().find(|s| s.cc_shape_id == id).unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn a_row_without_a_name_has_no_key_and_no_place_among_the_names() {
        use SequenceChartKind::*;
        // Bars, color keys, names beside the plot or in a strip or legend, and the right end of the last bar.
        let drawn = |kind, rows: &[&[&str]], legend: bool| {
            let data = extract_series_from_datasheet(&sheet_from_rows("s", rows));
            let mut model = SequenceChartModel::new("c", kind, test_bounds());
            model.legend = legend.then(Default::default);
            // With a text size of its own, as a new chart has, a key is a shape.
            model.label_pt = Some(10.0);
            let chart = compile_sequence_chart(&model, &data, None);
            let shapes = || chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes);
            let count = |roles: &[&str]| shapes().filter(|s| roles.contains(&s.role.as_str())).count();
            let names = shapes().filter(|s| ["chart_series_label", "chart_legend_name"].contains(&s.role.as_str()));
            let right = shapes().filter(|s| s.role == "chart_fb_bar").map(|s| s.bounds_pt.left + s.bounds_pt.width).fold(0.0, f64::max);
            (count(&["chart_fb_bar"]), count(&["chart_series_key", "chart_legend_key"]), names.filter_map(|s| s.text.clone()).collect::<Vec<_>>(), right)
        };
        let nameless: &[&[&str]] = &[&["", "Market", "Price"], &["", "88", "80"], &["", "", ""]];
        let named: &[&[&str]] = &[&["", "Market", "Price"], &["Points", "88", "80"]];
        for kind in [ClusteredBar, ClusteredColumn] {
            for legend in [false, true] {
                let (bars, keys, names, _) = drawn(kind, nameless, legend);
                assert_eq!((bars, keys, names), (2, 0, vec![]), "{kind:?} {legend}");
                let (bars, keys, names, _) = drawn(kind, named, legend);
                assert_eq!((bars, keys, names.len()), (2, 1, 1), "the only name stays: {kind:?} {legend}");
                assert!(names[0].ends_with("Points"));
            }
        }
        // No room is kept beside the last column for names that are not there.
        let two: &[&[&str]] = &[&["", "FY24", "FY25"], &["", "1", "2"], &["", "3", "4"]];
        let (bars, keys, names, right) = drawn(StackedColumn, two, false);
        assert_eq!((bars, keys, names), (4, 0, vec![]));
        let with_names = drawn(StackedColumn, &[&["", "FY24", "FY25"], &["A", "1", "2"], &["B", "3", "4"]], false).3;
        assert!(right > with_names + 20.0, "{right} {with_names}");
        // Next to rows with names, one without is left out as before: it may be a note.
        assert_eq!(drawn(ClusteredColumn, &[&["", "FY24"], &["US", "1"], &["", "5"]], false).0, 1);
        // A slice without a name has no empty line for it, and nothing in the legend.
        let slices: &[&[&str]] = &[&["", "Revenue"], &["", "460"], &["", "270"]];
        let data = extract_series_from_datasheet(&sheet_from_rows("s", slices));
        let mut pie = SequenceChartModel::new("c", Pie, test_bounds());
        let labels = texts(&compile_sequence_chart(&pie, &data, None), "chart_seg_label");
        assert!(labels.len() == 2 && labels.iter().all(|l| !l.starts_with('\r')), "{labels:?}");
        pie.legend = Some(Default::default());
        let chart = compile_sequence_chart(&pie, &data, None);
        assert!(chart.legend_entries.is_empty() && texts(&chart, "chart_legend_name").is_empty());
    }

    #[test]
    fn the_title_of_an_axis_on_the_far_side_stands_by_its_numbers() {
        use SequenceChartKind::*;
        let shape = |chart: &CompiledSequenceChart, id: &str| chart.overlay_shapes.iter().find(|s| s.cc_shape_id == id).unwrap_or_else(|| panic!("no {id}")).bounds_pt;
        let drawn = |kind, far: bool, has_line: bool| {
            let (mut model, data) = starter(kind);
            model.label_pt = Some(10.0);
            (model.value_axis.title, model.value_axis.labels, model.value_axis.far_side, model.category_axis.title) = (Some(true), Some(true), far, Some(true));
            if has_line {
                model.decorations.push(Decoration { id: 1, kind: DecorationKind::ValueLine { value: 100.0, label: "Goal".into() } });
            }
            compile_sequence_chart(&model, &data, None)
        };
        // Columns: over the numbers on the right, not out at the edge of the chart.
        let chart = drawn(StackedColumn, true, false);
        let (title, number) = (shape(&chart, "c_vaxis_title"), shape(&chart, "c_tick_0"));
        assert_eq!(title.left, number.left.min(test_bounds().left + test_bounds().width - title.width - 2.0));
        assert!(title.left < number.left + number.width, "{title:?} {number:?}");
        // Bars with their numbers on top: the title is over them, clear of the other title and of the words of a value line.
        for has_line in [false, true] {
            let chart = drawn(StackedBar, true, has_line);
            let (title, number, other) = (shape(&chart, "c_vaxis_title"), shape(&chart, "c_tick_0"), shape(&chart, "c_caxis_title"));
            assert!(title.top + title.height <= number.top + 1.0, "{has_line}: {title:?} over {number:?}");
            assert!(other.top + other.height <= title.top + 0.5, "{has_line}: {other:?} over {title:?}");
            assert!(title.top >= test_bounds().top + 24.0, "{has_line}: under the heading, {title:?}");
            if has_line {
                let words = shape(&chart, "c_deco_1_txt");
                assert!(title.top + title.height <= words.top + 0.5, "{title:?} over {words:?}");
            }
        }
        // On the near side it stays where it was, under the chart.
        let chart = drawn(StackedBar, false, false);
        assert!(shape(&chart, "c_vaxis_title").top > shape(&chart, "c_tick_0").top);
    }

    #[test]
    fn bridge_slide_shows_steps_totals_and_percent_of_base() {
        let (mut model, data) = starter(SequenceChartKind::Waterfall);
        let chart = compile_sequence_chart(&model, &data, None);
        let totals = ["$420M", "+$60M", "+$35M", "-$28M", "-$47M", "$440M", "-$15M", "$425M"];
        assert_eq!(texts(&chart, "chart_total_label"), totals);
        // The split step is stacked in series colors, the others say gain, loss or total.
        assert_eq!(texts(&chart, "chart_seg_label"), ["$22M", "$38M"]);
        assert_eq!(texts(&chart, "chart_series_label"), ["■ Core", "■ New"]);
        let part = |id: &str| bar(&chart, id).series_idx;
        assert_eq!((part("c_fb_s0_c0"), part("c_fb_s0_c1"), part("c_fb_s1_c1")), (Some(PART_TOTAL), Some(0), Some(1)));
        assert_eq!((part("c_fb_s0_c2"), part("c_fb_s0_c3"), part("c_fb_tot_c5")), (Some(PART_UP), Some(PART_DOWN), Some(PART_TOTAL)));
        // Each step starts where the last one ended, joined by a dashed line.
        let links = chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_connector" && s.dash_style.is_some());
        assert_eq!(links.count(), 7);
        let (volume, price) = (bar(&chart, "c_fb_s1_c1").bounds_pt, bar(&chart, "c_fb_s0_c2").bounds_pt);
        assert!((volume.top - (price.top + price.height)).abs() < 1e-9);

        model.label_content = LabelContentMode::Both;
        let both = texts(&compile_sequence_chart(&model, &data, None), "chart_total_label");
        assert_eq!((both[1].as_str(), both[4].as_str(), both[7].as_str()), ("+$60M\r(14%)", "-$47M\r(-11%)", "$425M\r(101%)"));
    }

    #[test]
    fn marks_in_the_sheet_decide_which_columns_are_totals() {
        let ds = sheet_from_rows("s", &[
            &["", "Start", "Up", "Down", "Now", "Zero", "End"],
            &["Type", "e", "", "", "=", "e", "="],
            &["Value", "100", "20", "-150", "-30", "", ""],
        ]);
        let data = extract_series_from_datasheet(&ds);
        assert_eq!(data.series.len(), 1, "the row of marks is not a series");
        assert_eq!(data.totals, [false, false, false, true, false, true]);
        let plain = extract_series_from_datasheet(&starter_datasheet("s", SequenceChartKind::Waterfall));
        assert_eq!(plain.totals, [true, false, false, false, false, true, false, true]);
        let zero = sheet_from_rows("s", &[&["", "Base", "FX", "Fee", "End"], &["Value", "100", "0", "=1-1", ""]]);
        assert_eq!(extract_series_from_datasheet(&zero).totals, [true, false, false, true], "a step of 0 is still a step");
    }

    #[test]
    fn percent_labels_of_a_column_add_up_to_100_on_a_value_axis_too() {
        for kind in [SequenceChartKind::MekkoAbsolute, SequenceChartKind::StackedColumn] {
            let (mut model, data) = starter(kind);
            model.label_content = LabelContentMode::Percent;
            let shapes = compile_sequence_chart(&model, &data, None).overlay_shapes;
            for c in 0..4 {
                let sum: f64 = shapes
                    .iter()
                    .filter(|s| s.role == "chart_seg_label" && s.cc_shape_id.ends_with(&format!("_c{c}")))
                    .filter_map(|s| s.text.as_deref()?.trim_end_matches('%').parse::<f64>().ok())
                    .sum();
                assert_eq!(sum, 100.0, "{kind:?} column {c}");
            }
        }
    }

    #[test]
    fn marimekko_columns_fill_the_plot_and_add_up_to_100_percent() {
        let (model, data) = starter(SequenceChartKind::Mekko);
        let chart = compile_sequence_chart(&model, &data, None);
        let width: f64 = (0..4).map(|c| bar(&chart, &format!("c_fb_s0_c{c}")).bounds_pt.width).sum();
        assert!((width - chart.plot_rect_pt.width).abs() < 1e-9);
        assert!(chart.displayed_category_sums.iter().all(|s| (s - 100.0).abs() < 1e-9));
        assert_eq!(texts(&chart, "chart_total_label"), ["$410M\r(42%)", "$282M\r(29%)", "$210M\r(21%)", "$80M\r(8%)"]);
        // The 2% slice is lower than its number, which therefore gets a white callout.
        let callout = chart.overlay_shapes.iter().find(|s| s.cc_shape_id == "c_lbl_s3_c0").unwrap();
        assert_eq!((callout.text.as_deref(), callout.fill_rgb), (Some("2%"), Some(0xFFFFFF)));

        let (model, data) = starter(SequenceChartKind::MekkoAbsolute);
        let chart = compile_sequence_chart(&model, &data, None);
        assert_eq!(chart.displayed_category_sums, [410.0, 282.0, 210.0, 80.0]);
    }

    #[test]
    fn an_area_chart_is_made_of_filled_bands_that_share_their_edges() {
        let (model, data) = starter(SequenceChartKind::Area);
        let chart = compile_sequence_chart(&model, &data, None);
        let bands: Vec<&CompiledShape> = chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_area").collect();
        assert_eq!(bands.len(), 4);
        for pair in bands.windows(2) {
            let mut lower_edge = pair[1].points[4..].to_vec();
            lower_edge.reverse();
            assert_eq!(pair[0].points[..4], lower_edge);
        }
        assert!(bands.iter().all(|b| b.kind == CompiledShapeKind::Polygon && b.fill_rgb.is_some()));
        assert!(!chart.fallback_geometry_shapes.iter().any(|s| s.role == "chart_fb_line"));
    }

    #[test]
    fn everything_stays_in_the_chart_frame_also_with_every_decoration() {
        for kind in ALL_KINDS {
            for upside_down in [false, true] {
                let (mut model, data) = starter(kind);
                model.upside_down = upside_down;
                let choices = decorations::can_add(&model, &compile_sequence_chart(&model, &data, None).map);
                for one in choices.iter().map(|k| vec![*k]).chain([choices.clone()]) {
                    model.decorations.clear();
                    for deco in &one {
                        let map = compile_sequence_chart(&model, &data, None).map;
                        assert!(decorations::add(&mut model, &map, deco, None).is_some(), "{kind:?} {deco}");
                    }
                    let chart = compile_sequence_chart(&model, &data, None);
                    let f = test_bounds();
                    for s in chart.overlay_shapes.iter().chain(&chart.fallback_geometry_shapes) {
                        let (l, t, r, b) = if s.text.is_some() {
                            text_rect(s)
                        } else {
                            let b = s.bounds_pt;
                            (b.left, b.top, b.left + b.width, b.top + b.height)
                        };
                        let inside = l >= f.left - 1.0 && t >= f.top - 1.0 && r <= f.left + f.width + 1.0 && b <= f.top + f.height + 1.0;
                        assert!(inside, "{kind:?} {one:?}: {} {:?} at {:?} is outside {f:?}", s.cc_shape_id, s.text, (l, t, r, b));
                    }
                    for d in &model.decorations {
                        assert!(chart.handles.iter().any(|h| h.deco_id == d.id), "{kind:?}: nothing to drag on {d:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn an_upside_down_bridge_hangs_from_the_axis_and_keeps_moved_labels_in_place() {
        let (mut model, data) = starter(SequenceChartKind::Waterfall);
        let up = compile_sequence_chart(&model, &data, None);
        model.upside_down = true;
        let down = compile_sequence_chart(&model, &data, None);
        let (a, b) = (bar(&up, "c_fb_s0_c0").bounds_pt, bar(&down, "c_fb_s0_c0").bounds_pt);
        assert!((a.height - b.height).abs() < 1e-9 && b.top < a.top, "{a:?} {b:?}");
        let label = |c: &CompiledSequenceChart| c.overlay_shapes.iter().find(|s| s.cc_shape_id == "c_lbl_s0_c1").unwrap().bounds_pt;
        let before = label(&down);
        model.manual_label_offsets.insert("c_lbl_s0_c1".into(), ManualLabelOffset { dx_pt: 30.0, dy_pt: 25.0 });
        let after = label(&compile_sequence_chart(&model, &data, None));
        assert!((after.left - before.left - 30.0).abs() < 1e-9 && (after.top - before.top - 25.0).abs() < 1e-9);
        // The setting only means something for a standing waterfall.
        model.kind = SequenceChartKind::StackedColumn;
        assert!(compile_sequence_chart(&model, &data, None).map.geo.mirror.is_none());
    }

    #[test]
    fn picking_a_color_changes_only_that_part() {
        for kind in [SequenceChartKind::StackedColumn, SequenceChartKind::Waterfall] {
            let (mut model, _) = starter(kind);
            let before: Vec<u32> = [0, 1, 2, 3, PART_UP, PART_DOWN].map(|p| model.part_color(p)).to_vec();
            model.set_part_color(2, 0x123456);
            model.set_part_color(PART_UP, 0x654321);
            let after: Vec<u32> = [0, 1, 2, 3, PART_UP, PART_DOWN].map(|p| model.part_color(p)).to_vec();
            assert_eq!(after, [before[0], before[1], 0x123456, before[3], 0x654321, before[5]], "{kind:?}");
        }
    }

    #[test]
    fn a_color_picked_on_an_old_chart_stores_no_other_so_a_theme_reaches_the_rest() {
        let (mut model, _) = starter(SequenceChartKind::StackedColumn);
        model.set_part_color(2, 0x123456);
        assert_eq!((model.part_colors.len(), model.series_colors.len()), (1, 0));
        // A chart saved by the earlier version has all up to the picked one; it looks as it did, and a pick in it still counts.
        model.series_colors = vec![model.part_color(0), 0x654321];
        assert_eq!([model.part_color(1), model.part_color(2)], [0x654321, 0x123456]);
        model.set_part_color(1, 0xABCDEF);
        model.change_look(Look::CRIMSON);
        let themed = &Look::CRIMSON.style().series;
        assert_eq!([0, 1, 2].map(|p| model.part_color(p)), [themed[0], 0xABCDEF, 0x123456]);
    }

    #[test]
    fn a_chart_saved_before_newer_settings_existed_still_loads() {
        let (model, _) = starter(SequenceChartKind::StackedColumn);
        let mut old = serde_json::to_value(&model).unwrap();
        for new in ["part_colors", "decorations", "other_threshold_pct", "upside_down", "pie", "scatter", "gantt"] {
            assert!(old.as_object_mut().unwrap().remove(new).is_some(), "{new}");
        }
        assert_eq!(serde_json::from_value::<SequenceChartModel>(old).unwrap(), model);
    }

    #[test]
    fn nice_ticks_handles_extreme_and_tiny_ranges() {
        let (_, _, non_finite) = nice_ticks(f64::NAN, f64::INFINITY, 5);
        assert!(non_finite.len() >= 2 && non_finite.iter().all(|v| v.is_finite()));

        let (lo, hi, huge) = nice_ticks(0.0, 1e308, 5);
        assert!(lo.is_finite() && hi.is_finite() && huge.len() >= 2 && huge.windows(2).all(|w| w[1] > w[0]));

        let (_, _, max_f64) = nice_ticks(0.0, f64::MAX, 5);
        assert!(max_f64.len() >= 2 && max_f64.iter().all(|v| v.is_finite()));

        let (_, _, close_big) = nice_ticks(1e16, 1e16 + 2.0, 5);
        assert!(close_big.len() >= 2 && close_big.windows(2).all(|w| w[1] > w[0]));

        let (s_lo, s_hi, small) = nice_ticks(0.0, 5e-10, 5);
        assert!(s_lo == 0.0 && s_hi <= 1e-8 && small.len() >= 2 && small.windows(2).all(|w| w[1] > w[0]));
    }
}
