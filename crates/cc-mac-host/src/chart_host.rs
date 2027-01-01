//! Hybrid in-place chart authoring & update engine for `MacPowerPointHost`.
//!
//! Attempts native PowerPoint `<c:chart>` creation/update via `AddChart2` + `SeriesCollection`
//! (without ever calling `ChartData.Activate()`, which spawns Excel on Mac). If Mac COM cannot
//! mutate a chart's series cleanly in place, deletes the partial native chart and falls back to
//! crisp tagged DrawingML geometry on the **exact same slide**, keeping `datasheet.xlsx` and
//! `model.json` intact.

use crate::axis::{AxisContext, LegendContext};
use crate::com::{rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::pull::{Pull, Trace};
use crate::sources::{MAX_COLS, MAX_ROWS};
use crate::{hint, reason, steps, write_log_line};
use cc_charts::decorations::{self, DecorationHandle, DiffUnit};
use cc_charts::labels::ManualLabelOffset;
use cc_charts::style::Look;
use cc_charts::tint::{Tint, OWN};
use cc_charts::gantt::PlanItem;
use cc_charts::{gantt, pie, scatter};
use cc_charts::sequence::{
    compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, ChartOption, CompiledSequenceChart,
    CompiledShape, CompiledShapeKind, LabelContentMode, NumberFormatKind, SequenceChartKind,
    take_typed, typed_row, SequenceChartModel, SeriesPlotType,
};
use cc_datasheet::Datasheet;
use cc_office_com::{
    HostError, Needed, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeHandle, ShapeOp, ShapeSnapshot,
};
use cc_ooxml::persistence::{
    RectPtBaseline, ShapeBaseline, SlideContainerMeta, SlideContainerPackage,
    write_sheets, SlideModel, TrackedObject, FORMAT_VERSION,
};
use cc_ooxml::reconcile::{ExternalEdit, ExternalEditKind};
use cc_ooxml::xlsx::{XlsxSheet, XlsxWorkbook};
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID, TAG_SHAPE_ROLE};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

const MSO_SHAPE_RECTANGLE: i32 = 1;
const MSO_SHAPE_ROUNDED: i32 = 5;
const MSO_SHAPE_OVAL: i32 = 9;
const MSO_FREEFORM: i32 = 5;
const MSO_SHAPE_BLOCK_ARC: i32 = 20;
const MSO_SHAPE_PIE: i32 = 142;
const MSO_TEXT_HORIZONTAL: i32 = 1;
const MSO_ANCHOR_MIDDLE: i32 = 3;
const MSO_FLIP_HORIZONTAL: i32 = 0;
const MSO_FLIP_VERTICAL: i32 = 1;
const MSO_EDITING_AUTO: i32 = 0;
const MSO_EDITING_CORNER: i32 = 1;
const MSO_SEGMENT_LINE: i32 = 0;
const MSO_ARROWHEAD_TRIANGLE: i32 = 2;
const PP_AUTO_SIZE_NONE: i32 = 0;
const XL_LINE_STYLE_NONE: i32 = -4142;
const XL_LINE_MARKERS: i32 = 65;
const XL_CATEGORY_AXIS: i32 = 1;
const XL_VALUE_AXIS: i32 = 2;
const XL_TICK_LABEL_NONE: i32 = -4142;

/// Charts made by PowerPoint itself. Off: that path needs Excel and has never run, so installing Excel must not switch
/// charts over to it. Every tested chart is made of our own shapes.
const NATIVE_CHARTS: bool = false;

pub const TAG_SERIES_IDX: &str = "CC_SERIES_IDX";
pub const TAG_CHART_MODE: &str = "CC_CHART_MODE";
/// Which outline a freeform was drawn with.
const TAG_OUTLINE: &str = "CC_OUTLINE";

#[derive(Debug, Clone, Serialize)]
pub struct ChartLabelAnchor {
    pub cc_shape_id: String,
    pub ppt_shape_id: u32,
    pub role: String,
    pub series_idx: Option<usize>,
    pub anchor_x_pt: f64,
    pub anchor_y_pt: f64,
    pub offset_dx_pt: f64,
    pub offset_dy_pt: f64,
    pub bounds_pt: RectPt,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChartContextPayload {
    pub element_id: String,
    pub kind: String,
    pub title: String,
    pub bounds_pt: RectPt,
    pub number_format: String,
    pub decimals: u8,
    pub label_content: String,
    /// `None` when the chart has no columns.
    pub gap_width_pct: Option<u16>,
    pub font_name: String,
    /// The font the drawing gives the selected part: a strong one for what stands out.
    #[serde(skip)]
    pub part_font: String,
    pub is_flippable: bool,
    pub selected_label_shape_id: Option<String>,
    pub selected_series_idx: Option<usize>,
    pub selected_series_fill_rgb: Option<u32>,
    /// For the row of colors: the selected part as it is drawn, what it has by itself, how its color was made, and the series it could be taken for.
    #[serde(skip)]
    pub part_rgb: Option<u32>,
    #[serde(skip)]
    pub own_rgb: Option<u32>,
    #[serde(skip)]
    pub tint: Option<Tint>,
    #[serde(skip)]
    pub looks_like: Option<String>,
    #[serde(skip)]
    pub ground_rgb: u32,
    pub series_colors: Vec<u32>,
    pub label_anchors: Vec<ChartLabelAnchor>,
    pub decoration: Option<DecorationContext>,
    pub handles: Vec<DecorationHandle>,
    pub can_add: Vec<&'static str>,
    /// `None` when the chart cannot be turned over.
    pub upside_down: Option<bool>,
    pub mekko: Option<MekkoContext>,
    pub options: Vec<ChartOption>,
    /// A small picture for each choice of how a map is drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_faces: Option<Vec<crate::maps::Picture>>,
    /// False for a project plan, which has no numbers to format, and for a clinical chart, which writes them its own way.
    pub has_numbers: bool,
    pub can_reorder: bool,
    /// The selected part can get another number by hand.
    pub pull: Option<Pull>,
    /// The selected axis, for its ruler and its row.
    pub axis: Option<AxisContext>,
    /// The selected legend and the places it can be dragged to.
    pub legend: Option<LegendContext>,
    /// The selected item of a plan, which can be moved by days.
    pub plan: Option<PlanItem>,
    /// What the last pull or move in this chart did.
    pub trace: Option<Trace>,
    /// The sheet as the slide has it now.
    #[serde(skip)]
    pub sheet: Option<XlsxSheet>,
    /// It still has the numbers it came with.
    #[serde(skip)]
    pub is_example: bool,
    /// The bits of `axis`, for the submenu *Axes and Legend*.
    #[serde(skip)]
    pub ribbon_axes: u8,
}

impl ChartContextPayload {
    /// One bit for each of `decorations::KINDS` that fits.
    pub fn decoration_bits(&self) -> u8 {
        decorations::KINDS.iter().enumerate().filter(|(_, k)| self.can_add.contains(k)).fold(0, |bits, (i, _)| bits | 1 << i)
    }
}

/// The arrow, line, bracket or break that is selected on the slide.
#[derive(Debug, Clone, Serialize)]
pub struct DecorationContext {
    pub id: u32,
    pub kind: &'static str,
    pub unit: Option<DiffUnit>,
    pub style: Option<&'static str>,
    pub styles: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize)]
pub struct MekkoContext {
    /// `None` for a pie, which can group small parts but has no axis.
    pub absolute: Option<bool>,
    pub other_pct: u8,
}

/// The selected chart part and its font, next to the font of the whole chart.
#[derive(Clone)]
struct SeenFont {
    part: (u32, u32),
    part_font: String,
    chart_font: String,
    /// What the drawing itself gives the selected part.
    own_font: String,
    /// The whole slide, to come back to.
    shapes: Vec<ShapeSnapshot>,
}

impl SeenFont {
    /// PowerPoint's own font box changes only the selected part.
    fn picked_since(&self, before: &SeenFont) -> bool {
        self.part == before.part
            && self.chart_font == before.chart_font
            && self.part_font != before.part_font
            && self.part_font != self.chart_font
            // What stands out has a strong font of its own, which a change of the chart moves to another part.
            && self.part_font != self.own_font
    }
}

const MAX_TYPING_KNOWN: usize = 64;

/// Typing on the slide, as far as the charts do not know about it yet.
#[derive(Default)]
struct Typing {
    slide: u32,
    /// The slide at the last look before the typing. Not known when something else was looked at since.
    before: Option<Vec<ShapeSnapshot>>,
    has_cursor: bool,
    /// What the charts already went after. It comes back when that is undone, or when it failed.
    known: Vec<(u32, Vec<SequenceChartModel>)>,
}

impl Typing {
    fn forget(&mut self) {
        *self = Typing { known: std::mem::take(&mut self.known), ..Typing::default() };
    }

    /// When there is something for the charts to take over: the slide before it was typed, if that is known.
    fn is_over(&mut self, snap: &SelectionSnapshot, typed: &[SequenceChartModel]) -> Option<Option<Vec<ShapeSnapshot>>> {
        if self.slide != snap.active_slide_id {
            self.forget();
            self.slide = snap.active_slide_id;
        }
        // With the cursor still in the text, the number may not be finished.
        if snap.selection_kind == SelectionKind::Text && !typed.is_empty() {
            self.has_cursor = true;
            return None;
        }
        let had_cursor = std::mem::take(&mut self.has_cursor);
        let before = self.before.replace(snap.shapes.clone());
        let now = (self.slide, typed.to_vec());
        let is_known = self.known.contains(&now);
        if typed.is_empty() || is_known && !had_cursor {
            return None;
        }
        if !is_known {
            if self.known.len() >= MAX_TYPING_KNOWN {
                let drop_count = self.known.len() + 1 - MAX_TYPING_KNOWN;
                self.known.drain(..drop_count);
            }
            self.known.push(now);
        }
        Some(before)
    }
}

/// The font a part is drawn in, by its shape id.
fn font_given(chart: &CompiledSequenceChart, shape_id: Option<&str>, chart_font: &str) -> String {
    let part = chart.overlay_shapes.iter().chain(&chart.fallback_geometry_shapes).find(|s| Some(s.cc_shape_id.as_str()) == shape_id);
    part.and_then(|s| s.font.clone()).unwrap_or_else(|| chart_font.into())
}

/// The font of a part, or the picked one when its words differ: a cursor in a label restyles only the word it is in.
fn part_font(whole: Option<&str>, chart_font: &str, words: impl FnOnce() -> Vec<String>) -> Option<String> {
    match whole {
        Some(font) if !font.is_empty() => Some(font.into()),
        _ => words().into_iter().find(|font| !font.is_empty() && font != chart_font),
    }
}

thread_local! {
    static SEEN_FONT: RefCell<Option<SeenFont>> = const { RefCell::new(None) };
    static TYPING: RefCell<Typing> = RefCell::default();
    static LAST_HIGHLIGHT_CLICK: RefCell<Option<(u32, String, Option<usize>)>> = const { RefCell::new(None) };
    static MAP_FACES_CACHE: RefCell<Option<(String, bool, Vec<crate::maps::Picture>)>> = const { RefCell::new(None) };
}

fn cached_map_faces(model: &SequenceChartModel) -> Vec<crate::maps::Picture> {
    let circles = model.map.has_circles();
    MAP_FACES_CACHE.with_borrow_mut(|slot| {
        if let Some((place, c, faces)) = slot.as_ref() {
            if place == &model.map.place && *c == circles {
                return faces.clone();
            }
        }
        let faces = crate::maps::faces(model);
        *slot = Some((model.map.place.clone(), circles, faces.clone()));
        faces
    })
}

/// The slide as it was is no longer one undo away.
pub(crate) fn forget_looks() {
    SEEN_FONT.set(None);
    TYPING.with_borrow_mut(Typing::forget);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) const DATA_GONE: &str = "The data behind this chart is gone. The chart is only a drawing now. To change numbers, insert a new chart.";

/// `what` changes with a theme or a style of this name. `by_hand` counts the diagrams that lost changes made by hand.
pub(crate) fn look_note(name: &str, what: &str, changed: usize, by_hand: usize, only_selected: bool) -> String {
    let note = match (only_selected, changed) {
        (false, 0) => format!("New {what} will be in {name}."),
        (false, _) => format!("All {what} are in {name} now."),
        (true, 0) => format!("The selection is already in {name}."),
        (true, _) => format!("Now in {name}. Select nothing to change the whole deck."),
    };
    let lost = match by_hand {
        0 => return note,
        1 => "1 diagram".into(),
        _ => format!("{by_hand} diagrams"),
    };
    format!("{note} {lost} had changes made by hand. Undo brings them back.")
}

/// A chart whose theme is not here would come out in the colors of House.
pub(crate) fn can_draw(look: Option<Look>) -> Result<(), HostError> {
    if look.is_none_or(Look::is_known) {
        return Ok(());
    }
    Err(hint("A chart stays as it is: its theme is not on this Mac. Pick another theme for it in the Theme menu, then try again."))
}

/// The next number after all that are in use on the slide.
fn new_chart_id(taken: impl IntoIterator<Item = String>) -> String {
    let highest = taken.into_iter().filter_map(|id| id.strip_prefix("cc_chart_")?.parse::<u32>().ok()).max();
    format!("cc_chart_{}", highest.unwrap_or(0) + 1)
}

/// Under a title of two lines, with the texts of the chart at the margin of the slide.
fn chart_bounds_for_slot(kind: SequenceChartKind, existing_chart_count: usize) -> RectPtBaseline {
    let (left, top, width) = match existing_chart_count {
        // A plan needs its year, the clinical charts their tables, and a map its small countries.
        _ if matches!(kind, SequenceChartKind::Gantt | SequenceChartKind::Map) || kind.is_clinical() => (36.0, 134.0, 888.0),
        // 1st chart on the left half, 2nd on the right one; cascade gently if 3+.
        0 => (36.0, 134.0, 432.0),
        1 => (492.0, 134.0, 432.0),
        n => {
            let offset = ((n - 2) as f64 * 12.0).min(24.0);
            (60.0 + offset, 104.0 + offset, 432.0)
        }
    };
    RectPtBaseline { left, top, width, height: 360.0 }
}

fn too_big(advice: &str) -> HostError {
    HostError::Unsupported(format!("The sheet of this chart is too big. {advice}"))
}

pub(crate) fn is_too_big(sheet: &XlsxSheet) -> bool {
    let (rows, cols) = sheet.dimensions();
    rows > MAX_ROWS || cols > MAX_COLS
}

/// The charts of a slide without those whose sheet is too big: they stay as they are, and are in nobody's way.
pub(crate) fn readable_charts(pkg: &SlideContainerPackage) -> impl Iterator<Item = &TrackedObject> {
    pkg.model.objects.iter().filter(|o| o.kind == "sequence_chart" && !sheet_of(pkg, o).is_some_and(is_too_big))
}

/// What the sheets of a slide's charts say that no study can report, each with its chart.
pub(crate) fn rises_in(pkg: &SlideContainerPackage) -> Vec<(String, String)> {
    let of = |o: &TrackedObject| -> Option<Vec<(String, String)>> {
        let model = parse_model_from_obj(o)?;
        let sheet = sheet_in(pkg, o).ok()?;
        let said = cc_charts::clinical::km::rises(&model, &extract_series_from_datasheet(&sheet));
        Some(said.into_iter().map(|said| (o.element_id.clone(), said)).collect())
    };
    readable_charts(pkg).filter_map(of).flatten().collect()
}

/// The charts that still have the numbers they came with.
pub(crate) fn example_charts(pkg: &SlideContainerPackage) -> impl Iterator<Item = &TrackedObject> {
    readable_charts(pkg).filter(|chart| {
        let sheet = sheet_in(pkg, chart).ok();
        parse_model_from_obj(chart).zip(sheet).is_some_and(|(model, sheet)| crate::sheet::is_example(&model, &sheet))
    })
}

/// The frames of these charts, for the mark that stands above each.
pub(crate) fn example_frames(pkg: &SlideContainerPackage, snap: &SelectionSnapshot) -> Vec<u32> {
    let names: Vec<String> = example_charts(pkg).map(|chart| format!("{}_frame", chart.element_id)).collect();
    snap.shapes.iter().filter(|shape| names.contains(&shape.name)).map(|shape| shape.shape_id).collect()
}

