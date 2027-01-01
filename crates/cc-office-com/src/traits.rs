use crate::coords::{RectPt, RectPx, SlideTransform};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostError {
    NotConnected,
    NoActivePresentation,
    NoActiveWindow,
    ComFailure { operation: String, hresult: i32 },
    /// A sentence for the user, as is the one of `Unsupported` and `Hint`.
    InvalidArgument(String),
    Unsupported(String),
    /// Nothing went wrong. The user has to do something first, such as select a shape.
    Hint(String),
    /// The tool needs one thing that is not selected. It waits for the click on it, which is what `say` asks for.
    Missing { what: Needed, say: String },
    /// Only for the log.
    Internal(String),
    Io(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => write!(f, "Office host is not connected"),
            Self::NoActivePresentation => write!(f, "No active presentation"),
            Self::NoActiveWindow => write!(f, "No active document window"),
            Self::ComFailure { operation, hresult } => {
                write!(f, "COM failure in {operation}: HRESULT 0x{:08x}", *hresult as u32)
            }
            Self::InvalidArgument(msg) => write!(f, "Invalid argument: {msg}"),
            Self::Unsupported(msg) => write!(f, "Unsupported operation: {msg}"),
            Self::Hint(msg) | Self::Missing { say: msg, .. } => write!(f, "{msg}"),
            Self::Internal(msg) => write!(f, "Internal error: {msg}"),
            Self::Io(msg) => write!(f, "IO error: {msg}"),
        }
    }
}

impl std::error::Error for HostError {}

/// What a tool can wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Needed {
    Chart,
    ChartOrDiagram,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeHandle {
    pub shape_id: u32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionKind {
    None,
    Slides,
    Shapes,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeSnapshot {
    pub shape_id: u32,
    pub name: String,
    pub bounds_pt: RectPt,
    pub z_order: i32,
    pub fill_rgb: Option<u32>,
    pub line_rgb: Option<u32>,
    pub line_weight_pt: Option<f64>,
    pub line_dash_style: Option<i32>,
    pub font_name: Option<String>,
    pub font_size_pt: Option<f64>,
    pub has_text: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub tags: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionSnapshot {
    pub active_slide_id: u32,
    pub active_slide_index: u32,
    pub zoom_percent: f64,
    pub selection_kind: SelectionKind,
    pub selected_shape_ids: Vec<u32>,
    pub shapes: Vec<ShapeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ShapeOp {
    SetFillRgb {
        shape_ids: Vec<u32>,
        rgb: u32,
    },
    /// A color of the deck, by its number in PowerPoint, and how much of it. Without a number each shape keeps its color
    /// and only the percent changes.
    SetTint {
        shape_ids: Vec<u32>,
        #[serde(default)]
        slot: Option<u8>,
        pct: u8,
    },
    SetLineStyle {
        shape_ids: Vec<u32>,
        rgb: Option<u32>,
        weight_pt: Option<f64>,
        dash_style: Option<i32>,
    },
    SetFont {
        shape_ids: Vec<u32>,
        font_name: Option<String>,
        font_size_pt: Option<f64>,
    },
    SetBoundsPt {
        shape_id: u32,
        bounds_pt: RectPt,
    },
    NudgePt {
        shape_ids: Vec<u32>,
        dx_pt: f64,
        dy_pt: f64,
    },
    SetTag {
        shape_id: u32,
        key: String,
        value: String,
    },
    SetText {
        shape_id: u32,
        text: String,
    },
    /// Copies a box of a grid into the place after it: to the right (axis 0) or below (axis 1).
    AddNext {
        shape_id: u32,
        axis: usize,
    },
    /// Changes the symbols among these shapes and inside these boxes.
    Symbol {
        shape_ids: Vec<u32>,
        edit: SymbolEdit,
    },
    /// Changes the table that one of these shapes is in.
    Table {
        shape_ids: Vec<u32>,
        edit: TableEdit,
    },
    /// Moves a section with its slides: the line `from` of the agenda list to the gap `to`, 0 before the first line.
    MoveAgendaLine {
        shape_id: u32,
        from: usize,
        to: usize,
    },
    /// The two selected objects trade places.
    Swap,
    /// Gives a chart the numbers that are in its workbook now.
    UpdateChart {
        element_id: String,
    },
    /// Gives one part of a chart another number while the scale stays. Row and column of the sheet, from 0.
    PullValue {
        element_id: String,
        row: usize,
        col: usize,
        value: f64,
    },
    /// Gives an item of a plan other days, and with `lane` another lane. `end` is the day after its last one.
    MovePlanItem {
        element_id: String,
        /// The first day of the calendar that both are counted from, as 2026-04-01.
        first_day: String,
        row: u32,
        start: i64,
        end: i64,
        #[serde(default)]
        lane: Option<usize>,
    },
    MoveChartLabel {
        element_id: String,
        cc_shape_id: String,
        dx_pt: f64,
        dy_pt: f64,
    },
    ResizeChartBounds {
        element_id: String,
        bounds_pt: RectPt,
    },
    /// Selects these shapes. With `is_whole` also every part of the charts whose frames are among them, ready to be copied.
    SelectCharts {
        shape_ids: Vec<u32>,
        is_whole: bool,
    },
    /// Deletes the charts of these frames with their numbers.
    DeleteCharts {
        shape_ids: Vec<u32>,
    },
    /// Draws a chart once more, somewhere else on its slide.
    CopyChart {
        element_id: String,
        bounds_pt: RectPt,
    },
    UpdateChartStyle {
        element_id: String,
        #[serde(default)]
        series_idx: Option<usize>,
        #[serde(default)]
        fill_rgb: Option<u32>,
        /// With `pct`, a tint for the series instead of a plain color.
        #[serde(default)]
        slot: Option<u8>,
        #[serde(default)]
        pct: Option<u8>,
        #[serde(default)]
        number_format: Option<String>,
        #[serde(default)]
        decimals: Option<u8>,
        #[serde(default)]
        label_content: Option<String>,
        #[serde(default)]
        gap_width_pct: Option<u16>,
        #[serde(default)]
        font_name: Option<String>,
        #[serde(default)]
        flip: Option<bool>,
        #[serde(default)]
        reverse_series: Option<bool>,
        #[serde(default)]
        upside_down: Option<bool>,
        #[serde(default)]
        mekko_absolute: Option<bool>,
        #[serde(default)]
        other_pct: Option<u8>,
    },
    AddDecoration {
        element_id: String,
        kind: String,
        #[serde(default)]
        series_idx: Option<usize>,
    },
    RemoveDecoration {
        element_id: String,
        deco_id: u32,
    },
    UpdateDecoration {
        element_id: String,
        deco_id: u32,
        #[serde(default)]
        unit: Option<String>,
        #[serde(default)]
        style: Option<String>,
    },
    DragDecoration {
        element_id: String,
        deco_id: u32,
        handle: String,
        x_pt: f64,
        y_pt: f64,
    },
    /// Picks an entry of one of the popups in the payload's `options`.
    SetChartOption {
        element_id: String,
        id: String,
        choice: usize,
    },
    /// Changes an axis of a chart, "value" or "category".
    Axis {
        element_id: String,
        axis: String,
        edit: AxisEdit,
    },
    Legend {
        element_id: String,
        edit: LegendEdit,
    },
}

/// One change of an axis, as the panel sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisEdit {
    /// The largest number, the smallest or the step, "max", "min" or "step". In full numbers; none is worked out again.
    Scale {
        part: String,
        #[serde(default)]
        value: Option<f64>,
        /// With an axis break, so that bars may begin above zero.
        #[serde(default)]
        add_break: bool,
    },
    Automatic,
    Switch { id: String, on: bool },
    Break { on: bool },
    Side { far: bool },
    Across { on: bool },
    Reverse { on: bool },
    Percent { on: bool },
    Unit { pow: u8 },
    /// Brings a value axis that does not show.
    Add,
    /// Takes all of it away that shows: line, numbers, marks, gridlines and title.
    Remove,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegendEdit {
    Show { on: bool },
    /// "right", "inside", "top" or "bottom".
    Place { id: String },
    /// The names side by side, or under each other.
    Row { on: bool },
    /// Where its upper left corner was let go.
    Move { x_pt: f64, y_pt: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolEdit {
    /// One step further, or a new Harvey ball where there is none.
    Ball,
    /// The same for a checkbox.
    Checkbox,
    /// Cuts the balls into so many parts.
    Parts(u8),
    /// Turns balls into checkboxes and back.
    OtherKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableEdit {
    /// Sorts the rows by the column of the cell, smallest first.
    SortUp,
    SortDown,
    /// Shades every other row, or none.
    Shade,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeChartSpec {
    pub chart_type: String,
    pub title: Option<String>,
    pub bounds_pt: RectPt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasheetModel {
    pub title: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MiniToolbarSpec {
    pub shape_ids: Vec<u32>,
    /// False for lines alone, which have no inside.
    pub can_fill: bool,
    pub fill_rgb: Option<u32>,
    pub line_rgb: Option<u32>,
    pub line_weight_pt: Option<f64>,
    pub line_dash_style: Option<i32>,
    pub font_name: Option<String>,
    pub font_size_pt: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayOutline {
    pub shape_id: u32,
    pub rect_px: RectPx,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayHandle {
    pub id: String,
    pub center_px: (f64, f64),
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayGuide {
    pub start_px: (f64, f64),
    pub end_px: (f64, f64),
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayFrame {
    pub outlines: Vec<OverlayOutline>,
    pub handles: Vec<OverlayHandle>,
    pub guides: Vec<OverlayGuide>,
    pub lasso_rect_px: Option<RectPx>,
}

pub trait OfficeHost {
    fn active_presentation_id(&self) -> Result<String, HostError>;
    fn active_slide_transform(&self) -> Result<SlideTransform, HostError>;
    fn selection_snapshot(&self) -> Result<SelectionSnapshot, HostError>;
    fn read_slide_container(&self, slide_id: u32) -> Result<Option<Vec<u8>>, HostError>;
    fn write_slide_container(&self, slide_id: u32, blob: &[u8]) -> Result<(), HostError>;
    fn read_presentation_tag(&self, key: &str) -> Result<Option<String>, HostError>;
    fn write_presentation_tag(&self, key: &str, val: &str) -> Result<(), HostError>;
    fn apply_shape_batch(&self, ops: &[ShapeOp]) -> Result<Vec<ShapeHandle>, HostError>;
    fn upsert_native_chart(
        &self,
        slide_id: u32,
        chart: &NativeChartSpec,
    ) -> Result<ShapeHandle, HostError>;
    fn read_shape_tags(&self, shape_id: &str) -> Result<Vec<(String, String)>, HostError>;
    fn export_current_deck_temp(&self) -> Result<PathBuf, HostError>;
}

pub trait SlideCanvasOverlay {
    fn sync_window_frame(&self, slide_rect_screen: RectPx);
    fn render_scene(&self, frame: &OverlayFrame);
    fn show_mini_toolbar(&self, anchor_pt: (f64, f64), spec: &MiniToolbarSpec);
    fn hide_mini_toolbar(&self);
    fn open_datasheet(&self, anchor_pt: (f64, f64), sheet: &DatasheetModel);
}