/// The sheet of one chart. One that names none comes from an old deck: its sheet is the first that no other chart has.
pub(crate) fn sheet_of<'a>(pkg: &'a SlideContainerPackage, chart: &TrackedObject) -> Option<&'a XlsxSheet> {
    let is_free = |sheet: &&XlsxSheet| pkg.model.objects.iter().all(|o| o.element_id != sheet.name);
    let unnamed = || pkg.datasheet.sheets.iter().find(is_free).filter(|_| chart.sheet_name.is_none());
    pkg.datasheet.sheet_by_name(chart.sheet_name.as_deref().unwrap_or(&chart.element_id)).or_else(unnamed)
}

pub(crate) fn sheet_in(pkg: &SlideContainerPackage, chart: &TrackedObject) -> Result<Datasheet, HostError> {
    match sheet_of(pkg, chart) {
        Some(sheet) if is_too_big(sheet) => Err(too_big("The chart stays as it is. To change its numbers, insert a new chart.")),
        Some(sheet) => Ok(Datasheet::from_xlsx_sheet(sheet)),
        // The numbers of another chart would be worse than none.
        None => Err(HostError::Unsupported(DATA_GONE.into())),
    }
}

pub(crate) fn parse_model_from_obj(obj: &TrackedObject) -> Option<SequenceChartModel> {
    let val = obj.chart_config.as_ref()?;
    serde_json::from_value(val.clone()).ok()
}

/// A chart and its sheet as the slide keeps them.
pub(crate) fn stored_chart(pkg: &SlideContainerPackage, element_id: &str) -> Option<(SequenceChartModel, Datasheet)> {
    let chart = pkg.model.objects.iter().find(|o| o.element_id == element_id)?;
    Some((parse_model_from_obj(chart)?, sheet_in(pkg, chart).ok()?))
}

/// The chart after what was typed on the slide into its title, a value line or a bracket. None when that changes nothing.
fn with_typed_text(model: &SequenceChartModel, edits: &[ExternalEdit]) -> Option<SequenceChartModel> {
    let mut adopted = model.clone();
    for edit in edits.iter().filter(|e| e.element_id == model.chart_id) {
        if let ExternalEditKind::TextChanged { live: Some(live), .. } = &edit.kind {
            adopt_part_text(&mut adopted, &edit.cc_shape_id, &edit.role, live);
        }
    }
    (adopted != *model).then_some(adopted)
}

fn adopt_part_text(model: &mut SequenceChartModel, part_id: &str, role: &str, typed: &str) {
    if let Some(row) = typed_row(model, part_id) {
        model.typed_labels.insert(row, typed.into());
    } else if let Some(id) = decorations::decoration_of_shape(part_id) {
        decorations::adopt_text(model, id, typed);
    // A title beside an axis is told by its name, the one over the chart by its role.
    } else if !cc_charts::axes::adopt_text(model, part_id, typed) && role == "chart_title" {
        model.title = typed.into();
    }
}

pub(crate) fn rect_baseline_to_pt(r: RectPtBaseline) -> RectPt {
    RectPt {
        left: r.left,
        top: r.top,
        width: r.width,
        height: r.height,
    }
}

/// Handles of the chart itself show whatever is selected, those of a slice or an arrow only with it.
fn is_handle_shown(h: &DecorationHandle, decoration: Option<u32>, series: Option<usize>) -> bool {
    match h.handle.strip_prefix("slice_") {
        Some(slice) => slice.parse().ok() == series,
        None => h.deco_id == 0 || Some(h.deco_id) == decoration,
    }
}

/// PowerPoint keeps the angles of a shape between -180 and 180 degrees.
fn half_turn(deg: f64) -> f64 {
    let turned = deg.rem_euclid(360.0);
    ((if turned > 180.0 { turned - 360.0 } else { turned }) * 1000.0).round() / 1000.0
}

/// Same shape, wherever on the slide it is.
fn outline_key(spec: &CompiledShape) -> String {
    let mut hash = DefaultHasher::new();
    spec.kind.eq(&CompiledShapeKind::Polygon).hash(&mut hash);
    for (x, y) in spec.points.iter().chain(spec.rings.iter().flatten()) {
        let tenths = |v: f64| (v * 10.0).round() as i64;
        (tenths(x - spec.bounds_pt.left), tenths(y - spec.bounds_pt.top)).hash(&mut hash);
    }
    format!("{:016x}", hash.finish())
}

/// The islands of an area as shapes of their own, as PowerPoint on the Mac cannot join them. All have the number of their
/// area, so whichever is selected stands for the country. The order stays, as what lies in a hole is drawn over it later.
fn islands(spec: &CompiledShape) -> Vec<CompiledShape> {
    let island = |(i, ring): (usize, &Vec<(f64, f64)>)| {
        let (mut least, mut most) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for (x, y) in ring {
            (least, most) = ((least.0.min(*x), least.1.min(*y)), (most.0.max(*x), most.1.max(*y)));
        }
        CompiledShape {
            cc_shape_id: if i == 0 { spec.cc_shape_id.clone() } else { format!("{}{ISLAND}{}", spec.cc_shape_id, i + 1) },
            bounds_pt: RectPtBaseline { left: least.0, top: least.1, width: most.0 - least.0, height: most.1 - least.1 },
            rings: vec![ring.clone()],
            ..spec.clone()
        }
    };
    if spec.kind == CompiledShapeKind::Area { spec.rings.iter().enumerate().map(island).collect() } else { vec![spec.clone()] }
}

/// The colors of the series, or on a map those of the countries.
pub(crate) fn series_colors(model: &SequenceChartModel, chart: &CompiledSequenceChart) -> Vec<u32> {
    if model.kind == SequenceChartKind::Map {
        return chart.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_area").filter_map(|s| s.fill_rgb).collect();
    }
    chart.native.series.iter().map(|s| s.fill_rgb).collect()
}

/// Between the name of an area and the number of its island.
pub(crate) const ISLAND: char = '#';

/// All points in one call: point by point a map of the world would take many seconds.
fn add_area(shapes: &ComDispatch, ring: &[(f64, f64)]) -> Result<ComVariant, HostError> {
    // It is closed, and gets a fill, only when it ends where it began.
    let closed: Vec<_> = ring.iter().chain(ring.first()).copied().collect();
    let points = ComVariant::from_points(&closed, shapes.ops()).ok_or_else(|| HostError::Internal("no list of points".into()))?;
    shapes.call_method("AddPolyline", &[points])
}

/// Why a tool for the selected chart does nothing. It goes on after a click when there is a chart to click.
pub(crate) fn no_chart(snap: &SelectionSnapshot, say: &str) -> HostError {
    if snap.shapes.iter().any(|shape| crate::arrange::tag(shape, TAG_ELEMENT_ID).is_some()) {
        HostError::Missing { what: Needed::Chart, say: say.into() }
    } else {
        hint("There is no chart on this slide. Insert one first.")
    }
}

impl MacPowerPointHost {
    /// The shapes of a chart by name (with any cached `TAG_OUTLINE`), and their names from back to front.
    fn index_element_shapes(&self, slide: &ComDispatch, element_id: &str) -> (BTreeMap<String, (ComDispatch, Option<String>)>, Vec<String>) {
        let (mut map, mut order) = (BTreeMap::new(), Vec::new());
        let Ok(shapes) = slide.get_dispatch("Shapes") else {
            return (map, order);
        };
        let Ok(count) = shapes.get_i32("Count") else {
            return (map, order);
        };
        let ops = self.app.ops();
        for idx in 1..=count {
            let Ok(shape) = shapes
                .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "Shapes.Item".into(),
                        hresult: -2147352571,
                    })
                })
            else {
                continue;
            };
            let tags = self.read_tags(&shape, false);
            let el_match = tags.iter().any(|(k, v)| k == TAG_ELEMENT_ID && v == element_id);
            if !el_match {
                continue;
            }
            let outline = tags.iter().find(|(k, _)| k == TAG_OUTLINE).map(|(_, v)| v.clone());
            if let Some((_, cc_id)) = tags.iter().find(|(k, _)| k == TAG_SHAPE_ID) {
                order.push(cc_id.clone());
                map.insert(cc_id.clone(), (shape, outline));
            }
        }
        (map, order)
    }

    fn try_upsert_native_chart_shape(
        &self,
        slide: &ComDispatch,
        element_id: &str,
        compiled: &CompiledSequenceChart,
        existing_map: &mut BTreeMap<String, (ComDispatch, Option<String>)>,
    ) -> Option<(ComDispatch, RectPtBaseline)> {
        let ops = self.app.ops();
        let native_id = format!("{element_id}_native_chart");
        let b = compiled.native.bounds_pt;

        let chart_shape = if let Some((existing, _)) = existing_map.get(&native_id) {
            let _ = existing.put_prop("Left", ComVariant::from_f32(b.left as f32, ops));
            let _ = existing.put_prop("Top", ComVariant::from_f32(b.top as f32, ops));
            let _ = existing.put_prop("Width", ComVariant::from_f32(b.width as f32, ops));
            let _ = existing.put_prop("Height", ComVariant::from_f32(b.height as f32, ops));
            existing.clone()
        } else {
            let shapes = slide.get_dispatch("Shapes").ok()?;
            let added = shapes
                .call_method(
                    "AddChart2",
                    &[
                        ComVariant::from_i32(-1, ops),
                        ComVariant::from_i32(compiled.native.xl_chart_type, ops),
                        ComVariant::from_f32(b.left as f32, ops),
                        ComVariant::from_f32(b.top as f32, ops),
                        ComVariant::from_f32(b.width as f32, ops),
                        ComVariant::from_f32(b.height as f32, ops),
                    ],
                )
                .ok()?
                .into_dispatch()?;
            added
        };

        let is_new = !existing_map.contains_key(&native_id);
        let cleanup_if_new = || {
            if is_new {
                let _ = chart_shape.call_method("Delete", &[]);
            }
        };

        let chart = match chart_shape.get_dispatch("Chart") {
            Ok(c) => c,
            Err(_) => {
                cleanup_if_new();
                return None;
            }
        };

        // Ensure native chart type matches (handles flip horizontal/vertical cleanly in place).
        let _ = chart.put_prop("ChartType", ComVariant::from_i32(compiled.native.xl_chart_type, ops));
        let _ = chart.put_prop("HasTitle", ComVariant::from_bool(false, ops));
        let _ = chart.put_prop("HasLegend", ComVariant::from_bool(false, ops));

        // Transparent chart/plot area so labels & slide card stay crisp.
        if let Ok(ca) = chart.get_dispatch("ChartArea") {
            if let Ok(border) = ca.get_dispatch("Border") {
                let _ = border.put_prop("LineStyle", ComVariant::from_i32(XL_LINE_STYLE_NONE, ops));
            }
            if let Ok(fmt) = ca.get_dispatch("Format") {
                if let Ok(fill) = fmt.get_dispatch("Fill") {
                    let _ = fill.put_prop("Visible", ComVariant::from_i32(0, ops));
                }
                if let Ok(line) = fmt.get_dispatch("Line") {
                    let _ = line.put_prop("Visible", ComVariant::from_i32(0, ops));
                }
            }
        }
        if let Ok(pa) = chart.get_dispatch("PlotArea") {
            if let Ok(fmt) = pa.get_dispatch("Format") {
                if let Ok(fill) = fmt.get_dispatch("Fill") {
                    let _ = fill.put_prop("Visible", ComVariant::from_i32(0, ops));
                }
                if let Ok(line) = fmt.get_dispatch("Line") {
                    let _ = line.put_prop("Visible", ComVariant::from_i32(0, ops));
                }
            }
        }

        // Synchronously mutate series values/colors WITHOUT calling ChartData.Activate().
        let sc = match chart.call_method("SeriesCollection", &[]).and_then(|v| {
            v.into_dispatch().ok_or(HostError::ComFailure {
                operation: "SeriesCollection".into(),
                hresult: -2147352571,
            })
        }) {
            Ok(s) => s,
            Err(err) => {
                write_log_line(&format!("event=native_chart_series_err err=\"{err}\""));
                cleanup_if_new();
                return None;
            }
        };

        let existing_count = sc.get_i32("Count").unwrap_or(0).max(0) as usize;
        let target_count = compiled.native.series.len();
        if existing_count != target_count {
            // Do not fight PowerPoint Mac's workbook cache if series count can't be adjusted cleanly.
            if existing_count < target_count {
                for _ in existing_count..target_count {
                    if sc.call_method("NewSeries", &[]).is_err() {
                        write_log_line(&format!(
                            "event=native_chart_fallback reason=new_series_unsupported existing={existing_count} target={target_count}"
                        ));
                        cleanup_if_new();
                        return None;
                    }
                }
            } else {
                for idx in (target_count + 1..=existing_count).rev() {
                    let Ok(item) = sc
                        .call_get_with_args("Item", &[ComVariant::from_i32(idx as i32, ops)])
                        .and_then(|v| {
                            v.into_dispatch().ok_or(HostError::ComFailure {
                                operation: "SeriesCollection.Item".into(),
                                hresult: -2147352571,
                            })
                        })
                    else {
                        cleanup_if_new();
                        return None;
                    };
                    if item.call_method("Delete", &[]).is_err() {
                        write_log_line(&format!(
                            "event=native_chart_fallback reason=delete_series_unsupported existing={existing_count} target={target_count}"
                        ));
                        cleanup_if_new();
                        return None;
                    }
                }
            }
        }

        for (i, ser_spec) in compiled.native.series.iter().enumerate() {
            let Ok(ser) = sc
                .call_get_with_args("Item", &[ComVariant::from_i32((i + 1) as i32, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "SeriesCollection.Item".into(),
                        hresult: -2147352571,
                    })
                })
            else {
                cleanup_if_new();
                return None;
            };
            let _ = ser.put_prop("Name", ComVariant::from_str(&ser_spec.name, ops));
            let Some(vals_var) = ComVariant::from_f64_array(&ser_spec.values, ops) else {
                write_log_line("event=native_chart_fallback reason=safearray_unavailable");
                cleanup_if_new();
                return None;
            };
            if let Err(err) = ser.put_prop("Values", vals_var) {
                write_log_line(&format!("event=native_chart_fallback reason=put_values_failed err=\"{err}\""));
                cleanup_if_new();
                return None;
            }
            if let Some(cats_var) = ComVariant::from_str_array(&compiled.native.categories, ops) {
                let _ = ser.put_prop("XValues", cats_var);
            }
            let _ = ser.put_prop("HasDataLabels", ComVariant::from_bool(false, ops));

            let ole = rgb_to_ole_color(ser_spec.fill_rgb);
            if ser_spec.plot_type == SeriesPlotType::Line {
                let _ = ser.put_prop("ChartType", ComVariant::from_i32(XL_LINE_MARKERS, ops));
                if let Ok(fmt) = ser.get_dispatch("Format") {
                    if let Ok(line) = fmt.get_dispatch("Line") {
                        let _ = line.put_prop("Visible", ComVariant::from_i32(-1, ops));
                        let _ = line.put_prop("Weight", ComVariant::from_f32(2.25, ops));
                        if let Ok(fc) = line.get_dispatch("ForeColor") {
                            let _ = fc.put_prop("RGB", ComVariant::from_u32(ole, ops));
                        }
                    }
                }
            } else if let Ok(fmt) = ser.get_dispatch("Format") {
                if let Ok(fill) = fmt.get_dispatch("Fill") {
                    let _ = fill.call_method("Solid", &[]);
                    if let Ok(fc) = fill.get_dispatch("ForeColor") {
                        let _ = fc.put_prop("RGB", ComVariant::from_u32(ole, ops));
                    }
                }
            }
        }

        if let Ok(cg) = chart
            .call_get_with_args("ChartGroups", &[ComVariant::from_i32(1, ops)])
            .and_then(|v| {
                v.into_dispatch().ok_or(HostError::ComFailure {
                    operation: "ChartGroups".into(),
                    hresult: -2147352571,
                })
            })
        {
            let _ = cg.put_prop("GapWidth", ComVariant::from_i32(compiled.native.gap_width_pct as i32, ops));
        }

        // Our own labels replace the axis text, and only line up if both use the same scale and order.
        for axis_type in [XL_CATEGORY_AXIS, XL_VALUE_AXIS] {
            let Ok(Some(axis)) = chart
                .call_get_with_args("Axes", &[ComVariant::from_i32(axis_type, ops)])
                .map(ComVariant::into_dispatch)
            else {
                continue;
            };
            let _ = axis.put_prop("TickLabelPosition", ComVariant::from_i32(XL_TICK_LABEL_NONE, ops));
            if axis_type == XL_VALUE_AXIS {
                // A 100% chart's axis runs 0..1.
                let unit = if compiled.native.is_100_pct { 100.0 } else { 1.0 };
                let _ = axis.put_prop("MinimumScale", ComVariant::from_f32((compiled.axis_min / unit) as f32, ops));
                let _ = axis.put_prop("MaximumScale", ComVariant::from_f32((compiled.axis_max / unit) as f32, ops));
            } else if compiled.native.is_horizontal {
                let _ = axis.put_prop("ReversePlotOrder", ComVariant::from_bool(true, ops));
            }
        }

        // Read actual rendered PlotArea rect so overlaid <p:sp> labels align accurately.
        let mut actual_plot = compiled.plot_rect_pt;
        if let Ok(pa) = chart.get_dispatch("PlotArea") {
            if let (Ok(il), Ok(it), Ok(iw), Ok(ih)) = (
                pa.get_f64("InsideLeft"),
                pa.get_f64("InsideTop"),
                pa.get_f64("InsideWidth"),
                pa.get_f64("InsideHeight"),
            ) {
                if iw > 40.0 && ih > 40.0 {
                    actual_plot = RectPtBaseline {
                        left: b.left + il,
                        top: b.top + it,
                        width: iw,
                        height: ih,
                    };
                }
            }
        }

        let _ = chart_shape.put_prop("Name", ComVariant::from_str(&format!("CC_Chart_{element_id}"), ops));
        let _ = self.set_tag(&chart_shape, TAG_SHAPE_ID, &native_id);
        let _ = self.set_tag(&chart_shape, TAG_ELEMENT_ID, element_id);
        let _ = self.set_tag(&chart_shape, TAG_SHAPE_ROLE, "native_chart");
        let _ = self.set_tag(&chart_shape, TAG_CHART_MODE, "native_chart");

        existing_map.insert(native_id, (chart_shape.clone(), None));
        Some((chart_shape, actual_plot))
    }

    fn upsert_compiled_shape(
        &self,
        slide: &ComDispatch,
        element_id: &str,
        spec: &CompiledShape,
        font_name: &str,
        existing_map: &mut BTreeMap<String, (ComDispatch, Option<String>)>,
    ) -> Result<(ComDispatch, bool), HostError> {
        let ops = self.app.ops();
        let b = spec.bounds_pt;
        let outline = (!spec.points.is_empty() || !spec.rings.is_empty()).then(|| outline_key(spec));
        // A country can be a tile or a circle too, under the same name.
        let is_of_map = matches!(spec.role.as_str(), "chart_fb_area" | "chart_legend_size");
        let form = outline.clone().or_else(|| is_of_map.then(|| format!("{:?}", spec.kind)));
        if let (Some(key), Some((existing, cached_outline))) = (&form, existing_map.get(&spec.cc_shape_id)) {
            // Points of a finished freeform cannot be moved reliably, so another outline is another shape.
            if cached_outline.as_deref() != Some(key.as_str()) {
                existing.call_method("Delete", &[])?;
                existing_map.remove(&spec.cc_shape_id);
            }
        }
        if spec.role == "chart_fb_bar" && outline.is_none() {
            // The round end of a column is an outline too; without it the part is a plain box.
            if let Some((existing, _)) = existing_map.get(&spec.cc_shape_id).filter(|(s, _)| s.get_i32("Type").is_ok_and(|t| t == MSO_FREEFORM)) {
                existing.call_method("Delete", &[])?;
                existing_map.remove(&spec.cc_shape_id);
            }
        }
        let is_new = !existing_map.contains_key(&spec.cc_shape_id);

        if matches!(spec.kind, CompiledShapeKind::LeaderLine | CompiledShapeKind::Line) {
            let (x1, y1, x2, y2) = spec
                .line_endpoints
                .unwrap_or((b.left, b.top, b.left + b.width, b.top + b.height));
            let line_sh = if let Some((existing, _)) = existing_map.get(&spec.cc_shape_id) {
                // Update in place: deleting and re-adding would lift the line above bars and labels.
                existing.put_prop("Left", ComVariant::from_f32(x1.min(x2) as f32, ops))?;
                existing.put_prop("Top", ComVariant::from_f32(y1.min(y2) as f32, ops))?;
                existing.put_prop("Width", ComVariant::from_f32((x2 - x1).abs() as f32, ops))?;
                existing.put_prop("Height", ComVariant::from_f32((y2 - y1).abs() as f32, ops))?;
                // An arrowhead sits at the end of the line, so both directions count.
                for (flipped, wanted, how) in
                    [("HorizontalFlip", x2 < x1, MSO_FLIP_HORIZONTAL), ("VerticalFlip", y2 < y1, MSO_FLIP_VERTICAL)]
                {
                    if (existing.get_i32(flipped)? != 0) != wanted {
                        existing.call_method("Flip", &[ComVariant::from_i32(how, ops)])?;
                    }
                }
                existing.clone()
            } else {
                slide
                    .get_dispatch("Shapes")?
                    .call_method(
                        "AddLine",
                        &[
                            ComVariant::from_f32(x1 as f32, ops),
                            ComVariant::from_f32(y1 as f32, ops),
                            ComVariant::from_f32(x2 as f32, ops),
                            ComVariant::from_f32(y2 as f32, ops),
                        ],
                    )?
                    .into_dispatch()
                    .ok_or(HostError::ComFailure {
                        operation: "Shapes.AddLine".into(),
                        hresult: -2147352571,
                    })?
            };
            self.paint_line(&line_sh, spec);
            let _ = line_sh.put_prop("Name", ComVariant::from_str(&spec.cc_shape_id, ops));
            self.set_tag(&line_sh, TAG_SHAPE_ID, &spec.cc_shape_id)?;
            self.set_tag(&line_sh, TAG_ELEMENT_ID, element_id)?;
            self.set_tag(&line_sh, TAG_SHAPE_ROLE, &spec.role)?;
            if let Some(si) = spec.series_idx {
                let _ = self.set_tag(&line_sh, TAG_SERIES_IDX, &si.to_string());
            }
            return Ok((line_sh, is_new));
        }

        let round = match spec.kind {
            CompiledShapeKind::Oval => Some(MSO_SHAPE_OVAL),
            CompiledShapeKind::Pill => Some(MSO_SHAPE_ROUNDED),
            _ => None,
        };
        let shape = if let Some((existing, _)) = existing_map.get(&spec.cc_shape_id) {
            if let Some(kind) = round {
                existing.put_prop("AutoShapeType", ComVariant::from_i32(kind, ops))?;
            }
            existing.clone()
        } else {
            let shapes = slide.get_dispatch("Shapes")?;
            let added = match spec.kind {
                CompiledShapeKind::TextLabel => shapes.call_method(
                    "AddTextbox",
                    &[
                        ComVariant::from_i32(MSO_TEXT_HORIZONTAL, ops),
                        ComVariant::from_f32(b.left as f32, ops),
                        ComVariant::from_f32(b.top as f32, ops),
                        ComVariant::from_f32(b.width.max(4.0) as f32, ops),
                        ComVariant::from_f32(b.height.max(4.0) as f32, ops),
                    ],
                )?,
                CompiledShapeKind::Oval | CompiledShapeKind::Pill => shapes.call_method(
                    "AddShape",
                    &[
                        ComVariant::from_i32(round.unwrap_or(MSO_SHAPE_OVAL), ops),
                        ComVariant::from_f32(b.left as f32, ops),
                        ComVariant::from_f32(b.top as f32, ops),
                        ComVariant::from_f32(b.width.max(1.0) as f32, ops),
                        ComVariant::from_f32(b.height.max(1.0) as f32, ops),
                    ],
                )?,
                CompiledShapeKind::Area => {
                    let Some(ring) = spec.rings.first() else {
                        return Err(HostError::InvalidArgument("Empty area ring.".into()));
                    };
                    add_area(&shapes, ring)?
                }
                CompiledShapeKind::Polygon | CompiledShapeKind::Curve => {
                    let Some(first) = spec.points.first() else {
                        return Err(HostError::InvalidArgument("Empty shape points.".into()));
                    };
                    let at = |p: &(f64, f64)| [ComVariant::from_f32(p.0 as f32, ops), ComVariant::from_f32(p.1 as f32, ops)];
                    let [x, y] = at(first);
                    let builder = shapes
                        .call_method("BuildFreeform", &[ComVariant::from_i32(MSO_EDITING_CORNER, ops), x, y])?
                        .into_dispatch()
                        .ok_or(HostError::ComFailure { operation: "Shapes.BuildFreeform".into(), hresult: -2147352571 })?;
                    let closing = (spec.kind == CompiledShapeKind::Polygon).then_some(first);
                    for p in spec.points[1..].iter().chain(closing) {
                        let [x, y] = at(p);
                        let (line, auto) = (ComVariant::from_i32(MSO_SEGMENT_LINE, ops), ComVariant::from_i32(MSO_EDITING_AUTO, ops));
                        builder.call_method("AddNodes", &[line, auto, x, y])?;
                    }
                    builder.call_method("ConvertToShape", &[])?
                }
                _ => shapes.call_method(
                    "AddShape",
                    &[
                        ComVariant::from_i32(
                            match spec.arc {
                                Some(arc) if arc.hole > 0.0 => MSO_SHAPE_BLOCK_ARC,
                                Some(_) => MSO_SHAPE_PIE,
                                None => MSO_SHAPE_RECTANGLE,
                            },
                            ops,
                        ),
                        ComVariant::from_f32(b.left as f32, ops),
                        ComVariant::from_f32(b.top as f32, ops),
                        ComVariant::from_f32(b.width.max(1.0) as f32, ops),
                        ComVariant::from_f32(b.height.max(1.0) as f32, ops),
                    ],
                )?,
            }
            .into_dispatch()
            .ok_or(HostError::ComFailure {
                operation: "Shapes.Add(chart_shape)".into(),
                hresult: -2147352571,
            })?;
            added
        };

        if let Ok(fill) = shape.get_dispatch("Fill") {
            if let Some(rgb) = spec.fill_rgb {
                let _ = fill.put_prop("Visible", ComVariant::from_i32(-1, ops));
                let _ = fill.call_method("Solid", &[]);
                if let Ok(fc) = fill.get_dispatch("ForeColor") {
                    let _ = fc.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops));
                }
            } else {
                let _ = fill.put_prop("Visible", ComVariant::from_i32(0, ops));
            }
        }
        self.paint_line(&shape, spec);

        if let Some(ref txt) = spec.text {
            self.set_shape_text(&shape, txt)?;
            if let Ok(tf) = shape.get_dispatch("TextFrame") {
                let _ = tf.put_prop("MarginLeft", ComVariant::from_f32(0.0, ops));
                let _ = tf.put_prop("MarginRight", ComVariant::from_f32(0.0, ops));
                let _ = tf.put_prop("MarginTop", ComVariant::from_f32(0.0, ops));
                let _ = tf.put_prop("MarginBottom", ComVariant::from_f32(0.0, ops));
                let _ = tf.put_prop("WordWrap", ComVariant::from_i32(0, ops));
                let _ = tf.put_prop("AutoSize", ComVariant::from_i32(PP_AUTO_SIZE_NONE, ops));
                let _ = tf.put_prop("VerticalAnchor", ComVariant::from_i32(MSO_ANCHOR_MIDDLE, ops));
                if let Ok(tr) = tf.get_dispatch("TextRange") {
                    if let Ok(pf) = tr.get_dispatch("ParagraphFormat") {
                        let _ = pf.put_prop("Alignment", ComVariant::from_i32(spec.align.clamp(1, 3), ops));
                    }
                    if let Ok(font) = tr.get_dispatch("Font") {
                        if spec.font_size_pt > 0.0 {
                            let _ = font.put_prop("Size", ComVariant::from_f32(spec.font_size_pt as f32, ops));
                        }
                        let _ = font.put_prop("Bold", ComVariant::from_i32(if spec.bold { -1 } else { 0 }, ops));
                        if let Some(rgb) = spec.text_rgb {
                            if let Ok(c) = font.get_dispatch("Color") {
                                let _ = c.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops));
                            }
                        }
                    }
                }
            }
        }

        let is_new_plain_area = is_new
            && spec.kind == CompiledShapeKind::Area
            && spec.text.as_deref().unwrap_or("").is_empty();

        // Parts without text too: the font boxes show the font of whichever part is selected.
        if !is_new_plain_area {
            if let Ok(font) = shape
                .get_dispatch("TextFrame")
                .and_then(|tf| tf.get_dispatch("TextRange"))
                .and_then(|tr| tr.get_dispatch("Font"))
            {
                let _ = font.put_prop("Name", ComVariant::from_str(spec.font.as_deref().unwrap_or(font_name), ops));
            }
        }
        if let (Some((from, rgb)), Some(text)) = (spec.quiet_from, &spec.text) {
            let rest = text.encode_utf16().count().saturating_sub(from) as i32;
            let args = [from as i32 + 1, rest].map(|v| ComVariant::from_i32(v, ops));
            let quiet = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.call_get_with_args("Characters", &args)?;
            let font = dispatch(quiet, "TextRange.Characters")?.get_dispatch("Font")?;
            font.put_prop("Name", ComVariant::from_str(font_name, ops))?;
            font.put_prop("Bold", ComVariant::from_i32(0, ops))?;
            font.get_dispatch("Color")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
        }

        // Last, because PowerPoint shrinks a new text box around its text until AutoSize is off.
        if !is_new_plain_area {
            shape.put_prop("Left", ComVariant::from_f32(b.left as f32, ops))?;
            shape.put_prop("Top", ComVariant::from_f32(b.top as f32, ops))?;
        }
        if outline.is_none() {
            shape.put_prop("Width", ComVariant::from_f32(b.width.max(1.0) as f32, ops))?;
            shape.put_prop("Height", ComVariant::from_f32(b.height.max(1.0) as f32, ops))?;
        }
        if spec.kind == CompiledShapeKind::Pill {
            shape.get_dispatch("Adjustments")?.put_item(1, ComVariant::from_f32(0.5, ops))?;
        }
        if let Some(arc) = spec.arc {
            let adjustments = shape.get_dispatch("Adjustments")?;
            adjustments.put_item(1, ComVariant::from_f32(half_turn(arc.start_deg) as f32, ops))?;
            adjustments.put_item(2, ComVariant::from_f32(half_turn(arc.end_deg) as f32, ops))?;
            if arc.hole > 0.0 {
                // Thickness of the ring as a share of its width.
                adjustments.put_item(3, ComVariant::from_f32(((1.0 - arc.hole) / 2.0) as f32, ops))?;
            }
        }

        let _ = shape.put_prop("Name", ComVariant::from_str(&spec.cc_shape_id, ops));
        self.set_tag(&shape, TAG_SHAPE_ID, &spec.cc_shape_id)?;
        self.set_tag(&shape, TAG_ELEMENT_ID, element_id)?;
        self.set_tag(&shape, TAG_SHAPE_ROLE, &spec.role)?;
        if let Some(si) = spec.series_idx {
            let _ = self.set_tag(&shape, TAG_SERIES_IDX, &si.to_string());
        } else if !is_new && matches!(spec.role.as_str(), "chart_fb_area" | "chart_seg_label") {
            // Its row is gone, and the country stays, gray. So does the code on its tile.
            let _ = shape.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(TAG_SERIES_IDX, ops)]);
        }
        if let Some(key) = form {
            self.set_tag(&shape, TAG_OUTLINE, &key)?;
        }
        Ok((shape, is_new))
    }

    fn paint_line(&self, shape: &ComDispatch, spec: &CompiledShape) {
        let ops = self.app.ops();
        let Ok(line) = shape.get_dispatch("Line") else { return };
        let Some(rgb) = spec.line_rgb.filter(|_| spec.line_weight_pt > 0.0) else {
            let _ = line.put_prop("Visible", ComVariant::from_i32(0, ops));
            return;
        };
        let _ = line.put_prop("Visible", ComVariant::from_i32(-1, ops));
        let _ = line.put_prop("Weight", ComVariant::from_f32(spec.line_weight_pt as f32, ops));
        if let Ok(fc) = line.get_dispatch("ForeColor") {
            let _ = fc.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops));
        }
        if let Some(dash) = spec.dash_style {
            let _ = line.put_prop("DashStyle", ComVariant::from_i32(dash, ops));
        }
        if spec.arrow {
            let _ = line.put_prop("EndArrowheadStyle", ComVariant::from_i32(MSO_ARROWHEAD_TRIANGLE, ops));
        }
    }

    /// Text typed straight into the title, a value line or a bracket is kept: it becomes part of the chart.
    pub fn adopt_typed_text(&self, slide_id: u32, model: &mut SequenceChartModel, drawn: &[ShapeBaseline]) {
        let Ok(slide) = self.find_slide_by_id(slide_id) else { return };
        for part in drawn {
            let takes_text = matches!(part.role.as_str(), "chart_title" | "chart_axis_title")
                || decorations::decoration_of_shape(&part.cc_shape_id).is_some()
                || typed_row(model, &part.cc_shape_id).is_some();
            let (Some(was), true) = (&part.text, takes_text) else { continue };
            let live = self
                .find_shape_by_name(&slide, &part.cc_shape_id)
                .and_then(|s| s.get_dispatch("TextFrame").ok()?.get_dispatch("TextRange").ok()?.get_string("Text").ok());
            let Some(live) = live.filter(|live| live.replace('\r', "\n") != was.replace('\r', "\n")) else { continue };
            adopt_part_text(model, &part.cc_shape_id, &part.role, &live);
        }
    }

    /// A chart and its sheet, with what was typed on the slide.
    pub(crate) fn open_chart(&self, slide_id: u32, pkg: &SlideContainerPackage, element_id: &str) -> Result<(SequenceChartModel, Datasheet), HostError> {
        let Some(obj) = pkg.model.objects.iter().find(|o| o.element_id == element_id) else {
            return Err(HostError::Unsupported("This chart is not on the slide any more. Click the slide, then select the chart again.".into()));
        };
        let Some(mut model) = parse_model_from_obj(obj) else {
            return Err(HostError::Unsupported("This kind of chart is not known here. It was made with another version of ConsultingCraft and stays as it is.".into()));
        };
        let mut ds = sheet_in(pkg, obj)?;
        self.adopt_typed_text(slide_id, &mut model, &obj.linked_shapes);
        take_typed(&mut model, &mut ds);
        Ok((model, ds))
    }

    /// Every chart of a slide with its sheet, without those that are deleted or too big.
    pub(crate) fn charts_on(&self, slide_id: u32) -> Result<Vec<(SequenceChartModel, Datasheet)>, HostError> {
        let Some(pkg) = self.read_slide_package(slide_id)? else { return Ok(Vec::new()) };
        let there = self.charts_still_on(slide_id)?;
        readable_charts(&pkg).filter(|o| there.contains(&o.element_id)).map(|o| self.open_chart(slide_id, &pkg, &o.element_id)).collect()
    }

    /// Changes all charts of the deck that `change` says yes to.
    pub(crate) fn change_charts(&self, change: impl Fn(u32, &mut SequenceChartModel) -> bool) -> Result<(), HostError> {
        let mut left = None;
        for (slide_id, _) in self.slides()? {
            left = self.change_charts_on(slide_id, |model| change(slide_id, model))?.or(left);
        }
        left.map_or(Ok(()), Err)
    }

    /// The same on one slide. Gives back why a chart could not change: that is told at the end, as the others still can.
    pub(crate) fn change_charts_on(&self, slide_id: u32, change: impl Fn(&mut SequenceChartModel) -> bool) -> Result<Option<HostError>, HostError> {
        let mut left = None;
        let Some(mut pkg) = self.read_slide_package(slide_id)? else { return Ok(left) };
        let there = self.charts_still_on(slide_id)?;
        let charts: Vec<String> = pkg.model.objects.iter().filter(|o| o.kind == "sequence_chart" && there.contains(&o.element_id)).map(|o| o.element_id.clone()).collect();
        for id in charts {
            let (mut model, ds) = match self.open_chart(slide_id, &pkg, &id) {
                Ok(chart) => chart,
                Err(why) => {
                    // If this one was to change.
                    let model = pkg.model.objects.iter().find(|o| o.element_id == id).and_then(parse_model_from_obj);
                    if model.is_none_or(|mut model| change(&mut model)) {
                        let number = self.slides()?.iter().position(|slide| slide.0 == slide_id).map_or(0, |i| i + 1);
                        left = Some(HostError::Unsupported(format!("Slide {number}: {}", reason(&why))));
                    }
                    continue;
                }
            };
            model.decimal_comma = self.has_decimal_comma();
            if change(&mut model) {
                if let Err(why) = can_draw(model.look) {
                    left = Some(why);
                    continue;
                }
                self.redraw_chart(slide_id, &id, &mut model, &ds, &mut pkg)?;
            }
        }
        Ok(left)
    }

    /// The charts with a shape on the slide. A deleted one leaves its data behind, and drawing from that would bring it back.
    // lean: one the user put into a group counts as gone; a redraw cannot reach into the group either.
    fn charts_still_on(&self, slide_id: u32) -> Result<BTreeSet<String>, HostError> {
        let shapes = self.items(&self.find_slide_by_id(slide_id)?.get_dispatch("Shapes")?)?;
        Ok(shapes.iter().filter_map(|shape| self.tag_on(shape, TAG_ELEMENT_ID)).collect())
    }

    /// Draws the selected charts, slide parts and grids in another look. With none selected, or `is_for_all`, all of the
    /// deck and those still to come.
    pub(crate) fn set_look(&self, look: Look, is_for_all: bool) -> Result<(), HostError> {
        // In the slide sorter there is no selection, and the whole deck changes.
        let mut selected: BTreeSet<(u32, String)> = BTreeSet::new();
        let mut parts: BTreeSet<u32> = BTreeSet::new();
        let mut grids: BTreeSet<String> = BTreeSet::new();
        let mut figures: BTreeSet<u32> = BTreeSet::new();
        if let (false, Ok(snap)) = (is_for_all, self.selection_snapshot()) {
            let shapes = || snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id));
            parts.extend(shapes().filter(|s| crate::arrange::tag(s, crate::parts::TAG_PART).is_some()).map(|s| s.shape_id));
            figures = crate::figures::figures_of(&snap.shapes, &snap.selected_shape_ids);
            grids.extend(shapes().filter_map(crate::smart::cell).filter(|c| c.look.is_some()).map(|c| c.grid));
            let ids: BTreeSet<&str> = shapes().filter_map(|s| crate::arrange::tag(s, TAG_ELEMENT_ID)).collect();
            // By id alone: a selected chart that cannot be read must not count as nothing selected.
            let pkg = if ids.is_empty() { None } else { self.read_slide_package(snap.active_slide_id).ok().flatten() };
            let objects = pkg.iter().flat_map(|p| &p.model.objects).filter(|o| o.kind == "sequence_chart");
            selected.extend(objects.filter(|o| ids.contains(o.element_id.as_str())).map(|o| (snap.active_slide_id, o.element_id.clone())));
        }
        let only_selected = !selected.is_empty() || !parts.is_empty() || !grids.is_empty() || !figures.is_empty();
        let (changed, by_hand) = (Cell::new(0), Cell::new(0));
        // A chart that cannot change is told of at the end: the rest of the slides still does.
        let mut charts_done = Ok(());
        crate::own_themes::look_at_all_slides();
        self.edit_step(|| {
            if !only_selected {
                // First, as it is refused in a deck of a newer version.
                let was = self.deck_look();
                self.write_settings(&cc_ooxml::persistence::PresentationSettings { active_theme_id: look.id().into(), ..self.settings() })?;
                self.paint_deck(was, look)?;
            }
            charts_done = self.change_charts(|slide_id, model| {
                if only_selected && !selected.contains(&(slide_id, model.chart_id.clone())) {
                    return false;
                }
                let before = model.clone();
                model.change_look(look);
                model.ground_rgb = self.find_slide_by_id(slide_id).ok().and_then(|slide| self.ground_of(&slide, look));
                let is_new = *model != before;
                changed.set(changed.get() + usize::from(is_new));
                is_new
            });
            changed.set(changed.get() + self.restyle_parts(look, only_selected.then_some(&parts))?);
            changed.set(changed.get() + self.restyle_boxes(look, only_selected.then_some(&grids))?);
            let (redrawn, lost) = self.restyle_figures(Some(look), None, only_selected.then_some(&figures))?;
            changed.set(changed.get() + redrawn);
            by_hand.set(lost);
            if !only_selected {
                changed.set(changed.get() + self.restyle_sections(look)?);
                self.remix_tints()?;
            }
            Ok(())
        })?;
        crate::take_over::forget_looks();
        charts_done?;
        crate::note(&look_note(&look.style().name, "charts and slide parts", changed.get(), by_hand.get(), only_selected));
        Ok(())
    }

    pub fn recompile_chart_on_slide(
        &self,
        slide_id: u32,
        element_id: &str,
        model: &mut SequenceChartModel,
        ds: &Datasheet,
        pkg: &mut SlideContainerPackage,
    ) -> Result<(String, u32), HostError> {
        model.decimal_comma = self.has_decimal_comma();
        self.redraw_chart(slide_id, element_id, model, ds, pkg)
    }

    /// With the decimal symbol of the model: a job that switches the whole deck writes the setting last.
    fn redraw_chart(&self, slide_id: u32, element_id: &str, model: &mut SequenceChartModel, ds: &Datasheet, pkg: &mut SlideContainerPackage) -> Result<(String, u32), HostError> {
        let still = self.charts_still_on(slide_id);
        let is_there = |id: &str| still.as_ref().is_ok_and(|there| there.contains(id));
        let others = self.share_again(slide_id, element_id, model, ds, pkg, is_there);
        if others.is_empty() {
            return self.draw_chart(slide_id, element_id, model, ds, pkg);
        }
        self.with_undo_transaction("ConsultingCraft Update Chart", || {
            let drawn = self.draw_chart(slide_id, element_id, model, ds, pkg)?;
            for (id, mut other, ds) in others {
                self.draw_chart(slide_id, &id, &mut other, &ds, pkg)?;
            }
            Ok(drawn)
        })
    }

    /// One chart, without a look at those that share its scale.
    pub(crate) fn draw_chart(&self, slide_id: u32, element_id: &str, model: &mut SequenceChartModel, ds: &Datasheet, pkg: &mut SlideContainerPackage) -> Result<(String, u32), HostError> {
        can_draw(model.look)?;
        let slide = self.find_slide_by_id(slide_id)?;
        // Before anything is drawn: a sheet that cannot be saved would leave a chart that does not match its numbers.
        let mut sheet = ds.clone();
        sheet.title = element_id.to_string();
        let mut sheets = pkg.datasheet.clone();
        let stored = sheet.to_xlsx_sheet();
        // By what would be read back, so that no sheet is saved that cannot be opened again.
        let is_too_large = is_too_big(&stored);
        sheets.upsert_sheet(stored);
        if is_too_large || write_sheets(&sheets).is_err() {
            let limit = format!("It can have {MAX_ROWS} rows and {MAX_COLS} columns.");
            return Err(too_big(&format!("{limit} Make it smaller, or delete what lies far away from the table.")));
        }
        if let Some(held) = model.held_axis.as_mut().filter(|_| sheets == pkg.datasheet) {
            // The numbers stay and the chart changes: other texts need another room beside the last column.
            held.beside = None;
        }
        crate::sheet::unmark_title(model, ds);
        let data = extract_series_from_datasheet(ds);
        model.ground_rgb = model.look.and_then(|look| self.ground_of(&slide, look));
        if !model.tints.is_empty() {
            match self.deck_theme(&slide) {
                Ok(theme) => model.refresh_tints(&theme.colors),
                Err(err) => write_log_line(&format!("event=refresh_tints_err err=\"{err}\"")),
            }
        }
        let selected_ids = self.selected_shape_ids();
        let mut reselect: Option<String> = None;

        let (mode_used, frame_ppt_id, final_compiled, shape_ids) = self.with_undo_transaction("ConsultingCraft Update Chart", || -> Result<(String, u32, CompiledSequenceChart, Vec<u32>), HostError> {
            let (mut existing, order_before) = self.index_element_shapes(&slide, element_id);
            let mut keep_ids: BTreeSet<String> = BTreeSet::new();
            let is_redraw = !existing.is_empty();
            let selected = existing
                .iter()
                .find(|(_, (sh, _))| !selected_ids.is_empty() && sh.get_u32("Id").is_ok_and(|id| selected_ids.contains(&id)))
                .map(|(cc_id, _)| cc_id.clone());
            // From back to front, with `true` for the ones that were not there before.
            let mut parts: Vec<(u32, bool)> = Vec::new();
            let mut drawn: Vec<String> = Vec::new();
            let mut draw = |spec: &CompiledShape, existing: &mut BTreeMap<String, (ComDispatch, Option<String>)>| -> Result<ComDispatch, HostError> {
                let (shape, is_new) = self.upsert_compiled_shape(&slide, element_id, spec, model.font(), existing)?;
                parts.push((shape.get_u32("Id")?, is_new));
                drawn.push(spec.cc_shape_id.clone());
                if is_new && selected.as_ref() == Some(&spec.cc_shape_id) {
                    reselect = selected.clone();
                }
                keep_ids.insert(spec.cc_shape_id.clone());
                Ok(shape)
            };

            // 1. A card in the color of the slide behind geometry (provides crisp hit-test target).
            let frame_spec = CompiledShape {
                cc_shape_id: format!("{element_id}_frame"),
                role: "chart_frame".into(),
                bounds_pt: model.bounds_pt,
                fill_rgb: Some(model.ground()),
                line_rgb: (model.look.is_none() && !model.taken_over).then_some(0xE2E8F0),
                line_weight_pt: 0.75,
                ..Default::default()
            };
            let frame_sh = draw(&frame_spec, &mut existing)?;
            if model.taken_over {
                // Seen through, and not without a fill: PowerPoint lets a click on an empty shape go through that.
                frame_sh.get_dispatch("Fill")?.put_prop("Transparency", ComVariant::from_f32(1.0, self.app.ops()))?;
            }
            let frame_id = frame_sh.get_u32("Id").unwrap_or(0);

            // 2. Compile initial chart layout.
            let initial = compile_sequence_chart(model, &data, None);

            // 3. Try native <c:chart> in-place update; fall back cleanly on same slide if needed.
            let native_id = format!("{element_id}_native_chart");
            let had_native = existing.contains_key(&native_id);
            let native = if !NATIVE_CHARTS || model.needs_own_shapes() {
                None
            } else {
                self.try_upsert_native_chart_shape(&slide, element_id, &initial, &mut existing)
            };
            let (mode, compiled) = if let Some((_native_sh, actual_plot)) = &native {
                let aligned = compile_sequence_chart(model, &data, Some(*actual_plot));
                ("native_chart".to_string(), aligned)
            } else {
                for fb in initial.fallback_geometry_shapes.iter().flat_map(islands) {
                    draw(&fb, &mut existing)?;
                }
                ("drawingml_fallback".to_string(), initial)
            };

            // 4. Separate editable <p:sp> labels, ticks, titles, and leader lines.
            for ov in &compiled.overlay_shapes {
                draw(ov, &mut existing)?;
            }
            if let Some((shape, _)) = &native {
                keep_ids.insert(native_id.clone());
                drawn.insert(1, native_id);
                parts.insert(1, (shape.get_u32("Id")?, !had_native));
            }

            // 5. Remove stale shapes (e.g., leader lines removed on snap-back or flipped series).
            for (old_cc_id, (old_sh, _)) in existing {
                if !keep_ids.contains(&old_cc_id) {
                    let _ = old_sh.call_method("Delete", &[]);
                    if selected.as_ref() == Some(&old_cc_id) {
                        reselect = Some(frame_spec.cc_shape_id.clone());
                    }
                }
            }
            // A part can be new under its old name, and a shape that stays can have another role and belong higher up.
            if is_redraw && (parts.iter().any(|(_, is_new)| *is_new) || crate::arrange::is_restacked(&order_before, &drawn)) {
                self.order_parts(&slide, &parts)?;
            }

            let _ = self.set_tag(&frame_sh, TAG_CHART_MODE, &mode);
            // The chart may have come into the way of a connector.
            if self.active_slide().ok().and_then(|s| s.get_u32("SlideID").ok()) == Some(slide_id) {
                let _ = self.reroute();
            }
            Ok((mode, frame_id, compiled, parts.into_iter().map(|(id, _)| id).collect()))
        })?;

        if let Some(part) = reselect.and_then(|name| self.find_shape_by_name(&slide, &name)) {
            let _ = part.call_method("Select", &[]);
        }

        // A number that grew past a scale set by hand is told once, on the chart.
        let has_grown = final_compiled.scale_note().is_some()
            && !stored_chart(pkg, element_id).is_some_and(|(was, ds)| compile_sequence_chart(&was, &extract_series_from_datasheet(&ds), None).scale_note().is_some());

        // Update persisted model & baselines.
        let mut baselines: Vec<ShapeBaseline> = Vec::with_capacity(final_compiled.overlay_shapes.len() + 1);
        baselines.push(ShapeBaseline {
            cc_shape_id: format!("{element_id}_frame"),
            role: "chart_frame".into(),
            text: None,
            fill_rgb: Some(model.ground()),
            bounds_pt: model.bounds_pt,
            manual_overrides: Default::default(),
        });
        for ov in &final_compiled.overlay_shapes {
            baselines.push(ShapeBaseline {
                cc_shape_id: ov.cc_shape_id.clone(),
                role: ov.role.clone(),
                text: ov.text.clone(),
                fill_rgb: ov.fill_rgb,
                bounds_pt: ov.bounds_pt,
                manual_overrides: Default::default(),
            });
        }

        let cfg_val = serde_json::to_value(&*model)
            .map_err(|e| HostError::Internal(e.to_string()))?;
        if let Some(obj) = pkg.model.objects.iter_mut().find(|o| o.element_id == element_id) {
            obj.kind = "sequence_chart".into();
            obj.title = model.title.clone();
            obj.sheet_name = Some(element_id.to_string());
            obj.chart_config = Some(cfg_val);
            obj.linked_shapes = baselines;
            obj.shape_ids = shape_ids;
        } else {
            pkg.model.objects.push(TrackedObject {
                element_id: element_id.to_string(),
                kind: "sequence_chart".into(),
                title: model.title.clone(),
                sheet_name: Some(element_id.to_string()),
                chart_config: Some(cfg_val),
                linked_shapes: baselines,
                shape_ids,
            });
        }

        pkg.datasheet = sheets;
        pkg.meta.updated_at_ms = now_ms();
        self.write_slide_package(slide_id, pkg)?;
        if has_grown {
            self.leave_trace(slide_id, pkg, element_id, "Scale".into(), String::new(), Some(cc_charts::axes::GREW.into()));
        }

        write_log_line(&format!(
            "event=chart_compiled slide_id={slide_id} element_id={element_id} kind={:?} mode={mode_used} labels={}",
            model.kind,
            final_compiled.overlay_shapes.len()
        ));
        Ok((mode_used, frame_ppt_id))
    }

    pub fn insert_sequence_chart(&self, kind: SequenceChartKind) -> Result<(String, u32), HostError> {
        self.insert_chart_in(kind, None)
    }

    /// `place` is where a new slide wants its chart, and the heading it gets there.
    pub(crate) fn insert_chart_in(&self, kind: SequenceChartKind, place: Option<(RectPtBaseline, &str)>) -> Result<(String, u32), HostError> {
        self.insert_chart(kind, place, |_| starter_datasheet("", kind))
    }

    /// `start` makes the chart what it is and gives its numbers.
    pub(crate) fn insert_chart(&self, kind: SequenceChartKind, place: Option<(RectPtBaseline, &str)>, start: impl FnOnce(&mut SequenceChartModel) -> Datasheet) -> Result<(String, u32), HostError> {
        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID").unwrap_or(0);

        let (mut pkg, element_id) = self.room_for_chart(&slide, slide_id, &[])?;
        let chart_count = pkg.model.objects.iter().filter(|o| o.kind == "sequence_chart").count();
        let bounds = place.map_or_else(|| chart_bounds_for_slot(kind, chart_count), |(at, _)| at);
        let mut model = SequenceChartModel::new(&element_id, kind, bounds);
        model.start_in(self.deck_look());
        if let Some((_, heading)) = place {
            model.title = heading.into();
        }
        let ds = start(&mut model);

        // Ensure Part 1 & Part 2 exist on the presentation/master.
        let _ = self.write_settings(&self.settings());
        let _ = self.ensure_style_container();

        let (mode, frame_id) =
            self.recompile_chart_on_slide(slide_id, &element_id, &mut model, &ds, &mut pkg)?;

        // Not on a new slide, see `insert_layout`.
        if let Some(frame_sh) = place.is_none().then(|| self.find_shape_by_id(&slide, frame_id).ok()).flatten() {
            let _ = frame_sh.call_method("Select", &[]);
        }
        write_log_line(&format!(
            "event=chart_inserted slide_id={slide_id} element_id={element_id} kind={:?} mode={mode} frame_shape_id={frame_id}",
            kind
        ));
        steps::done(steps::CHART);
        Ok((element_id, frame_id))
    }

    /// What the slide keeps, new if it keeps nothing yet, and a chart id that is free on it.
    fn room_for_chart(&self, slide: &ComDispatch, slide_id: u32, also_taken: &[String]) -> Result<(SlideContainerPackage, String), HostError> {
        let pkg = self.read_slide_package(slide_id)?.unwrap_or_else(|| {
            let mut sheet = Datasheet::new("Sheet1", 6, 4);
            SlideContainerPackage {
                model: SlideModel { format_version: FORMAT_VERSION, container_id: format!("slide_{slide_id}"), objects: Vec::new() },
                datasheet: XlsxWorkbook::single_sheet(sheet.to_xlsx_sheet()),
                meta: SlideContainerMeta { updated_at_ms: now_ms(), ..SlideContainerMeta::default() },
            }
        });
        // Drawings that lost their data are still on the slide; a chart with their number would be drawn over them.
        let mut taken: Vec<String> = pkg.model.objects.iter().map(|o| o.element_id.clone()).chain(also_taken.iter().cloned()).collect();
        taken.extend(self.items(&slide.get_dispatch("Shapes")?)?.iter().filter_map(|s| self.tag_on(s, TAG_ELEMENT_ID)));
        Ok((pkg, new_chart_id(taken)))
    }

    /// Draws a chart that brings its numbers and colors along, under an id that is none of `taken`. Gives back the id
    /// and that of its frame, and leaves nothing behind when it cannot be drawn.
    pub(crate) fn draw_converted(&self, slide_id: u32, model: &mut SequenceChartModel, ds: &Datasheet, taken: &[String]) -> Result<(String, u32), HostError> {
        model.start_in(self.deck_look());
        self.draw_under_new_id(slide_id, model, ds, taken)
    }

    /// The same for a chart that keeps its look.
    pub(crate) fn draw_under_new_id(&self, slide_id: u32, model: &mut SequenceChartModel, ds: &Datasheet, taken: &[String]) -> Result<(String, u32), HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        let (mut pkg, element_id) = self.room_for_chart(&slide, slide_id, taken)?;
        let was = std::mem::replace(&mut model.chart_id, element_id.clone());
        model.manual_label_offsets = std::mem::take(&mut model.manual_label_offsets)
            .into_iter()
            .map(|(id, offset)| (id.strip_prefix(&was).map(|part| format!("{element_id}{part}")).unwrap_or(id), offset))
            .collect();
        let _ = self.write_settings(&self.settings());
        let _ = self.ensure_style_container();
        match self.recompile_chart_on_slide(slide_id, &element_id, model, ds, &mut pkg) {
            Ok((_, frame_id)) => Ok((element_id, frame_id)),
            Err(err) => {
                for (shape, _) in self.index_element_shapes(&slide, &element_id).0.into_values() {
                    let _ = shape.call_method("Delete", &[]);
                }
                Err(err)
            }
        }
    }

    pub fn handle_chart_shape_op(&self, op: &ShapeOp) -> Result<Option<Vec<ShapeHandle>>, HostError> {
        self.finish_taking_over();
        match op {
            ShapeOp::SelectCharts { shape_ids, is_whole } => return self.select_charts(shape_ids, *is_whole).map(|_| Some(Vec::new())),
            ShapeOp::DeleteCharts { shape_ids } => return self.delete_charts(shape_ids).map(|_| Some(Vec::new())),
            ShapeOp::CopyChart { element_id, bounds_pt } => return self.copy_chart(element_id, *bounds_pt).map(|_| Some(Vec::new())),
            _ => {}
        }
        type Change<'a> = Box<dyn FnOnce(&mut SequenceChartModel, &mut Datasheet) + 'a>;
        let new_row = &Cell::new(None);
        let map_of = |m: &SequenceChartModel, ds: &Datasheet| compile_sequence_chart(m, &extract_series_from_datasheet(ds), None).map;
        let is_plan = |m: &SequenceChartModel| m.kind == SequenceChartKind::Gantt;
        let (element_id, mutator): (&str, Change) = match op {
            ShapeOp::MoveChartLabel {
                element_id,
                cc_shape_id,
                dx_pt,
                dy_pt,
            } => {
                let sid = cc_shape_id.clone();
                let (dx, dy) = (*dx_pt, *dy_pt);
                (
                    element_id.as_str(),
                    Box::new(move |m, _| {
                        if let Some(off) = (ManualLabelOffset { dx_pt: dx, dy_pt: dy }).normalized() {
                            m.manual_label_offsets.insert(sid, off);
                        } else {
                            m.manual_label_offsets.remove(&sid);
                        }
                    }),
                )
            }
            ShapeOp::ResizeChartBounds {
                element_id,
                bounds_pt,
            } => {
                let nb = *bounds_pt;
                (
                    element_id.as_str(),
                    Box::new(move |m, _| {
                        m.bounds_pt = RectPtBaseline {
                            left: nb.left,
                            top: nb.top,
                            width: nb.width.max(160.0),
                            height: nb.height.max(140.0),
                        };
                    }),
                )
            }
            ShapeOp::UpdateChartStyle {
                element_id,
                series_idx,
                fill_rgb,
                slot,
                pct,
                number_format,
                decimals,
                label_content,
                gap_width_pct,
                font_name,
                flip,
                reverse_series,
                upside_down,
                mekko_absolute,
                other_pct,
            } => {
                let (turned, absolute, other) = (*upside_down, *mekko_absolute, *other_pct);
                let tint = match (*slot, *pct) {
                    (Some(slot), Some(pct)) => {
                        crate::tints::check(Some(slot).filter(|slot| *slot != OWN), pct)?;
                        Some((Tint { slot, pct }, self.deck_theme(&self.active_slide()?)?.colors))
                    }
                    _ => None,
                };
                let (s_idx, fill, nfmt, dec, lcnt, gap, font, do_flip, do_rev) = (
                    *series_idx,
                    *fill_rgb,
                    number_format.clone(),
                    *decimals,
                    label_content.clone(),
                    *gap_width_pct,
                    font_name.clone(),
                    *flip,
                    *reverse_series,
                );
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| {
                        if let (Some(idx), Some(rgb)) = (s_idx, fill) {
                            m.set_part_color(idx, rgb);
                        }
                        if let (Some(idx), Some((tint, colors))) = (s_idx, &tint) {
                            m.set_tint(idx, *tint, colors);
                        }
                        if let Some(turned) = turned {
                            m.upside_down = turned;
                        }
                        if let Some(absolute) = absolute.filter(|_| m.kind.is_mekko()) {
                            m.kind = if absolute { SequenceChartKind::MekkoAbsolute } else { SequenceChartKind::Mekko };
                        }
                        if let Some(pct) = other {
                            m.other_threshold_pct = pct.min(50);
                            m.drop_lost_highlight(&extract_series_from_datasheet(ds));
                        }
                        if let Some(nf) = nfmt {
                            m.number_format = match nf.as_str() {
                                "percent" => NumberFormatKind::Percent,
                                "currency" => NumberFormatKind::Currency,
                                _ => NumberFormatKind::Number,
                            };
                        }
                        if let Some(d) = dec {
                            m.decimals = d.min(3);
                        }
                        if let Some(lc) = lcnt {
                            m.label_content = match lc.as_str() {
                                "percent" => LabelContentMode::Percent,
                                "both" => LabelContentMode::Both,
                                "series_name" => LabelContentMode::SeriesName,
                                "none" => LabelContentMode::None,
                                _ => LabelContentMode::Value,
                            };
                        }
                        if let Some(g) = gap {
                            m.gap_width_pct = g.clamp(15, 250);
                        }
                        if let Some(f) = font {
                            m.font_name = f;
                        }
                        if do_flip == Some(true) {
                            m.kind = m.kind.flip();
                            m.flipped = !m.flipped;
                            cc_charts::legend::settle(m, &extract_series_from_datasheet(ds));
                        }
                        if do_rev == Some(true) {
                            if m.series_order.is_empty() {
                                // Filled below if needed during recompile once series count is known.
                                m.series_order.push(usize::MAX);
                            } else {
                                m.series_order.reverse();
                            }
                        }
                    }),
                )
            }
            ShapeOp::AddDecoration { element_id, kind, series_idx } => {
                let (kind, series) = (kind.clone(), *series_idx);
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| {
                        if is_plan(m) {
                            gantt::add(m, ds, &kind, series);
                        } else {
                            decorations::add(m, &map_of(m, ds), &kind, series);
                        }
                    }),
                )
            }
            ShapeOp::RemoveDecoration { element_id, deco_id } => {
                let id = *deco_id;
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| {
                        if is_plan(m) {
                            gantt::remove(m, ds, id);
                        }
                        m.decorations.retain(|d| d.id != id);
                    }),
                )
            }
            ShapeOp::UpdateDecoration { element_id, deco_id, unit, style } => {
                let (id, style) = (*deco_id, style.clone());
                let unit = unit.as_deref().and_then(|u| serde_json::from_value::<DiffUnit>(u.into()).ok());
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| match &style {
                        Some(kind) if is_plan(m) => gantt::set_type(m, ds, id, kind),
                        _ => decorations::set_style(m, id, unit, style.as_deref()),
                    }),
                )
            }
            ShapeOp::DragDecoration { element_id, deco_id, handle, x_pt, y_pt } => {
                let (id, handle, x, y) = (*deco_id, handle.clone(), *x_pt, *y_pt);
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| {
                        // Decorations count from 1; 0 is the chart itself.
                        if is_plan(m) {
                            new_row.set(gantt::drag(m, ds, id, &handle, x, y));
                        } else if id == 0 && m.kind.is_xy() {
                            scatter::drag(m, &extract_series_from_datasheet(ds), &handle, x, y);
                        } else if id == 0 {
                            pie::drag(m, &extract_series_from_datasheet(ds), &handle, x, y);
                        } else {
                            decorations::drag(m, &map_of(m, ds), id, &handle, x, y);
                        }
                    }),
                )
            }
            ShapeOp::SetChartOption { element_id, id, choice } => {
                let (id, choice) = (id.clone(), *choice);
                (
                    element_id.as_str(),
                    Box::new(move |m, ds| {
                        if is_plan(m) && id == "range" {
                            gantt::keep_range(m, ds);
                        }
                        if m.kind == SequenceChartKind::Map {
                            crate::maps::set_option(m, &id, choice);
                        } else {
                            m.set_option(&id, choice);
                        }
                    }),
                )
            }
            ShapeOp::MovePlanItem { element_id, first_day, row, start, end, lane } => {
                return self.move_plan_item(element_id, first_day, *row, (*start, *end), *lane).map(|_| Some(Vec::new()));
            }
            ShapeOp::Axis { element_id, axis, edit } => return self.change_axis(element_id, axis, edit).map(|_| Some(Vec::new())),
            ShapeOp::Legend { element_id, edit } => return self.change_legend(element_id, edit).map(|_| Some(Vec::new())),
            _ => return Ok(None),
        };

        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID").unwrap_or(0);
        let Some(mut pkg) = self.read_slide_package(slide_id)? else {
            return Err(HostError::Unsupported(DATA_GONE.into()));
        };
        let (mut model, mut ds) = self.open_chart(slide_id, &pkg, element_id)?;
        mutator(&mut model, &mut ds);
        if model.series_order == vec![usize::MAX] {
            model.series_order = (0..extract_series_from_datasheet(&ds).series.len()).rev().collect();
        }
        let (_mode, frame_id) =
            self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, &mut pkg)?;
        let added = match op {
            ShapeOp::AddDecoration { .. } if is_plan(&model) => Some(gantt::last_row(&ds)),
            ShapeOp::DragDecoration { .. } => new_row.get(),
            ShapeOp::AddDecoration { .. } => model.decorations.last().map(|d| d.id),
            _ => None,
        };
        if let Some(added) = added {
            self.select_decoration(&slide, element_id, added);
        }
        Ok(Some(vec![ShapeHandle {
            shape_id: frame_id,
            name: element_id.to_string(),
        }]))
    }

    /// One that was not there before is selected at once, so its handles and choices are there.
    pub(crate) fn select_decoration(&self, slide: &ComDispatch, element_id: &str, id: u32) {
        let part = |suffix: &str| self.find_shape_by_name(slide, &format!("{element_id}_deco_{id}_{suffix}"));
        if let Some(shape) = part("txt").or_else(|| part("axis_gap")).or_else(|| part("item")) {
            let _ = shape.call_method("Select", &[]);
        }
    }

    /// Asks PowerPoint's ribbon a yes-or-no question about one of its own buttons: `GetEnabledMso` or `GetPressedMso`.
    pub(crate) fn ribbon_says(&self, question: &str, button: &str) -> bool {
        let ask = || self.app.get_dispatch("CommandBars")?.call_method(question, &[ComVariant::from_str(button, self.app.ops())]);
        ask().ok().and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// The font of every stretch of text in a shape on the active slide that looks the same.
    fn word_fonts(&self, shape_id: u32) -> Result<Vec<String>, HostError> {
        let shape = self.find_shape_by_id(&self.active_slide()?, shape_id)?;
        let text = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        self.runs(&text)?.iter().map(|run| run.get_dispatch("Font")?.get_string("Name")).collect()
    }

    /// The stretches of a text that look the same.
    pub(crate) fn runs(&self, text: &ComDispatch) -> Result<Vec<ComDispatch>, HostError> {
        let run = |args: &[ComVariant]| {
            text.call_method("Runs", args)?.into_dispatch().ok_or_else(|| HostError::Internal("no text run".into()))
        };
        let count = run(&[])?.get_i32("Count")?;
        (1..=count).map(|i| run(&[ComVariant::from_i32(i, self.app.ops())])).collect()
    }

    /// Gives the whole chart the font that was just picked for one of its parts in PowerPoint's own font box.
    // lean: only the chart of the first selected shape; extend when people restyle several charts at once.
    pub fn adopt_ribbon_font(&self, snap: &SelectionSnapshot, chart: Option<&ChartContextPayload>) {
        let part = snap.selected_shape_ids.first().and_then(|id| snap.shapes.iter().find(|s| s.shape_id == *id));
        let now = chart.zip(part).and_then(|(chart, part)| {
            Some(SeenFont {
                part: (snap.active_slide_id, part.shape_id),
                part_font: part_font(part.font_name.as_deref(), &chart.font_name, || {
                    if part.has_text { self.word_fonts(part.shape_id).unwrap_or_default() } else { Vec::new() }
                })?,
                chart_font: chart.font_name.clone(),
                own_font: chart.part_font.clone(),
                shapes: snap.shapes.clone(),
            })
        });
        let before = SEEN_FONT.with(|cell| cell.replace(now.clone()));
        let (Some(now), Some(before), Some(chart)) = (now, before, chart) else { return };
        if now.picked_since(&before) {
            let op = ShapeOp::UpdateChartStyle {
                element_id: chart.element_id.clone(),
                series_idx: None,
                fill_rgb: None,
                slot: None,
                pct: None,
                number_format: None,
                decimals: None,
                label_content: None,
                gap_width_pct: None,
                font_name: Some(now.part_font),
                flip: None,
                reverse_series: None,
                upside_down: None,
                mekko_absolute: None,
                other_pct: None,
            };
            let charts = vec![chart.element_id.clone()];
            if let Err(err) = self.take_over(snap, Some(before.shapes), charts, move |host| host.handle_chart_shape_op(&op).map(|_| ())) {
                write_log_line(&format!("event=adopt_ribbon_font_err err=\"{err}\""));
            }
        }
    }

    /// Redraws a chart as soon as its title, a value line or a bracket was typed over, so a line stands at the number it shows.
    pub fn follow_typed_text(&self, snap: &SelectionSnapshot, edits: &[ExternalEdit]) -> Result<(), HostError> {
        // A number of an axis is no text to type in, and a title nobody wrote does not stay.
        self.leave_label(snap)?;
        self.drop_untouched_titles(snap)?;
        let mut charts = Vec::new();
        if edits.iter().any(|e| matches!(e.kind, ExternalEditKind::TextChanged { .. })) {
            let pkg = self.read_slide_package(snap.active_slide_id)?;
            let objects = pkg.map(|p| p.model.objects).unwrap_or_default();
            charts = objects.iter().filter_map(|o| with_typed_text(&parse_model_from_obj(o)?, edits)).collect();
        }
        let Some(before) = TYPING.with_borrow_mut(|typing| typing.is_over(snap, &charts)) else { return Ok(()) };
        let charts: Vec<String> = charts.into_iter().map(|c| c.chart_id).collect();
        let texts = edits.iter().filter(|e| charts.contains(&e.element_id)).filter_map(|e| match &e.kind {
            ExternalEditKind::TextChanged { live: Some(live), .. } => Some((e.ppt_shape_id?, live.clone())),
            _ => None,
        });
        let texts: Vec<(u32, String)> = texts.collect();
        self.take_over(snap, before, charts.clone(), move |host| {
            host.with_undo_transaction("ConsultingCraft Text", || {
                let slide = host.active_slide()?;
                for (id, text) in &texts {
                    host.set_shape_text(&host.find_shape_by_id(&slide, *id)?, text)?;
                }
                for element_id in charts {
                    // Changes nothing itself: every redraw takes over what is written on the slide.
                    host.handle_chart_shape_op(&ShapeOp::UpdateDecoration { element_id, deco_id: 0, unit: None, style: None })?;
                }
                Ok(())
            })
        })
    }

    /// Adds an arrow, line, bracket or break to the selected chart.
    pub fn decorate_selection(&self, kind: &str) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let Some(chart) = self.chart_context_for_selection(&snap) else { return Err(no_chart(&snap, "Click the chart you want to add this to.")) };
        if !chart.can_add.contains(&kind) {
            return Err(hint("This does not fit the selected chart."));
        }
        let op = ShapeOp::AddDecoration { element_id: chart.element_id, kind: kind.into(), series_idx: chart.selected_series_idx };
        self.handle_chart_shape_op(&op).map(|_| ())
    }

    /// Highlights the series of the selected part of a chart, clicked again its column, and then nothing.
    pub(crate) fn highlight_selection(&self) -> Result<(), HostError> {
        const CLICK_A_PART: &str = "Click a column, a slice or a line in the chart first.";
        self.finish_taking_over();
        let snap = self.selection_snapshot()?;
        let selected: Vec<&ShapeSnapshot> = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id)).collect();
        let Some(id) = selected.iter().find_map(|s| crate::arrange::tag(s, TAG_ELEMENT_ID)) else { return Err(no_chart(&snap, CLICK_A_PART)) };
        // Only this slide is read, so a click stays quick and a damaged chart elsewhere is in nobody's way.
        let slide_id = snap.active_slide_id;
        let Some(mut pkg) = self.read_slide_package(slide_id)? else { return Err(HostError::Unsupported(DATA_GONE.into())) };
        if pkg.model.objects.iter().any(|o| o.element_id == id && o.kind != "sequence_chart") {
            return Err(hint(CLICK_A_PART));
        }
        let (mut model, ds) = self.open_chart(slide_id, &pkg, id)?;
        // Several shapes are the whole chart, not a part of it.
        let part = match selected[..] {
            [one] => Some(one),
            _ => None,
        };
        let shape_id = part.and_then(|s| crate::arrange::tag(s, TAG_SHAPE_ID)).unwrap_or_default();
        let series = part.and_then(|s| crate::arrange::tag(s, TAG_SERIES_IDX)).and_then(|v| v.parse().ok());
        // The series of the part clicked last, to tell a second click on it from a click on another one.
        let before = LAST_HIGHLIGHT_CLICK.replace(Some((slide_id, id.to_string(), series)));
        let before = before.filter(|b| b.0 == slide_id && b.1 == id).and_then(|b| b.2);
        let (next, said) = cc_charts::highlight::click(&model, &extract_series_from_datasheet(&ds), shape_id, series, before).map_err(hint)?;
        model.highlight = next;
        self.edit_step(|| self.recompile_chart_on_slide(slide_id, id, &mut model, &ds, &mut pkg).map(|_| ()))?;
        // The fonts of the selected part changed by this, not by hand.
        crate::take_over::forget_looks();
        crate::note(&said);
        Ok(())
    }

    pub fn chart_bounds_on_slide(&self, slide_id: u32) -> Result<Vec<(String, RectPt)>, HostError> {
        let Some(pkg) = self.read_slide_package(slide_id)? else {
            return Ok(Vec::new());
        };
        Ok(pkg
            .model
            .objects
            .iter()
            .filter_map(|o| Some((o.element_id.clone(), rect_baseline_to_pt(parse_model_from_obj(o)?.bounds_pt))))
            .collect())
    }

    pub fn chart_context_for_selection(
        &self,
        snap: &SelectionSnapshot,
    ) -> Option<ChartContextPayload> {
        let slide_id = snap.active_slide_id;
        let selected_shape = snap
            .selected_shape_ids
            .first()
            .and_then(|id| snap.shapes.iter().find(|s| s.shape_id == *id))?;
        let element_id = selected_shape
            .tags
            .iter()
            .find(|(k, _)| k == TAG_ELEMENT_ID)?
            .1
            .clone();
        let pkg = self.read_slide_package(slide_id).ok()??;
        let mut context = Self::context_in(&pkg, snap, selected_shape, element_id)?;
        context.trace = self.trace_of(&pkg, slide_id, &context.element_id);
        Some(context)
    }

    pub(crate) fn context_in(pkg: &SlideContainerPackage, snap: &SelectionSnapshot, selected_shape: &ShapeSnapshot, element_id: String) -> Option<ChartContextPayload> {
        let obj = pkg.model.objects.iter().find(|o| o.element_id == element_id)?;
        if obj.kind != "sequence_chart" {
            return None;
        }
        let model = parse_model_from_obj(obj)?;
        let ds = sheet_in(pkg, obj).ok()?;
        let data = extract_series_from_datasheet(&ds);
        let compiled = compile_sequence_chart(&model, &data, None);

        let selected_cc_id = selected_shape
            .tags
            .iter()
            .find(|(k, _)| k == TAG_SHAPE_ID)
            .map(|(_, v)| v.clone());
        let selected_role = selected_shape
            .tags
            .iter()
            .find(|(k, _)| k == TAG_SHAPE_ROLE)
            .map(|(_, v)| v.as_str());
        // A legend comes before the series: a name in it has the number of one, and is not one.
        let legend = crate::axis::legend_context(&model, &data, &compiled, snap, selected_cc_id.as_deref());
        let selected_series_idx = selected_shape
            .tags
            .iter()
            .find(|(k, _)| k == TAG_SERIES_IDX)
            .and_then(|(_, v)| v.parse::<usize>().ok())
            .filter(|_| legend.is_none());
        let selected_deco = selected_cc_id.as_deref().and_then(decorations::decoration_of_shape);
        let plan_item = selected_deco.filter(|_| model.kind == SequenceChartKind::Gantt).and_then(|id| {
            let style = Some(gantt::type_of(&data, id)?);
            Some(DecorationContext { id, kind: "gantt", unit: None, style, styles: &gantt::TYPES })
        });
        let decoration = selected_deco
            .and_then(|id| model.decorations.iter().find(|d| d.id == id))
            .map(|d| {
                let (kind, unit, style, styles) = decorations::describe(d);
                DecorationContext { id: d.id, kind, unit, style, styles }
            })
            .or(plan_item);
        let part_font = font_given(&compiled, crate::arrange::tag(selected_shape, TAG_SHAPE_ID), model.font());
        let pull = crate::pull::offered(&model, &ds, &data, &compiled, snap, &element_id);
        let can_move = model.kind == SequenceChartKind::Gantt && snap.selected_shape_ids.len() == 1;
        let plan = selected_deco.filter(|_| can_move).and_then(|id| gantt::plan_item(&model, &data, id));
        let axis = crate::axis::axis_context(&model, &compiled, snap, selected_cc_id.as_deref());
        let brought_back = crate::axis::can_add(&model, &data, &compiled);
        let ribbon_axes = crate::axis::ribbon_bits(&model, &data, &compiled);
        let series_colors = series_colors(&model, &compiled);
        let mut handles = compiled.handles;
        handles.retain(|h| is_handle_shown(h, decoration.as_ref().map(|d| d.id), selected_series_idx));
        let selected_label_shape_id = if matches!(selected_role, Some("chart_seg_label" | "chart_series_label")) {
            selected_cc_id
        } else {
            None
        };
        let selected_series_fill_rgb = selected_series_idx.map(|i| model.part_color(i));
        // A bar of a plan has the color of its type until one is picked, a country that of its number, and a curve one that suits the others.
        let is_drawn_apart = matches!(model.kind, SequenceChartKind::Gantt | SequenceChartKind::Map) || model.kind.is_clinical();
        let part_rgb = selected_series_idx.map(|i| {
            let drawn = compiled.fallback_geometry_shapes.iter().find(|s| is_drawn_apart && s.series_idx == Some(i));
            drawn.and_then(|s| s.fill_rgb.or(s.line_rgb)).unwrap_or_else(|| model.part_color(i))
        });
        // lean: a milestone, a bracket, a band and a curve get a tint once a color of the deck is picked for them; tell
        // the model how they are drawn if somebody misses it before.
        let own_rgb = selected_series_idx.filter(|_| !is_drawn_apart).map(|i| model.own_color(i));

        let mut label_anchors = Vec::new();
        for ov in &compiled.overlay_shapes {
            if !matches!(ov.role.as_str(), "chart_seg_label" | "chart_series_label") {
                continue;
            }
            let Some((ax, ay)) = ov.anchor_pt else {
                continue;
            };
            let live_sh = snap.shapes.iter().find(|s| {
                s.tags
                    .iter()
                    .any(|(k, v)| k == TAG_SHAPE_ID && v == &ov.cc_shape_id)
            });
            let ppt_id = live_sh.map(|s| s.shape_id).unwrap_or(0);
            let live_bounds = live_sh
                .map(|s| s.bounds_pt)
                .unwrap_or_else(|| rect_baseline_to_pt(ov.bounds_pt));
            let off = model
                .manual_label_offsets
                .get(&ov.cc_shape_id)
                .copied()
                .unwrap_or_default();
            label_anchors.push(ChartLabelAnchor {
                cc_shape_id: ov.cc_shape_id.clone(),
                ppt_shape_id: ppt_id,
                role: ov.role.clone(),
                series_idx: ov.series_idx,
                anchor_x_pt: ax,
                anchor_y_pt: ay,
                offset_dx_pt: off.dx_pt,
                offset_dy_pt: off.dy_pt,
                bounds_pt: live_bounds,
            });
        }

        let kind_str = serde_json::to_value(model.kind)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let nfmt_str = serde_json::to_value(model.number_format)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "number".into());
        let lcnt_str = serde_json::to_value(model.label_content)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "value".into());

        let is_plan = model.kind == SequenceChartKind::Gantt;
        let mut can_add = if is_plan { gantt::ADD_KINDS.to_vec() } else { decorations::can_add(&model, &compiled.map) };
        can_add.extend(brought_back);
        let upside_down = model.can_turn_over().then_some(model.upside_down);
        let (options, map_faces) = if model.kind == SequenceChartKind::Map { (crate::maps::options(&model), Some(cached_map_faces(&model))) } else { (model.options(), None) };
        let sheet = pkg.datasheet.sheet_by_name(obj.sheet_name.as_deref().unwrap_or(&element_id)).cloned();
        Some(ChartContextPayload {
            element_id,
            kind: kind_str,
            title: model.title.clone(),
            bounds_pt: rect_baseline_to_pt(model.bounds_pt),
            number_format: nfmt_str,
            decimals: model.decimals,
            label_content: lcnt_str,
            gap_width_pct: model.has_gap().then_some(model.gap_pct()),
            font_name: model.font().into(),
            part_font,
            is_flippable: model.kind.flip() != model.kind,
            selected_label_shape_id,
            selected_series_idx,
            selected_series_fill_rgb,
            part_rgb,
            own_rgb,
            tint: selected_series_idx.and_then(|i| model.tints.get(&i).copied()),
            looks_like: selected_series_idx.and_then(|i| model.looks_like(&data, i)),
            ground_rgb: model.ground(),
            series_colors,
            label_anchors,
            decoration,
            handles,
            can_add,
            upside_down,
            mekko: (model.kind.is_mekko() || model.kind.is_pie()).then_some(MekkoContext {
                absolute: model.kind.is_mekko().then_some(model.kind == SequenceChartKind::MekkoAbsolute),
                other_pct: model.other_threshold_pct,
            }),
            options,
            map_faces,
            has_numbers: !is_plan && !model.kind.is_clinical(),
            can_reorder: !is_plan && !model.kind.is_xy() && !model.kind.is_clinical() && model.kind != SequenceChartKind::Map,
            pull,
            axis,
            legend,
            plan,
            trace: None,
            sheet,
            is_example: crate::sheet::is_example(&model, &ds),
            ribbon_axes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_charts::decorations::DecorationKind;

    #[test]
    fn a_chart_in_a_theme_that_is_not_here_is_left_alone_and_the_user_hears_why() {
        assert_eq!([None, Some(Look::HOUSE)].map(can_draw), [Ok(()), Ok(())]);
        let Err(HostError::Hint(why)) = can_draw(Some(Look::from_id("colleague_0000000f"))) else { panic!("it would turn into House without a word") };
        assert!(why.contains("stays as it is") && why.contains("Theme menu"), "{why}");
    }

    #[test]
    fn a_deleted_chart_is_neither_counted_nor_brought_back() {
        use crate::art::tests::{fake_host, fake_says, with_fake};
        use crate::sheet::tests::{chart, package, ID};
        use cc_ooxml::{SHAPE_SLIDE_CONTAINER, TAG_PAYLOAD_CHUNKS};
        const NUMBERS: &[(&str, i32)] = &[("Count", 2), ("SlideID", 256), ("Id", 2), ("ViewType", 9), ("RGB", 0), ("FirstSlideNumber", 1)];
        let data = package(&chart(SequenceChartKind::StackedColumn), &crate::pull::tests::sales()).encode_cfb().unwrap();
        let data: &'static str = cc_ooxml::persistence::encode_payload_chunks(&data, usize::MAX).pop().unwrap().1.leak();
        // On a slide with the data of one chart, with and without a shape of it: the charts counted for a question, and the
        // shapes a new style draws.
        let found = |is_there: bool| {
            let mut texts = vec![("Name", SHAPE_SLIDE_CONTAINER), ("Name#1", TAG_PAYLOAD_CHUNKS), ("Value#1", "1"), ("Name#2", "CC_PAYLOAD_0"), ("Value#2", data), ("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Run Macro")];
            texts.extend(is_there.then_some((TAG_ELEMENT_ID, ID)));
            let texts = texts.leak();
            let (calls, counted) = with_fake(None, NUMBERS, |app| {
                fake_says(NUMBERS, texts);
                let host = fake_host(app);
                let counted = host.charts_on(256).unwrap().len();
                host.set_look(Look::HOUSE, true).unwrap();
                counted
            });
            (counted, calls.iter().filter(|call| call.0.starts_with("Add") && call.0 != "Add").count())
        };
        let (counted, drawn) = found(true);
        assert!(counted == 1 && drawn > 0, "the data is read and the chart drawn");
        assert_eq!(found(false), (0, 0));
    }

    #[test]
    fn a_converted_chart_hides_nothing_that_stands_under_it() {
        use crate::art::tests::{fake_host, with_fake};
        use crate::sheet::tests::{chart, ID};
        const NUMBERS: &[(&str, i32)] = &[("Count", 0), ("SlideID", 256), ("Id", 2), ("ViewType", 9), ("RGB", 0)];
        let cleared = |taken_over: bool| {
            let mut model = chart(SequenceChartKind::StackedColumn);
            model.taken_over = taken_over;
            let (calls, drawn) = with_fake(None, NUMBERS, |app| fake_host(app).draw_converted(256, &mut model, &crate::pull::tests::sales(), &[ID.to_string()]).is_ok());
            assert!(drawn);
            calls.iter().filter(|call| call.0 == "Transparency=").map(|call| call.1.clone()).collect::<Vec<_>>()
        };
        assert_eq!(cleared(true), [[1.0]]);
        assert_eq!(cleared(false), [[0.0; 1]; 0]);
    }

    #[test]
    fn a_stored_sheet_is_no_larger_than_a_file_import() {
        // A deck of somebody else can hold any sheet, and every row and value of it is a shape to draw.
        let open = |row, col| {
            let mut sheet = XlsxSheet::new("c");
            sheet.set(row, col, cc_ooxml::xlsx::XlsxCell::number(1.0));
            let mut slide = crate::sheet::tests::package(&crate::sheet::tests::chart(SequenceChartKind::Line), &Datasheet::new("", 1, 1));
            sheet.name = crate::sheet::tests::ID.into();
            slide.datasheet = XlsxWorkbook::single_sheet(sheet);
            sheet_in(&slide, &slide.model.objects[0]).is_ok()
        };
        assert!(open(499, 99), "500 rows and 100 columns");
        for (row, col) in [(500, 0), (0, 100), (2000, 2)] {
            assert!(!open(row, col), "a value in row {row}, column {col}");
        }
    }

    #[test]
    fn a_chart_with_a_sheet_too_big_is_in_nobodys_way() {
        let chart = |id: &str| TrackedObject {
            element_id: id.into(),
            kind: "sequence_chart".into(),
            title: String::new(),
            sheet_name: Some(id.into()),
            chart_config: None,
            linked_shapes: Vec::new(),
            shape_ids: Vec::new(),
        };
        let mut datasheet = XlsxWorkbook::single_sheet(XlsxSheet::new("cc_chart_1"));
        let mut large = XlsxSheet::new("cc_chart_2");
        large.set(MAX_ROWS, 0, cc_ooxml::xlsx::XlsxCell::number(1.0));
        datasheet.upsert_sheet(large);
        let model = cc_ooxml::persistence::SlideModel {
            format_version: cc_ooxml::persistence::FORMAT_VERSION,
            container_id: "slide_1".into(),
            objects: vec![chart("cc_chart_1"), chart("cc_chart_2")],
        };
        let pkg = SlideContainerPackage { model, datasheet, meta: Default::default() };
        // What goes through every chart of the deck, such as Replace Font, leaves this one as it is.
        assert_eq!(readable_charts(&pkg).map(|o| &*o.element_id).collect::<Vec<_>>(), ["cc_chart_1"]);
    }

    #[test]
    fn a_curve_that_goes_up_is_told_for_its_chart_until_the_number_is_corrected() {
        let slide = |last: &str| {
            let model = SequenceChartModel::new("cc_chart_1", SequenceChartKind::KaplanMeier, RectPtBaseline { left: 36.0, top: 134.0, width: 888.0, height: 370.0 });
            let rows = [["Months", "Control"], ["0", "100"], ["3", "50"], ["6", last]].map(|row| row.map(String::from).to_vec());
            let chart = TrackedObject {
                element_id: "cc_chart_1".into(),
                kind: "sequence_chart".into(),
                title: String::new(),
                sheet_name: Some("cc_chart_1".into()),
                chart_config: Some(serde_json::to_value(model).unwrap()),
                linked_shapes: Vec::new(),
                shape_ids: Vec::new(),
            };
            let model = cc_ooxml::persistence::SlideModel { format_version: cc_ooxml::persistence::FORMAT_VERSION, container_id: "slide_1".into(), objects: vec![chart] };
            let datasheet = XlsxWorkbook::single_sheet(Datasheet::from_rows("cc_chart_1", &rows).to_xlsx_sheet());
            SlideContainerPackage { model, datasheet, meta: Default::default() }
        };
        assert_eq!(rises_in(&slide("60")), [("cc_chart_1".to_string(), "Survival rises: Control at month 6".to_string())]);
        assert!(rises_in(&slide("40")).is_empty());
    }

    #[test]
    fn what_is_typed_on_a_title_is_read_back_from_the_slide() {
        use crate::art::tests::{fake_host, fake_says, with_fake};
        const NUMBERS: &[(&str, i32)] = &[("Count", 1), ("SlideID", 256), ("Id", 2), ("ViewType", 9)];
        for (part, role) in [("c_title", "chart_title"), ("c_vaxis_title", "chart_axis_title"), ("c_caxis_title", "chart_axis_title"), ("c_ny", "chart_axis_title"), ("c_nx", "chart_axis_title")] {
            let drawn: ShapeBaseline = serde_json::from_value(serde_json::json!({"cc_shape_id": part, "role": role, "text": "Axis title", "bounds_pt": {"left": 0, "top": 0, "width": 1, "height": 1}})).unwrap();
            let (_, model) = with_fake(None, NUMBERS, |app| {
                fake_says(NUMBERS, vec![("Name", part), ("Text", "USD m")].leak());
                let mut model = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, chart_bounds_for_slot(SequenceChartKind::StackedColumn, 0));
                fake_host(app).adopt_typed_text(256, &mut model, std::slice::from_ref(&drawn));
                model
            });
            let kept = [&model.title, &model.value_axis.title_text, &model.category_axis.title_text];
            assert!(kept.contains(&&"USD m".to_string()), "{part}");
        }
    }

    #[test]
    fn a_new_chart_takes_no_number_that_is_on_the_slide() {
        assert_eq!(new_chart_id([]), "cc_chart_1");
        assert_eq!(new_chart_id(["cc_chart_1", "cc_chart_3", "el_demo_1"].map(String::from)), "cc_chart_4");
    }

    #[test]
    fn only_a_font_picked_for_the_selected_part_counts_as_a_pick() {
        let seen = |shape: u32, part: &str, chart: &str| SeenFont {
            part: (256, shape),
            part_font: part.into(),
            chart_font: chart.into(),
            own_font: chart.into(),
            shapes: Vec::new(),
        };
        let before = seen(7, "Calibri", "Calibri");
        assert!(seen(7, "Georgia", "Calibri").picked_since(&before));
        assert!(!seen(8, "Georgia", "Calibri").picked_since(&before), "another part was selected");
        assert!(!seen(7, "Georgia", "Georgia").picked_since(&before), "our own toolbar changed the chart");
        assert!(!before.picked_since(&seen(7, "Aptos", "Calibri")), "the part already agrees with the chart");
        let strong = SeenFont { own_font: "Georgia".into(), ..seen(7, "Georgia", "Calibri") };
        assert!(!strong.picked_since(&before), "the drawing made this part strong");
    }

    #[test]
    fn a_name_that_a_change_made_strong_is_not_taken_for_a_picked_font() {
        let mut model = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 });
        model.start_in(Look::HOUSE);
        let data = extract_series_from_datasheet(&starter_datasheet("s", model.kind));
        let drawn = |m: &SequenceChartModel| font_given(&compile_sequence_chart(m, &data, None), Some("c_ser_0"), m.font());
        model.highlight = Some(cc_charts::highlight::Highlight::Series(1));
        assert_eq!(drawn(&model), "Aptos");
        model.set_part_color(0, 0x123456);
        assert_eq!(drawn(&model), "Aptos SemiBold", "the highlight is gone, and the first series is the strong one again");
    }

    #[test]
    fn typing_in_a_target_or_title_changes_the_chart_and_typing_in_a_computed_label_does_not() {
        let frame = RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 };
        let mut chart = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, frame);
        let data = extract_series_from_datasheet(&starter_datasheet("s", SequenceChartKind::StackedColumn));
        for kind in ["value_line", "difference"] {
            let map = compile_sequence_chart(&chart, &data, None).map;
            decorations::add(&mut chart, &map, kind, None).unwrap();
        }
        let typed = |element_id: &str, part: &str, role: &str, live: &str| ExternalEdit {
            element_id: element_id.into(),
            cc_shape_id: part.into(),
            ppt_shape_id: Some(7),
            role: role.into(),
            kind: ExternalEditKind::TextChanged { baseline: None, live: Some(live.into()) },
            summary: String::new(),
        };
        let line = typed("c", "c_deco_1_txt", "chart_deco_label", "Goal $500M");
        let adopted = with_typed_text(&chart, std::slice::from_ref(&line)).unwrap();
        assert!(matches!(&adopted.decorations[0].kind, DecorationKind::ValueLine { value, label } if *value == 500.0 && label == "Goal"));
        assert_eq!(with_typed_text(&adopted, &[line]), None, "nothing left to do");
        let title = typed("c", "c_title", "chart_title", "Sales");
        assert_eq!(with_typed_text(&chart, &[title]).unwrap().title, "Sales");
        for other in [
            typed("c", "c_deco_2_txt", "chart_deco_label", "+9%"),
            typed("c", "c_tot_1", "chart_total_label", "9"),
            typed("another", "c_deco_1_txt", "chart_deco_label", "Goal $500M"),
        ] {
            assert_eq!(with_typed_text(&chart, &[other]), None);
        }
    }

    #[test]
    fn the_note_after_a_change_of_style_says_what_changed() {
        let theme = |changed, by_hand, only_selected| look_note("Forest", "charts and slide parts", changed, by_hand, only_selected);
        assert_eq!(theme(3, 0, false), "All charts and slide parts are in Forest now.");
        assert_eq!(theme(0, 0, false), "New charts and slide parts will be in Forest.");
        assert_eq!(theme(1, 0, true), "Now in Forest. Select nothing to change the whole deck.");
        assert_eq!(theme(0, 0, true), "The selection is already in Forest.");
        assert_eq!(theme(3, 1, false), "All charts and slide parts are in Forest now. 1 diagram had changes made by hand. Undo brings them back.");
        assert_eq!(theme(3, 2, false), "All charts and slide parts are in Forest now. 2 diagrams had changes made by hand. Undo brings them back.");
        let style = |changed, by_hand, only_selected| look_note("Soft Light", "diagrams", changed, by_hand, only_selected);
        assert_eq!(style(3, 2, false), "All diagrams are in Soft Light now. 2 diagrams had changes made by hand. Undo brings them back.");
        assert_eq!(style(0, 0, false), "New diagrams will be in Soft Light.");
        assert_eq!(style(1, 0, true), "Now in Soft Light. Select nothing to change the whole deck.");
    }

    #[test]
    fn the_toolbar_font_message_is_understood() {
        let op = r#"{"op":"update_chart_style","element_id":"cc_chart_1","font_name":"Georgia"}"#;
        let op: ShapeOp = serde_json::from_str(op).unwrap();
        assert!(matches!(op, ShapeOp::UpdateChartStyle { font_name: Some(f), .. } if f == "Georgia"));
        let op = r#"{"op":"set_font","shape_ids":[3],"font_size_pt":18}"#;
        let op: ShapeOp = serde_json::from_str(op).unwrap();
        assert!(matches!(op, ShapeOp::SetFont { font_name: None, font_size_pt: Some(s), .. } if s == 18.0));
    }

    #[test]
    fn typing_is_taken_over_when_the_cursor_leaves_and_not_when_it_is_undone() {
        let label = |text: &str| ShapeSnapshot {
            shape_id: 5,
            name: "cc_chart_1_title".into(),
            bounds_pt: RectPt { left: 0.0, top: 0.0, width: 10.0, height: 10.0 },
            z_order: 1,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: true,
            text: Some(text.into()),
            tags: Vec::new(),
        };
        let mut typing = Typing::default();
        // One look at the slide: where, what is selected, what the label says, and what of that is news to the chart.
        let mut look = |slide: u32, selection_kind: SelectionKind, text: &str, typed: Option<&str>| {
            let snap = SelectionSnapshot {
                active_slide_id: slide,
                active_slide_index: 1,
                zoom_percent: 100.0,
                selection_kind,
                selected_shape_ids: vec![5],
                shapes: vec![label(text)],
            };
            let bounds = RectPtBaseline { left: 0.0, top: 0.0, width: 400.0, height: 300.0 };
            let model = |title: &str| SequenceChartModel { title: title.into(), ..SequenceChartModel::new("cc_chart_1", SequenceChartKind::Pie, bounds) };
            typing.is_over(&snap, &typed.map(model).into_iter().collect::<Vec<_>>())
        };
        use SelectionKind::{Shapes, Text};
        assert_eq!(look(1, Shapes, "Old", None), None);
        assert_eq!(look(1, Text, "Ne", Some("Ne")), None, "not finished");
        assert_eq!(look(1, Shapes, "New", Some("New")), Some(Some(vec![label("Old")])), "and this is what to go back to");
        assert_eq!(look(1, Shapes, "New", Some("New")), None, "it failed: no second try");
        assert_eq!(look(1, Shapes, "Old", None), None);
        assert_eq!(look(1, Shapes, "New", Some("New")), None, "an undo brought it back");
        assert_eq!(look(1, Shapes, "Old", None), None);
        assert_eq!(look(1, Text, "New", Some("New")), None);
        assert_eq!(look(1, Shapes, "New", Some("New")), Some(Some(vec![label("Old")])), "typed once more");

        assert_eq!(look(1, Text, "Newer", Some("Newer")), None);
        assert_eq!(look(2, Shapes, "Other", None), None);
        assert_eq!(look(1, Shapes, "Newer", Some("Newer")), Some(None), "work on another slide must not be undone");
    }

    #[test]
    fn a_font_picked_for_one_word_counts_as_the_font_of_its_label() {
        let words = || vec!["Calibri".to_string(), "Georgia".to_string()];
        assert_eq!(part_font(Some("Georgia"), "Calibri", Vec::new), Some("Georgia".into()));
        assert_eq!(part_font(Some("Calibri"), "Calibri", words), Some("Calibri".into()), "one font: no need to look further");
        assert_eq!(part_font(Some(""), "Calibri", words), Some("Georgia".into()), "a mix is reported as an empty name");
        assert_eq!(part_font(None, "Calibri", Vec::new), None);
    }

    #[test]
    fn a_handle_shows_for_the_selected_part_and_those_of_the_chart_itself_always() {
        let frame = RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 };
        let shown = |kind, deco: Option<u32>, series: Option<usize>| -> Vec<String> {
            let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            let mut model = SequenceChartModel::new("c", kind, frame);
            let map = compile_sequence_chart(&model, &data, None).map;
            decorations::add(&mut model, &map, "cagr", None);
            let handles = compile_sequence_chart(&model, &data, None).handles;
            handles.into_iter().filter(|h| is_handle_shown(h, deco, series)).map(|h| h.handle).collect()
        };
        assert_eq!(shown(SequenceChartKind::Pie, None, None), ["rotate"]);
        assert_eq!(shown(SequenceChartKind::Doughnut, None, Some(2)), ["slice_2", "rotate"]);
        assert!(shown(SequenceChartKind::StackedColumn, None, Some(0)).is_empty());
        assert_eq!(shown(SequenceChartKind::StackedColumn, Some(1), None), ["from", "to"]);
    }

    #[test]
    fn slice_angles_are_given_the_way_powerpoint_keeps_them() {
        assert_eq!([-90.0, 0.0, 180.0, 270.0, 629.99].map(half_turn), [-90.0, 0.0, 180.0, -90.0, -90.01]);
    }

    #[test]
    fn a_freeform_is_redrawn_only_when_its_outline_changes() {
        let at = |x: f64, y: f64, tip: f64| {
            decorations::freeform("a".into(), "r", vec![(x, y), (x + 40.0, y - tip), (x + 80.0, y)], Some(0))
        };
        assert_eq!(outline_key(&at(10.0, 50.0, 20.0)), outline_key(&at(300.0, 90.0, 20.0)), "only moved");
        assert_ne!(outline_key(&at(10.0, 50.0, 20.0)), outline_key(&at(10.0, 50.0, 26.0)));
        let open = CompiledShape { kind: CompiledShapeKind::Curve, ..at(10.0, 50.0, 20.0) };
        assert_ne!(outline_key(&open), outline_key(&at(10.0, 50.0, 20.0)));
    }

    #[test]
    fn an_area_becomes_one_shape_for_each_island() {
        use crate::art::tests::with_fake;
        let island = |x: f64| vec![(x, 1.0), (x + 9.0, 1.0), (x, 10.0)];
        let area = |x: f64, rgb| CompiledShape {
            cc_shape_id: "map_fb_aFR".into(),
            kind: CompiledShapeKind::Area,
            series_idx: Some(3),
            fill_rgb: Some(rgb),
            bounds_pt: RectPtBaseline { left: x, top: 1.0, width: 29.0, height: 9.0 },
            rings: vec![island(x), island(x + 20.0)],
            ..Default::default()
        };
        let drawn = islands(&area(0.0, 1));
        assert_eq!(drawn.iter().map(|s| (s.cc_shape_id.as_str(), s.series_idx, s.bounds_pt.left)).collect::<Vec<_>>(), [("map_fb_aFR", Some(3), 0.0), ("map_fb_aFR#2", Some(3), 20.0)]);
        assert_eq!(drawn[1].bounds_pt, RectPtBaseline { left: 20.0, top: 1.0, width: 9.0, height: 9.0 });
        let moved = islands(&area(50.0, 2));
        assert_eq!(outline_key(&drawn[1]), outline_key(&moved[1]), "moved and recolored");
        let larger = CompiledShape { rings: vec![vec![(0.0, 1.0), (12.0, 1.0), (0.0, 10.0)]], ..drawn[0].clone() };
        assert_ne!(outline_key(&drawn[0]), outline_key(&larger));
        let (calls, _) = with_fake(None, &[], |shapes| add_area(shapes, &drawn[0].rings[0]).unwrap());
        assert_eq!(calls.iter().map(|call| call.0.as_str()).collect::<Vec<_>>(), ["AddPolyline"], "all points in one call");
    }

    #[test]
    fn a_country_without_its_row_is_no_part_of_the_numbers_any_more() {
        use crate::art::tests::{fake_host, fake_says, times, with_fake};
        let of = |kind, role: &str, series_idx, has_shape: bool| {
            let rings = if kind == CompiledShapeKind::Area { vec![vec![(0.0, 0.0), (9.0, 0.0), (0.0, 9.0)]] } else { vec![] };
            let part = CompiledShape { cc_shape_id: "a".into(), role: role.into(), kind, rings, series_idx, ..Default::default() };
            let key: &'static str = if part.rings.is_empty() { format!("{kind:?}") } else { outline_key(&part) }.leak();
            let texts: &'static [(&'static str, &'static str)] = vec![("Name#1", TAG_OUTLINE), ("Value#1", key)].leak();
            with_fake(None, &[("Count", 1)], |app| {
                fake_says(&[("Count", 1)], texts);
                let mut existing = BTreeMap::from_iter(has_shape.then(|| ("a".to_string(), (app.clone(), Some(key.to_string())))));
                fake_host(app).upsert_compiled_shape(app, "cc_chart_1", &part, "Aptos", &mut existing).map(|(_, is_new)| is_new).unwrap()
            })
        };
        // As a shape, as a tile, and the code that is written on the tile.
        for (kind, role) in [(CompiledShapeKind::Area, "chart_fb_area"), (CompiledShapeKind::Rect, "chart_fb_area"), (CompiledShapeKind::TextLabel, "chart_seg_label")] {
            let (calls, is_new) = of(kind, role, None, true);
            assert_eq!((is_new, times(&calls, "Delete")), (false, 1), "{kind:?}: the tag of its number");
            assert_eq!(times(&of(kind, role, Some(2), true).0, "Delete"), 0, "{kind:?}");
            let (calls, is_new) = of(kind, role, None, false);
            assert_eq!((is_new, times(&calls, "Delete")), (true, 0), "{kind:?}");
        }
    }

    #[test]
    fn a_country_that_becomes_a_tile_or_a_circle_is_drawn_anew() {
        use crate::art::tests::{fake_host, fake_says, times, with_fake};
        let shape = |kind| CompiledShape {
            cc_shape_id: "a".into(),
            role: "chart_fb_area".into(),
            rings: if kind == CompiledShapeKind::Area { vec![vec![(0.0, 0.0), (9.0, 0.0), (0.0, 9.0)]] } else { vec![] },
            kind,
            series_idx: Some(2),
            ..Default::default()
        };
        let draw = |kind, before: Option<CompiledShapeKind>| {
            let key = before.map(|k| if k == CompiledShapeKind::Area { outline_key(&shape(k)) } else { format!("{k:?}") });
            with_fake(None, &[("Count", 1)], |app| {
                fake_says(&[("Count", 1)], &[]);
                let mut existing = BTreeMap::from_iter(before.map(|_| ("a".to_string(), (app.clone(), key.clone()))));
                fake_host(app).upsert_compiled_shape(app, "cc_chart_1", &shape(kind), "Aptos", &mut existing).map(|(_, is_new)| is_new).unwrap()
            })
        };
        let kinds = [CompiledShapeKind::Area, CompiledShapeKind::Rect, CompiledShapeKind::Oval];
        for from in kinds {
            for to in kinds {
                let (calls, is_new) = draw(to, Some(from));
                assert_eq!((is_new, times(&calls, "Delete")), (from != to, usize::from(from != to)), "{from:?} to {to:?}");
            }
        }
    }

    #[test]
    fn the_toolbar_messages_about_decorations_are_understood() {
        let read = |json: &str| serde_json::from_str::<ShapeOp>(json).unwrap();
        let op = read(r#"{"op":"add_decoration","element_id":"cc_chart_1","kind":"cagr","series_idx":null}"#);
        assert_eq!(op, ShapeOp::AddDecoration { element_id: "cc_chart_1".into(), kind: "cagr".into(), series_idx: None });
        let op = read(r#"{"op":"update_decoration","element_id":"cc_chart_1","deco_id":3,"unit":"pp"}"#);
        assert!(matches!(op, ShapeOp::UpdateDecoration { deco_id: 3, unit: Some(u), style: None, .. } if u == "pp"));
        let op = read(r#"{"op":"drag_decoration","element_id":"cc_chart_1","deco_id":3,"handle":"to","x_pt":321.0,"y_pt":88.0}"#);
        assert!(matches!(op, ShapeOp::DragDecoration { x_pt, y_pt, .. } if (x_pt, y_pt) == (321.0, 88.0)));
        let op = read(r#"{"op":"update_chart_style","element_id":"cc_chart_1","upside_down":true,"other_pct":5}"#);
        assert!(matches!(op, ShapeOp::UpdateChartStyle { upside_down: Some(true), other_pct: Some(5), mekko_absolute: None, .. }));
        let op = read(r#"{"op":"set_chart_option","element_id":"cc_chart_1","id":"trend","choice":1}"#);
        assert_eq!(op, ShapeOp::SetChartOption { element_id: "cc_chart_1".into(), id: "trend".into(), choice: 1 });
    }

    #[test]
    fn the_clinical_charts_get_the_width_of_the_slide_and_all_of_them_fits() {
        use SequenceChartKind::{ForestPlot, KaplanMeier};
        for (kind, said) in [(ForestPlot, ["Events / patients", "p (interaction)"]), (KaplanMeier, ["At 12 months", "At 24 months"])] {
            // Also as the second chart of a slide: half a slide has no room for their tables.
            for already in [0, 1] {
                let bounds = chart_bounds_for_slot(kind, already);
                assert_eq!((bounds.left, bounds.width), (36.0, 888.0), "{kind:?}");
            }
            let mut model = SequenceChartModel::new("cc_chart_1", kind, chart_bounds_for_slot(kind, 0));
            model.start_in(Look::HOUSE);
            let sheet = starter_datasheet("cc_chart_1", kind);
            let drawn = compile_sequence_chart(&model, &extract_series_from_datasheet(&sheet), None);
            for text in said {
                assert!(drawn.overlay_shapes.iter().any(|s| s.text.as_deref() == Some(text)), "{kind:?} has no {text:?}");
            }
        }
    }

    #[test]
    fn a_label_typed_into_a_plan_or_next_to_a_point_is_kept_until_it_is_in_the_sheet() {
        let bounds = chart_bounds_for_slot(SequenceChartKind::Gantt, 0);
        assert!(bounds.width > 800.0, "a year needs the whole slide");
        let model = SequenceChartModel::new("cc_chart_1", SequenceChartKind::Gantt, bounds);
        let edit = |id: &str| ExternalEdit {
            element_id: "cc_chart_1".into(),
            cc_shape_id: id.into(),
            role: "chart_seg_label".into(),
            kind: ExternalEditKind::TextChanged { baseline: Some("Baseline".into()), live: Some("As is".into()) },
            summary: String::new(),
            ppt_shape_id: None,
        };
        let typed = with_typed_text(&model, &[edit("cc_chart_1_deco_1_txt")]).expect("counts as a change");
        assert_eq!(typed.typed_labels.get(&1).map(String::as_str), Some("As is"));
        assert!(with_typed_text(&model, &[edit("cc_chart_1_cell_0_1")]).is_none(), "the table is filled in the sheet");
        let bubbles = SequenceChartModel::new("cc_chart_1", SequenceChartKind::Bubble, bounds);
        let typed = with_typed_text(&bubbles, &[edit("cc_chart_1_lbl_p0")]).expect("the name of a point");
        assert_eq!(typed.typed_labels.get(&1).map(String::as_str), Some("As is"));
    }

    #[test]
    fn a_title_typed_beside_an_axis_is_kept() {
        let mut model = SequenceChartModel::new("cc_chart_1", SequenceChartKind::StackedColumn, RectPtBaseline { left: 0.0, top: 0.0, width: 400.0, height: 300.0 });
        adopt_part_text(&mut model, "cc_chart_1_vaxis_title", "chart_axis_title", "  Sales  ");
        assert_eq!(model.value_axis.title_text, "Sales");
    }

    #[test]
    fn empty_area_polygon_and_curve_specs_return_err_instead_of_panicking() {
        use crate::art::tests::{fake_host, with_fake};
        for kind in [CompiledShapeKind::Area, CompiledShapeKind::Polygon, CompiledShapeKind::Curve] {
            let spec = CompiledShape { cc_shape_id: "empty".into(), kind, ..Default::default() };
            with_fake(None, &[], |app| {
                let mut existing = BTreeMap::new();
                let res = fake_host(app).upsert_compiled_shape(app, "cc_chart_1", &spec, "Aptos", &mut existing);
                assert!(matches!(res, Err(HostError::InvalidArgument(_))), "{kind:?}");
            });
        }
    }
}

