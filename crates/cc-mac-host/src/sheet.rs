//! The data sheet of a chart in its panel: the open copy with its undo steps, and what the panel says about it.
//! The slide keeps the numbers.

use crate::chart_host::{is_too_big, sheet_in, ChartContextPayload, DATA_GONE, ISLAND};
use crate::com::ComDispatch;
use crate::host::MacPowerPointHost;
use crate::order::{self, Order};
use crate::overlay_bridge::{log_reconcile_once, summarize_edits, ExternalEditSummary};
use crate::sources::{changes, number_of, part_name};
use crate::{with_host, write_log_line};
use cc_charts::decorations::follow_sheet;
use cc_charts::gantt;
use cc_charts::maps::{self, data::Section, Unknown};
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, take_typed, Arc, ChartOption, SequenceChartKind, SequenceChartModel, SequenceData};
use cc_charts::slides;
use cc_datasheet::{parse_clipboard, parse_numeric_token, CellInput, Datasheet, DatasheetGridSnapshot, EvalValue, MAX_CELLS, MAX_UNDO_DEPTH};
use cc_office_com::HostError;
use cc_ooxml::persistence::{SlideContainerPackage, TrackedObject};
use cc_ooxml::reconcile::{apply_manual_overrides, ExternalEdit};
use cc_ooxml::xlsx::{a1_to_col_row, XlsxSheet};
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Row and column in the sheet, from 0.
pub(crate) type Cell = (usize, usize);

pub(crate) struct DatasheetSession {
    /// Slide ids repeat across decks, so the slide itself tells us which deck this sheet belongs to.
    slide: ComDispatch,
    slide_id: u32,
    shape_id: u32,
    element_id: Option<String>,
    sheet_name: Option<String>,
    pkg: SlideContainerPackage,
    pub(crate) datasheet: Datasheet,
    external_edits: Vec<ExternalEdit>,
    /// What changes of rows and columns did to the settings of the chart, the last one at the end.
    steps: Vec<Step>,
    /// The sheet in the slide at the last look, `None` right after opening or saving.
    last_seen: Option<XlsxSheet>,
    /// The colors of the chart at the last look, as with the sheet.
    last_colors: Option<Vec<u32>>,
    last_look: Instant,
    /// As last drawn. Empty while cells have moved since.
    parts: Vec<Part>,
    link: Option<String>,
    /// What the last change did.
    last: Option<String>,
    /// Why the last change was not taken, until the save that follows it.
    refused: Option<Refusal>,
    is_saved: bool,
    /// Set for a chart with guessed names: how many other charts of the deck have some.
    // lean: counted when the card opens and not again, as only one card is open at a time.
    more_guessed: Option<usize>,
}

/// A sheet, and the settings the chart had with it before the rows or columns changed and after that.
struct Step {
    cells: BTreeMap<Cell, CellInput>,
    before: SequenceChartModel,
    after: SequenceChartModel,
}

/// As it comes back from the slide, where a number is not kept as it was typed.
fn stored(ds: &Datasheet) -> BTreeMap<Cell, CellInput> {
    Datasheet::from_xlsx_sheet(&ds.clone().to_xlsx_sheet()).cells
}

/// The settings of the chart for its new sheet, and how many of the steps still count. Back at the sheet of a step, as
/// after Undo, each setting that nobody has changed since is again as it was: what went with a deleted row comes back.
fn follow(steps: &[Step], model: &SequenceChartModel, old: &Datasheet, new: &Datasheet) -> (SequenceChartModel, usize) {
    let mut followed = model.clone();
    follow_sheet(&mut followed, &extract_series_from_datasheet(old), &extract_series_from_datasheet(new));
    let cells = stored(new);
    let Some(at) = steps.iter().rposition(|step| step.cells == cells).filter(|_| stored(old) != cells) else {
        return (followed, steps.len());
    };
    let step = &steps[at];
    let [before, after, now] = [&step.before, &step.after, model].map(|model| serde_json::to_value(model).unwrap_or_default());
    let mut all = serde_json::to_value(&followed).unwrap_or_default();
    let keys: BTreeSet<&String> = [&before, &after, &now].into_iter().filter_map(|model| model.as_object()).flat_map(|model| model.keys()).collect();
    for key in keys.into_iter().filter(|key| now.get(key) == after.get(key)) {
        let Some(all) = all.as_object_mut() else { break };
        match before.get(key) {
            Some(value) => all.insert(key.clone(), value.clone()),
            None => all.remove(key),
        };
    }
    (serde_json::from_value(all).unwrap_or(followed), at)
}

/// Keeps the steps that still count, and the new one. No more than the sheet can undo.
fn remember(steps: &mut Vec<Step>, kept: usize, new: Option<Step>) {
    steps.truncate(kept);
    // As it will be read back from the slide, where a number can differ in its last digit.
    let read_back = |model: &SequenceChartModel| serde_json::from_str(&serde_json::to_string(model).ok()?).ok();
    steps.extend(new.map(|step| Step { after: read_back(&step.after).unwrap_or(step.after), ..step }));
    steps.drain(..steps.len().saturating_sub(MAX_UNDO_DEPTH));
}

/// Why a change was not taken, and the cell that is about.
type Refusal = (String, Option<Cell>);

/// A shape of the chart and its cell. Without a column it stands for the whole row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Part {
    shape_id: u32,
    pub row: usize,
    pub col: Option<usize>,
    /// Of a slice, as its box is that of the whole pie.
    #[serde(skip_serializing_if = "Option::is_none")]
    arc: Option<Arc>,
}

/// True when the sheet or a color in the slide changed without our doing: a bar was dragged, or a change was undone.
fn changed_elsewhere<T: Clone + PartialEq>(last_seen: &mut Option<T>, now: &T) -> bool {
    last_seen.replace(now.clone()).is_some_and(|before| before != *now)
}

/// What the sheet shows of the settings of its chart: the colors, and how a map is drawn.
fn look_of(colors: &[u32], options: &[ChartOption]) -> Vec<u32> {
    colors.iter().copied().chain(options.iter().map(|option| option.selected as u32)).collect()
}

/// Brings the open sheet up to date with the slide. True when the panel has to show it again.
pub(crate) fn follow_slide(host: &MacPowerPointHost, slide_id: u32, chart: Option<&ChartContextPayload>) -> bool {
    ACTIVE_DATASHEET.with(|cell| {
        let Ok(mut session) = cell.try_borrow_mut() else { return false };
        let Some(session) = session.as_mut().filter(|s| s.slide_id == slide_id) else { return false };
        if let Some(sheet) = chart.filter(|c| session.element_id.as_ref() == Some(&c.element_id)).and_then(|c| c.sheet.as_ref()) {
            if !host.is_in_active_deck(&session.slide).unwrap_or(false) {
                return false;
            }
            let is_recolored = changed_elsewhere(&mut session.last_colors, &chart.map(|c| look_of(&c.series_colors, &c.options)).unwrap_or_default());
            // The colors beside the rows come from the settings of the chart.
            if let Some(fresh) = is_recolored.then(|| host.read_slide_package(slide_id).ok().flatten()).flatten() {
                session.pkg = fresh;
            }
            return session.adopt(sheet) || is_recolored;
        }
        // A redo clears the selection. Reading the slide takes a few milliseconds, so not at every look.
        session.last_look.elapsed() > Duration::from_secs(1) && session.look_at_slide(host).unwrap_or(false)
    })
}

/// Whether a chart still has the numbers it came with: those of a new one, or of a ready-made slide.
pub(crate) fn is_example(model: &SequenceChartModel, ds: &Datasheet) -> bool {
    // Every look at a slide asks for each of its charts.
    static ON_SLIDES: LazyLock<Vec<(SequenceChartKind, BTreeMap<Cell, CellInput>)>> =
        LazyLock::new(|| slides::charts().filter(|(_, rows)| !rows.is_empty()).map(|(kind, rows)| (kind, stored(&slides::datasheet("", kind, rows)))).collect());
    let example = if model.kind == SequenceChartKind::Map { maps::starter(&model.map.place) } else { starter_datasheet("", model.kind) };
    stored(&example) == ds.cells || ON_SLIDES.iter().any(|(kind, cells)| *kind == model.kind && *cells == ds.cells)
}

/// A new map or clinical chart calls its numbers made up in its title. With other numbers that is wrong.
/// A title that somebody has changed stays as it is.
pub(crate) fn unmark_title(model: &mut SequenceChartModel, ds: &Datasheet) {
    let new = match model.kind {
        SequenceChartKind::Map => maps::starter_title(&model.map.place).to_string(),
        kind => SequenceChartModel::new("", kind, model.bounds_pt).title,
    };
    let own = new.replace(" (made-up numbers)", "").replace(" (made-up data)", "");
    if model.title == new && own != new && !is_example(model, &Datasheet::from_xlsx_sheet(&ds.clone().to_xlsx_sheet())) {
        model.title = own;
    }
}

impl DatasheetSession {
    /// Takes over the sheet of the slide if it changed there. True when it did.
    fn adopt(&mut self, sheet: &XlsxSheet) -> bool {
        let is_new = changed_elsewhere(&mut self.last_seen, sheet) && !is_too_big(sheet);
        if is_new {
            self.datasheet = Datasheet::from_xlsx_sheet(sheet);
            self.mark_guessed();
            self.parts.clear();
            self.steps.clear();
            (self.last, self.refused, self.is_saved) = (None, None, true);
        }
        is_new
    }

    /// The sheet as the slide keeps it has no marks; they are beside the settings of the chart.
    // lean: after an update from a file or workbook they stay where they were, until the names are confirmed.
    fn mark_guessed(&mut self) {
        if let Some(model) = self.model() {
            self.datasheet.mark(&model.guessed);
        }
    }

    /// Reads the slide when its chart is not selected. Without this look before an edit, the edit would bring back what
    /// was undone.
    fn look_at_slide(&mut self, host: &MacPowerPointHost) -> Option<bool> {
        self.last_look = Instant::now();
        if !host.is_in_active_deck(&self.slide).ok()? {
            return None;
        }
        let pkg = host.read_slide_package(self.slide_id).ok()??;
        let sheet = pkg.datasheet.sheet_by_name(self.sheet_name.as_deref()?)?.clone();
        // Its marks are those that the slide has now.
        self.pkg = pkg;
        Some(self.adopt(&sheet))
    }

    /// Reloads the slide's package and puts this sheet in it. Other charts may have been added or
    /// restyled since the sheet was opened, and saving our older copy would undo that.
    /// Returns this sheet as the slide had it until now.
    fn sync_package(&mut self, host: &MacPowerPointHost) -> Result<Option<Datasheet>, HostError> {
        if !host.is_in_active_deck(&self.slide)? {
            return Err(HostError::InvalidArgument(
                "Not saved, because this sheet belongs to another presentation. Switch back to it and press Save Now.".into(),
            ));
        }
        if let Some(fresh) = host.read_slide_package(self.slide_id)? {
            self.pkg = fresh;
        }
        let before = self.sheet_name.as_deref().and_then(|name| self.pkg.datasheet.sheet_by_name(name)).map(Datasheet::from_xlsx_sheet);
        store_sheet(&mut self.pkg, self.sheet_name.as_deref(), &self.datasheet);
        Ok(before)
    }

    fn object(&self) -> Option<&TrackedObject> {
        self.pkg.model.objects.iter().find(|o| Some(&o.element_id) == self.element_id.as_ref())
    }

    /// `None` for what is no chart.
    fn model(&self) -> Option<SequenceChartModel> {
        let object = self.object().filter(|o| o.kind == "sequence_chart")?;
        serde_json::from_value(object.chart_config.clone()?).ok()
    }

    /// Finds the shapes of the cells and the link to Excel. For a sheet that is as the chart was drawn.
    fn find_parts(&mut self, host: &MacPowerPointHost) {
        let Some(id) = &self.element_id else { return };
        let shapes = self.slide.get_dispatch("Shapes").and_then(|shapes| host.items(&shapes)).unwrap_or_default();
        let shapes: Vec<_> = shapes.iter().filter_map(|shape| Some((host.tag_on(shape, TAG_SHAPE_ID)?, shape.get_u32("Id").ok()?, shape))).collect();
        self.parts = parts_of(id, &self.datasheet, shapes.iter().map(|(name, shape_id, _)| (name.as_str(), *shape_id)));
        let names = self.model().map(|model| names_of(&model, &self.datasheet, shapes.iter().map(|(name, shape_id, _)| (name.as_str(), *shape_id))));
        self.parts.extend(names.unwrap_or_default());
        if let Some(model) = self.model().filter(|model| model.kind == SequenceChartKind::Map) {
            self.parts = parts_of_map(&model, &self.datasheet, shapes.iter().map(|(name, shape_id, _)| (name.as_str(), *shape_id)));
        }
        if let Some(model) = self.model().filter(|model| model.kind.is_pie()) {
            let pie = compile_sequence_chart(&model, &extract_series_from_datasheet(&self.datasheet), None);
            for part in &mut self.parts {
                let name = shapes.iter().find(|(_, shape_id, _)| *shape_id == part.shape_id).map(|(name, ..)| name);
                part.arc = pie.fallback_geometry_shapes.iter().find(|slice| Some(&slice.cc_shape_id) == name).and_then(|slice| slice.arc);
            }
        }
        self.link = shapes.iter().find(|(name, ..)| part_name(name, id) == Some("frame")).and_then(|(.., frame)| host.origin(frame));
    }

    fn is_example(&self) -> bool {
        self.model().is_some_and(|model| is_example(&model, &self.datasheet))
    }

    /// Changes the sheet. What cannot be taken leaves it as it is.
    fn change(&mut self, action: DatasheetAction) -> Result<(), Refusal> {
        let was = extract_series_from_datasheet(&self.datasheet);
        let is_typed = matches!(action, DatasheetAction::SetCell { .. });
        let is_first_paste = matches!(action, DatasheetAction::PasteClipboard { .. }) && self.is_example();
        let has_numbers = is_typed || matches!(action, DatasheetAction::PasteClipboard { .. } | DatasheetAction::Undo | DatasheetAction::Redo);
        let model = self.model();
        let is_plan = model.as_ref().is_some_and(|model| model.kind == SequenceChartKind::Gantt);
        let order = |ds: &mut Datasheet, is_cols, how| match &model {
            Some(model) => order::reorder(model, ds, is_cols, how).map_err(|why| (why, None)),
            None => Ok(None),
        };
        let ds = &mut self.datasheet;
        match action {
            DatasheetAction::SetCell { row, col, raw } => {
                if let Some(why) = why_not(ds, row, col, &raw, is_plan) {
                    return Err((why, Some((row, col))));
                }
                ds.set_cell(row, col, raw);
            }
            DatasheetAction::PasteClipboard { text, .. } if is_first_paste => {
                self.last = replace_example(ds, &text, model.as_ref()).map_err(|why| (why, None))?;
            }
            DatasheetAction::PasteClipboard { row, col, text } => {
                ds.paste_clipboard(row, col, &text).map_err(|why| (why, None))?;
            }
            DatasheetAction::Transpose => ds.transpose(),
            DatasheetAction::MoveRow { from, to } => self.last = order(ds, false, Order::Move { from, to })?,
            DatasheetAction::MoveCol { from, to } => self.last = order(ds, true, Order::Move { from, to })?,
            DatasheetAction::SortRows { by, descending } => self.last = order(ds, false, Order::Sort { by, descending })?,
            DatasheetAction::SortCols { by, descending } => self.last = order(ds, true, Order::Sort { by, descending })?,
            DatasheetAction::InsertRow { at } => ds.insert_row(at),
            DatasheetAction::DeleteRow { at } => ds.delete_row(at),
            DatasheetAction::InsertCol { at } => ds.insert_col(at),
            DatasheetAction::DeleteCol { at } => ds.delete_col(at),
            DatasheetAction::NamesFit => ds.unmark(),
            DatasheetAction::TakeNames { names } => {
                self.last = match &names[..] {
                    [(row, name)] => Some(format!("{} → {name}", ds.get_raw(*row, 0))),
                    all => Some(format!("{} names changed", all.len())),
                };
                ds.set_cells(names.into_iter().map(|(row, name)| (row, 0, name)));
            }
            DatasheetAction::Undo => {
                ds.undo();
            }
            DatasheetAction::Redo => {
                ds.redo();
            }
            DatasheetAction::Commit | DatasheetAction::ResetOverrides | DatasheetAction::Reload | DatasheetAction::LeaveOut { .. } | DatasheetAction::Cells { .. } => {}
        }
        self.is_saved = false;
        if !is_typed {
            self.parts.clear();
        }
        if let Some(model) = self.model().filter(|_| has_numbers && !is_first_paste) {
            self.last = what_changed(&model, &was, &extract_series_from_datasheet(&self.datasheet));
        }
        // The line about the change stands where the note would be.
        if let Some(model) = self.model().filter(|model| model.kind == SequenceChartKind::Map) {
            let note = maps::note(&model, &extract_series_from_datasheet(&self.datasheet)).filter(|note| Some(note) != maps::note(&model, &was).as_ref());
            if let Some((last, note)) = self.last.as_mut().zip(note) {
                *last = format!("{last}. {note}");
            }
        }
        Ok(())
    }

    /// `error` is what went wrong with the slide.
    pub(crate) fn state(&self, committed: bool, error: Option<String>) -> DatasheetStatePayload {
        let title = self.object().map(|o| o.title.trim()).filter(|title| !title.is_empty()).unwrap_or("Chart");
        let slide_number = self.slide.get_u32("SlideIndex").ok();
        let (fixed_rows, fixed_cols) = self.model().map_or((false, false), |model| order::fixed(model.kind));
        let (error, problem) = match (error, &self.refused) {
            (None, Some((why, cell))) => (Some(why.clone()), *cell),
            (error, _) => (error, None),
        };
        DatasheetStatePayload {
            ok: error.is_none(),
            title: title.into(),
            slide_number,
            slide_id: self.slide_id,
            shape_id: self.shape_id,
            committed,
            grid: self.datasheet.grid_snapshot(),
            row_rgb: self.model().map_or_else(|| vec![None; self.datasheet.rows], |model| row_colors(&model, &self.datasheet)),
            parts: self.parts.clone(),
            fixed_rows,
            fixed_cols,
            is_example: self.is_example(),
            last: self.last.clone(),
            link: self.link.clone(),
            external_edits: summarize_edits(&self.external_edits),
            error,
            problem,
            guessed: self.more_guessed.map(|_| self.datasheet.marked()),
            more_guessed: self.more_guessed,
            map: self.model().filter(|model| model.kind == SequenceChartKind::Map).map(|model| MapNames::of(&model, &self.datasheet)),
        }
    }
}

/// Writes one sheet into the package and leaves the sheets of other charts alone.
fn store_sheet(pkg: &mut SlideContainerPackage, sheet_name: Option<&str>, datasheet: &Datasheet) {
    let mut ds = datasheet.clone();
    match sheet_name {
        Some(name) => {
            ds.title = name.to_string();
            pkg.datasheet.upsert_sheet(ds.to_xlsx_sheet());
        }
        None => pkg.datasheet = ds.to_xlsx(),
    }
}

/// Where the parts of a chart have their numbers.
struct Places {
    /// The row of each series.
    rows: Vec<usize>,
    /// Where the bars of a plan start.
    start_col: usize,
}

impl Places {
    fn of(ds: &Datasheet, data: &SequenceData) -> Self {
        let kind_col = (1..ds.cols).find(|col| ds.get_raw(0, *col).trim().eq_ignore_ascii_case("type")).unwrap_or(1);
        Self { rows: data.series_rows.clone(), start_col: kind_col + 1 }
    }

    /// Without a column for a shape that stands for a whole row.
    // lean: a click on an area finds the row, not the number (its labels do), and one on a point always finds the first
    // number of its row; pick the column by where the click was when somebody misses it.
    fn cell(&self, part: &str) -> Option<(usize, Option<usize>)> {
        let row_of = |series: usize| self.rows.get(series).copied();
        if let Some((series, column)) = number_of(part) {
            return Some((row_of(series)?, Some(column + 1)));
        }
        if let Some(series) = part.strip_prefix("fb_area_s") {
            return Some((row_of(series.parse().ok()?)?, None));
        }
        if let Some(point) = part.strip_prefix("fb_p") {
            return Some((point.parse::<usize>().ok()? + 1, Some(1)));
        }
        let row = part.strip_prefix("deco_")?.strip_suffix("_item")?;
        Some((row.parse().ok()?, Some(self.start_col)))
    }
}

/// The cells of these shapes, by the names that a chart gives them.
pub(crate) fn parts_of<'a>(element_id: &str, ds: &Datasheet, shapes: impl Iterator<Item = (&'a str, u32)>) -> Vec<Part> {
    let places = Places::of(ds, &extract_series_from_datasheet(ds));
    let named: Vec<(&str, u32)> = shapes.filter_map(|(name, shape_id)| Some((part_name(name, element_id)?, shape_id))).collect();
    // Areas lie over each other, so it is their numbers that say which one was meant. Every other number has its mark.
    let areas: BTreeSet<&str> = named.iter().filter_map(|(name, _)| name.strip_prefix("fb_area_s")).collect();
    let in_area = |name: &str| {
        let (series, column) = name.strip_prefix("lbl_s")?.split_once("_c")?;
        areas.contains(series).then(|| places.cell(&format!("fb_s{series}_c{column}"))).flatten()
    };
    let part = |&(name, shape_id): &(&str, u32)| places.cell(name).or_else(|| in_area(name)).map(|(row, col)| Part { shape_id, row, col, arc: None });
    named.iter().filter_map(part).collect()
}

/// The names among these shapes: of a column above its numbers, of a row before them. Not where rows are points or
/// bars of a plan, as a legend names groups there.
pub(crate) fn names_of<'a>(model: &SequenceChartModel, ds: &Datasheet, shapes: impl Iterator<Item = (&'a str, u32)>) -> Vec<Part> {
    if model.kind.is_xy() || model.kind == SequenceChartKind::Gantt {
        return Vec::new();
    }
    let places = Places::of(ds, &extract_series_from_datasheet(ds));
    let cell = |name: &str| {
        let name = part_name(name, &model.chart_id)?;
        if let Some(column) = name.strip_prefix("cat_") {
            return Some((0, column.parse::<usize>().ok()? + 1));
        }
        let series = name.strip_prefix("ser_").or_else(|| name.strip_prefix("legend_name_"))?;
        Some((*places.rows.get(series.parse::<usize>().ok()?)?, 0))
    };
    shapes.filter_map(|(name, shape_id)| cell(name).map(|(row, col)| Part { shape_id, row, col: Some(col), arc: None })).collect()
}

/// The series that has its numbers in this row.
pub(crate) fn series_in(ds: &Datasheet, data: &SequenceData, row: usize) -> Option<usize> {
    Places::of(ds, data).rows.iter().position(|r| *r == row)
}

/// The areas and labels of a map with the numbers of their rows.
fn parts_of_map<'a>(model: &SequenceChartModel, ds: &Datasheet, shapes: impl Iterator<Item = (&'a str, u32)>) -> Vec<Part> {
    let data = extract_series_from_datasheet(ds);
    let map = compile_sequence_chart(model, &data, None);
    let drawn: BTreeMap<&str, usize> = map.fallback_geometry_shapes.iter().chain(&map.overlay_shapes).filter_map(|s| Some((s.cc_shape_id.as_str(), s.series_idx?))).collect();
    shapes.filter_map(|(name, shape_id)| Some(Part { shape_id, row: *data.series_rows.get(*drawn.get(name.split(ISLAND).next()?)?)?, col: Some(1), arc: None })).collect()
}

/// `None` for a row that the chart does not show, or not in a color of its own: a waterfall of one row is green, red and grey.
// lean: lays the whole chart out for its colors, about 50 ms with 25,000 bars; ask cc-charts for them when somebody has such a chart.
fn row_colors(model: &SequenceChartModel, ds: &Datasheet) -> Vec<Option<u32>> {
    let mut colors = vec![None; ds.rows];
    let data = extract_series_from_datasheet(ds);
    let places = Places::of(ds, &data);
    for shape in compile_sequence_chart(model, &data, None).fallback_geometry_shapes {
        let part = part_name(&shape.cc_shape_id, &model.chart_id).unwrap_or_default();
        let is_own = number_of(part).is_none_or(|(series, _)| shape.series_idx == Some(series));
        let of_area = || shape.series_idx.filter(|_| model.kind == SequenceChartKind::Map).and_then(|series| places.rows.get(series)).copied();
        if let Some(row) = places.cell(part).filter(|_| is_own).map(|(row, _)| row).or_else(of_area) {
            colors[row] = colors[row].or(shape.fill_rgb).or(shape.line_rgb);
        }
    }
    colors
}

/// With no name left it is another table, or the same one turned.
pub(crate) fn is_other_table(was: &SequenceData, now: &SequenceData) -> bool {
    let names = |data: &SequenceData| data.series.iter().map(|series| series.name.clone()).collect::<Vec<_>>();
    let has_common = |was: &[String], now: &[String]| was.iter().any(|name| now.contains(name));
    !has_common(&names(was), &names(now)) && !has_common(&was.categories, &now.categories)
}

/// What an edit did to the numbers of the chart.
fn what_changed(model: &SequenceChartModel, was: &SequenceData, now: &SequenceData) -> Option<String> {
    if is_other_table(was, now) {
        return None;
    }
    match changes(model, was, now).as_slice() {
        [] => None,
        [one] => Some(format!("{} {}: {} → {}", was.series[one.series].name, was.categories[one.column], one.old, one.new)),
        all => Some(format!("{} numbers changed", all.len())),
    }
}

/// Why this cannot stand in the cell. Only a formula can be wrong, and a date of a plan.
fn why_not(ds: &Datasheet, row: usize, col: usize, raw: &str, is_plan: bool) -> Option<String> {
    let is_formula = raw.trim_start().starts_with('=');
    if !is_formula && !is_plan {
        return None;
    }
    let mut copy = Datasheet::new("", ds.rows, ds.cols);
    copy.cells = ds.cells.clone();
    copy.set_cell(row, col, raw);
    if !is_formula {
        return (!gantt::reads_date(&copy, row, col)).then(|| "A plan cannot read this date. Write it like 2026-04-01. Nothing was changed.".into());
    }
    let EvalValue::Error(code) = copy.get_eval(row, col) else { return None };
    let why = match code.as_str() {
        "#DIV/0!" => "This formula divides by zero.",
        "#CYCLE!" => "This formula needs the number of its own cell.",
        "#NAME?" => "This formula uses a word that is not known here. SUM, AVERAGE, MIN, MAX and COUNT work.",
        "#NUM!" => "The number of this formula is too large.",
        _ => "This formula does not work. Write it like =SUM(B2:B4) or =B2+C3, with cells that hold numbers.",
    };
    Some(format!("{why} Nothing was changed."))
}

/// Puts a table in the place of the example, as one step to undo. The answer is what to do next.
fn replace_example(ds: &mut Datasheet, text: &str, model: Option<&SequenceChartModel>) -> Result<Option<String>, String> {
    let mut table = parse_clipboard(text)?.rows;
    if table.iter().flatten().all(String::is_empty) {
        return Ok(None);
    }
    // A dash stands for no number.
    let is_name = |cell: &String| !cell.starts_with('=') && parse_numeric_token(cell).is_none() && cell.contains(char::is_alphanumeric);
    let has_names = table[0].iter().chain(table.iter().filter_map(|row| row.first())).any(is_name);
    if !has_names {
        for (row, number) in table.iter_mut().zip(1..) {
            row.insert(0, format!("Name {number}"));
        }
        let width = table.iter().map(Vec::len).max().unwrap_or(0);
        table.insert(0, (0..width).map(|col| if col == 0 { String::new() } else { format!("Name {col}") }).collect());
    }
    // A list that begins with a country has no headings, and its first row would be taken for them.
    let is_headless = model.is_some_and(|model| model.kind == SequenceChartKind::Map && table[0].first().is_some_and(|name| model.map.atlas().find(name).is_some()));
    if is_headless {
        let width = table.iter().map(Vec::len).max().unwrap_or(0);
        table.insert(0, (0..width).map(|col| if col == 0 { ds.get_raw(0, 0).into() } else { format!("Name {col}") }).collect());
    }
    // For its step to undo; then the rest of the example goes.
    ds.paste_clipboard(0, 0, text)?;
    let new = Datasheet::from_rows("", &table);
    (ds.rows, ds.cols, ds.cells) = (new.rows, new.cols, new.cells);
    ds.recalculate();
    Ok((!has_names || is_headless).then(|| "Type your names over “Name 1”.".into()))
}

/// The cells a formula takes, also while it is half typed.
fn cells_of(ds: &Datasheet, raw: &str) -> BTreeSet<Cell> {
    let Some(formula) = raw.trim().strip_prefix('=') else { return BTreeSet::new() };
    let without_texts = formula.split('"').step_by(2).collect::<Vec<_>>().join("+");
    let without_spaces: String = without_texts.split_whitespace().collect();
    let ranges = without_spaces.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '$' | ':')).filter_map(|word| {
        let (from, to) = word.split_once(':').unwrap_or((word, word));
        let from = a1_to_col_row(from)?;
        Some((from, a1_to_col_row(to).unwrap_or(from)))
    });
    let cells = ranges.flat_map(|((r0, c0), (r1, c1))| {
        let cols = c0.min(c1)..(c0.max(c1) + 1).min(ds.cols);
        (r0.min(r1)..(r0.max(r1) + 1).min(ds.rows)).flat_map(move |row| cols.clone().map(move |col| (row, col)))
    });
    // A formula can name the same cells hundreds of times.
    cells.take(MAX_CELLS).collect()
}

thread_local! {
    static ACTIVE_DATASHEET: RefCell<Option<DatasheetSession>> = const { RefCell::new(None) };
}

#[derive(Serialize)]
pub(crate) struct DatasheetStatePayload {
    ok: bool,
    title: String,
    slide_number: Option<u32>,
    slide_id: u32,
    shape_id: u32,
    committed: bool,
    grid: DatasheetGridSnapshot,
    /// The color of each row in the chart.
    row_rgb: Vec<Option<u32>>,
    parts: Vec<Part>,
    /// The order of the rows, or of the columns, has a meaning, so they are not moved or sorted.
    fixed_rows: bool,
    fixed_cols: bool,
    /// Still the numbers every new chart starts with.
    is_example: bool,
    last: Option<String>,
    link: Option<String>,
    external_edits: Vec<ExternalEditSummary>,
    error: Option<String>,
    /// The cell `error` is about.
    problem: Option<Cell>,
    /// The guessed names that are not confirmed yet; only for a chart that had some when it was opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    guessed: Option<Vec<Cell>>,
    /// Other charts in this deck that still have marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    more_guessed: Option<usize>,
    /// Only for a map.
    #[serde(skip_serializing_if = "Option::is_none")]
    map: Option<MapNames>,
}

/// What the card needs to ask about the names of a map.
#[derive(Serialize)]
struct MapNames {
    /// `countries` or `regions`.
    of: Section,
    /// Those that are not on it.
    unknown: Vec<Unknown>,
    /// What else of the sheet the map does not show.
    note: Option<String>,
    /// Those that are, to choose from, in their order in the alphabet. The first name of each is shown and written.
    names: Vec<&'static [String]>,
}

impl MapNames {
    fn of(model: &SequenceChartModel, ds: &Datasheet) -> Self {
        let mut names: Vec<_> = model.map.atlas().areas.iter().map(|area| &area.names[..]).collect();
        names.sort_by_key(|names| maps::data::plain(&names[0]));
        let of = maps::data::PLACES.iter().find(|place| place.0 == model.map.place).map_or(Section::Countries, |place| place.1);
        let data = extract_series_from_datasheet(ds);
        Self { of, unknown: maps::unknown(model, &data), note: maps::note(model, &data), names }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum DatasheetAnswer {
    State(DatasheetStatePayload),
    Cells { cells: BTreeSet<Cell> },
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum DatasheetAction {
    SetCell {
        row: usize,
        col: usize,
        raw: String,
    },
    PasteClipboard {
        row: usize,
        col: usize,
        text: String,
    },
    Transpose,
    MoveRow {
        from: usize,
        to: usize,
    },
    MoveCol {
        from: usize,
        to: usize,
    },
    SortRows {
        by: usize,
        descending: bool,
    },
    SortCols {
        by: usize,
        descending: bool,
    },
    InsertRow {
        at: usize,
    },
    DeleteRow {
        at: usize,
    },
    InsertCol {
        at: usize,
    },
    DeleteCol {
        at: usize,
    },
    Undo,
    Redo,
    Commit,
    /// The guessed names are right: their marks go, and the chart is saved without them.
    NamesFit,
    /// The right names of areas, each with its row.
    TakeNames {
        names: Vec<(usize, String)>,
    },
    /// This name does not belong on the map, and nobody is asked about it again.
    LeaveOut {
        name: String,
    },
    ResetOverrides,
    /// Changes nothing; the answer is the sheet as it is now.
    Reload,
    /// Changes nothing; the answer is the cells that a formula takes, also while it is typed.
    Cells {
        raw: String,
    },
}

pub(crate) fn open(host: &MacPowerPointHost, slide_id: u32, shape_id: u32) -> Option<DatasheetStatePayload> {
    let resolved_slide = if slide_id == 0 {
        host.active_slide_id().unwrap_or(0)
    } else {
        slide_id
    };
    let pkg = match host.read_slide_package(resolved_slide) {
        Ok(Some(p)) if !p.model.objects.is_empty() => p,
        Ok(_) => {
            write_log_line(&format!(
                "event=open_datasheet_missing slide_id={resolved_slide} shape_id={shape_id}"
            ));
            let is_drawing = host
                .find_slide_by_id(resolved_slide)
                .and_then(|slide| host.find_shape_by_id(&slide, shape_id))
                .is_ok_and(|shape| host.tag_on(&shape, TAG_ELEMENT_ID).is_some());
            crate::note(if is_drawing { DATA_GONE } else { "This slide has no chart yet. Insert one from the Charts menu first." });
            return None;
        }
        Err(err) => {
            write_log_line(&format!(
                "event=open_datasheet_err slide_id={resolved_slide} err=\"{err}\""
            ));
            crate::tell("datasheet", &err);
            return None;
        }
    };
    let report = host
        .reconcile_slide_package(resolved_slide, &pkg.model)
        .unwrap_or_default();
    if !report.is_empty() {
        log_reconcile_once(resolved_slide, &report.edits);
    }
    // Without a shape nobody said which chart, and the first will do. The numbers of another one than that clicked never do.
    let shape = host.find_slide_by_id(resolved_slide).and_then(|slide| host.find_shape_by_id(&slide, shape_id));
    let element_id = shape.ok().and_then(|shape| host.tag_on(&shape, TAG_ELEMENT_ID));
    let Some(target_obj) = pkg.model.objects.iter().find(|o| shape_id == 0 || Some(&o.element_id) == element_id.as_ref()) else {
        write_log_line(&format!("event=open_datasheet_missing slide_id={resolved_slide} shape_id={shape_id} chart={element_id:?}"));
        crate::note(DATA_GONE);
        return None;
    };
    let resolved_element_id = Some(target_obj.element_id.clone());
    let own_edits = report.edits.into_iter().filter(|e| Some(&e.element_id) == resolved_element_id.as_ref()).collect();
    let sheet_name = target_obj.sheet_name.clone();
    let datasheet = sheet_in(&pkg, target_obj).map_err(|err| crate::tell("datasheet", &err)).ok()?;
    let mut session = DatasheetSession {
        slide: host.find_slide_by_id(resolved_slide).ok()?,
        slide_id: resolved_slide,
        shape_id,
        element_id: resolved_element_id,
        sheet_name,
        pkg,
        datasheet,
        external_edits: own_edits,
        steps: Vec::new(),
        last_seen: None,
        last_colors: None,
        last_look: Instant::now(),
        parts: Vec::new(),
        link: None,
        last: None,
        refused: None,
        is_saved: true,
        more_guessed: None,
    };
    if session.model().is_some_and(|model| !model.guessed.is_empty()) {
        session.mark_guessed();
        session.more_guessed = Some(host.guessed_elsewhere(resolved_slide, session.element_id.as_deref().unwrap_or_default()));
    }
    session.find_parts(host);
    let state = session.state(false, None);
    ACTIVE_DATASHEET.with(|cell| {
        *cell.borrow_mut() = Some(session);
    });
    Some(state)
}

pub(crate) fn close() {
    ACTIVE_DATASHEET.set(None);
}

pub(crate) fn action(json: &str) -> Option<DatasheetAnswer> {
    let action: DatasheetAction = serde_json::from_str(json).ok()?;
    ACTIVE_DATASHEET.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let session = borrow.as_mut()?;
        let mut committed = false;
        let mut error = None;
        let mut left_out = None;
        let action = match action {
            DatasheetAction::NamesFit => {
                let _ = session.change(action);
                DatasheetAction::Commit
            }
            DatasheetAction::LeaveOut { name } => {
                (session.is_saved, session.last) = (false, None);
                left_out = Some(maps::data::plain(&name));
                DatasheetAction::Commit
            }
            action => action,
        };
        let is_save = matches!(action, DatasheetAction::Commit);

        match action {
            DatasheetAction::Cells { raw } => return Some(DatasheetAnswer::Cells { cells: cells_of(&session.datasheet, &raw) }),
            DatasheetAction::Reload => {
                with_host(|host| session.find_parts(host));
            }
            DatasheetAction::ResetOverrides => {
                let slide_id = session.slide_id;
                let res = with_host(|host| -> Result<(), HostError> {
                    session.sync_package(host)?;
                    let report = host.reconcile_slide_package(slide_id, &session.pkg.model)?;
                    apply_manual_overrides(&mut session.pkg.model, &report);
                    for obj in &mut session.pkg.model.objects {
                        for s in &mut obj.linked_shapes {
                            s.manual_overrides = Default::default();
                        }
                    }
                    host.write_slide_package(slide_id, &session.pkg)
                });
                match res {
                    Some(Ok(())) => {
                        session.external_edits.clear();
                        committed = true;
                    }
                    Some(Err(err)) => error = Some(crate::reason(&err)),
                    None => error = Some(crate::reason(&HostError::NotConnected)),
                }
            }
            DatasheetAction::Commit if session.is_saved && session.refused.is_some() => committed = true,
            DatasheetAction::Commit => {
                let slide_id = session.slide_id;
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let write_res = with_host(|host| -> Result<(), HostError> {
                    let before = session.sync_package(host)?;
                    session.pkg.meta.updated_at_ms = now_ms;
                    let chart_target = session.object().zip(session.model()).map(|(obj, mut was)| {
                        host.adopt_typed_text(slide_id, &mut was, &obj.linked_shapes);
                        let (model, kept) = match &before {
                            Some(before) => follow(&session.steps, &was, before, &session.datasheet),
                            None => (was.clone(), session.steps.len()),
                        };
                        (obj.element_id.clone(), was, model, kept)
                    });
                    if let Some((eid, was, mut model, kept)) = chart_target {
                        let has_followed = model != was;
                        take_typed(&mut model, &mut session.datasheet);
                        model.guessed = session.datasheet.marked();
                        model.map.left_out.extend(left_out);
                        host.recompile_chart_on_slide(
                            slide_id,
                            &eid,
                            &mut model,
                            &session.datasheet,
                            &mut session.pkg,
                        )?;
                        let step = before.zip(session.model()).filter(|_| has_followed);
                        remember(&mut session.steps, kept, step.map(|(old, after)| Step { cells: old.cells, before: was, after }));
                        session.find_parts(host);
                        Ok(())
                    } else {
                        let _ = host.update_summary_label_if_unmodified(
                            slide_id,
                            &mut session.pkg,
                            &mut session.datasheet,
                        );
                        host.write_slide_package(slide_id, &session.pkg)
                    }
                });
                match write_res {
                    Some(Ok(())) => {
                        committed = true;
                        session.external_edits.clear();
                        (session.last_seen, session.last_colors) = (None, None);
                        session.is_saved = true;
                        write_log_line(&format!(
                            "event=datasheet_committed slide_id={slide_id} rows={} cols={}",
                            session.datasheet.rows, session.datasheet.cols
                        ));
                    }
                    Some(Err(err)) => {
                        error = Some(crate::reason(&err));
                        write_log_line(&format!(
                            "event=datasheet_commit_err slide_id={slide_id} err=\"{err}\""
                        ));
                    }
                    None => {
                        error = Some(crate::reason(&HostError::NotConnected));
                    }
                }
            }
            edit => {
                if session.is_saved {
                    with_host(|host| session.look_at_slide(host));
                }
                session.last = None;
                session.refused = session.change(edit).err();
            }
        }

        let state = session.state(committed, error);
        if is_save {
            session.refused = None;
        }
        Some(DatasheetAnswer::State(state))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use cc_charts::sequence::LabelContentMode;
    use cc_ooxml::persistence::{RectPtBaseline, SlideContainerMeta, SlideModel, FORMAT_VERSION};
    use cc_ooxml::xlsx::XlsxWorkbook;
    use serde_json::json;
    use SequenceChartKind::*;

    pub(crate) const ID: &str = "cc_chart_1";
    const KINDS: [SequenceChartKind; 18] = [
        StackedColumn, StackedBar, Stacked100Column, Stacked100Bar, ClusteredColumn, ClusteredBar, Line, Area, Combo, Waterfall, WaterfallBar, Mekko,
        MekkoAbsolute, Pie, Doughnut, Scatter, Bubble, Gantt,
    ];

    pub(crate) fn chart(kind: SequenceChartKind) -> SequenceChartModel {
        SequenceChartModel::new(ID, kind, RectPtBaseline { left: 40.0, top: 60.0, width: 560.0, height: 360.0 })
    }

    /// The formulas are typed: what comes from anywhere else is text.
    pub(crate) fn sheet(rows: &[&[&str]]) -> Datasheet {
        let texts: Vec<Vec<String>> = rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect();
        let mut ds = Datasheet::from_rows(ID, &texts);
        for (row, cells) in rows.iter().enumerate() {
            cells.iter().enumerate().filter(|(_, cell)| cell.starts_with('=')).for_each(|(col, cell)| ds.set_cell(row, col, *cell));
        }
        saved(&ds)
    }

    /// The sheet as it comes back from the slide.
    fn saved(ds: &Datasheet) -> Datasheet {
        let book = cc_ooxml::xlsx::write_xlsx(&ds.clone().to_xlsx()).unwrap();
        Datasheet::from_xlsx(&cc_ooxml::xlsx::read_xlsx(&book).unwrap())
    }

    pub(crate) fn package(model: &SequenceChartModel, ds: &Datasheet) -> SlideContainerPackage {
        let object = TrackedObject {
            element_id: ID.into(),
            kind: "sequence_chart".into(),
            title: model.title.clone(),
            sheet_name: Some(ID.into()),
            chart_config: Some(serde_json::to_value(model).unwrap()),
            linked_shapes: Vec::new(),
            shape_ids: Vec::new(),
        };
        SlideContainerPackage {
            model: SlideModel { format_version: FORMAT_VERSION, container_id: "slide_1".into(), objects: vec![object] },
            datasheet: XlsxWorkbook::single_sheet(ds.clone().to_xlsx_sheet()),
            meta: SlideContainerMeta::default(),
        }
    }

    /// The open sheet of a chart.
    fn session(slide: &ComDispatch, model: &SequenceChartModel, ds: &Datasheet) -> DatasheetSession {
        DatasheetSession {
            slide: slide.clone(),
            slide_id: 256,
            shape_id: 7,
            element_id: Some(ID.into()),
            sheet_name: Some(ID.into()),
            pkg: package(model, ds),
            datasheet: saved(ds),
            external_edits: Vec::new(),
            steps: Vec::new(),
            last_seen: None,
            last_colors: None,
            last_look: Instant::now(),
            parts: Vec::new(),
            link: None,
            last: None,
            refused: None,
            is_saved: true,
            more_guessed: None,
        }
    }

    pub(crate) fn with_session<T>(model: &SequenceChartModel, ds: &Datasheet, run: impl FnOnce(DatasheetSession) -> T) -> T {
        with_fake(None, &[("SlideIndex", 3)], |slide| run(session(slide, model, ds))).1
    }

    /// What the panel gets after a change, as JSON.
    pub(crate) fn after(session: &mut DatasheetSession, action: serde_json::Value) -> serde_json::Value {
        session.last = None;
        session.refused = session.change(serde_json::from_value(action).unwrap()).err();
        serde_json::to_value(session.state(false, None)).unwrap()
    }

    fn type_in(row: usize, col: usize, raw: &str) -> serde_json::Value {
        json!({ "action": "set_cell", "row": row, "col": col, "raw": raw })
    }

    fn paste(row: usize, col: usize, text: &str) -> serde_json::Value {
        json!({ "action": "paste_clipboard", "row": row, "col": col, "text": text })
    }

    /// The parts of a chart as if each shape had its place in the list as its id.
    fn drawn_parts(model: &SequenceChartModel, ds: &Datasheet) -> (Vec<String>, Vec<Part>) {
        let compiled = compile_sequence_chart(model, &extract_series_from_datasheet(ds), None);
        let ids: Vec<String> = compiled.fallback_geometry_shapes.iter().chain(&compiled.overlay_shapes).map(|s| s.cc_shape_id.clone()).collect();
        let shapes = ids.iter().zip(1..).map(|(id, shape_id)| (id.as_str(), shape_id));
        let parts = parts_of(ID, ds, shapes);
        (ids, parts)
    }

    /// The starter sheet with an empty row between two others and a total below, as far as it has none.
    fn with_odd_rows(kind: SequenceChartKind) -> Datasheet {
        let mut ds = saved(&starter_datasheet(ID, kind));
        ds.insert_row(2);
        let last = ds.cells.keys().last().unwrap().0;
        if kind != Gantt && ds.get_raw(last, 0) != "Total" {
            ds.set_cell(last + 1, 0, "Total");
            ds.set_cell(last + 1, 1, format!("=SUM(B2:B{})", last + 1));
        }
        ds
    }

    #[test]
    fn each_part_knows_its_cell() {
        for (kind, is_odd) in KINDS.into_iter().flat_map(|kind| [(kind, false), (kind, true)]) {
            let model = SequenceChartModel { label_content: LabelContentMode::Value, ..chart(kind) };
            let what = format!("{kind:?}, with odd rows: {is_odd}");
            let ds = if is_odd { with_odd_rows(kind) } else { saved(&starter_datasheet(ID, kind)) };
            let (ids, parts) = drawn_parts(&model, &ds);
            assert!(!parts.is_empty(), "{what}");
            let cells: BTreeSet<_> = parts.iter().map(|part| (part.row, part.col)).collect();
            assert_eq!(cells.len(), parts.len(), "one shape for each cell: {what}");

            // Every number of the chart has its part, and nothing else has one.
            let is_series = |row: usize| row > 0 && !["", "Total"].contains(&ds.get_raw(row, 0));
            let mut wanted = BTreeSet::new();
            for row in (1..ds.rows).filter(|row| is_series(*row) || kind == Gantt) {
                let numbers = (1..ds.cols).filter(|col| matches!(ds.get_eval(row, *col), EvalValue::Number(v) if v != 0.0)).map(|col| (row, Some(col)));
                match kind {
                    Gantt if !ds.get_raw(row, 3).is_empty() => drop(wanted.insert((row, Some(3)))),
                    Gantt => {}
                    // A double-click on a point goes to its first number.
                    Scatter | Bubble => drop(wanted.insert((row, Some(1)))),
                    // The areas lie over each other, so their numbers say which one was meant.
                    Area => wanted.extend(numbers.chain([(row, None)])),
                    _ => wanted.extend(numbers),
                }
            }
            assert_eq!(cells, wanted, "{what}");

            // Where a number stands on its bar or at its dot, it is the one in the cell.
            let compiled = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
            let mut checked = 0;
            // The columns of a 100% chart show shares, and the text of a point is not its first number.
            for Part { shape_id, row, col, .. } in parts.iter().filter(|_| !matches!(kind, Stacked100Column | Stacked100Bar | Scatter | Bubble)) {
                let (Some(col), bar) = (col, &ids[*shape_id as usize - 1]) else { continue };
                let id = match bar.split_once("_fb_mk_") {
                    Some((_, dot)) => format!("{ID}_lbl_{}", dot.replace('_', "_c")),
                    None if kind.is_pie() => format!("{}_c0", bar.replace("_fb_", "_lbl_")),
                    None => bar.replace("_fb_", "_lbl_"),
                };
                let Some(label) = compiled.overlay_shapes.iter().find(|s| s.cc_shape_id == id) else { continue };
                let EvalValue::Number(value) = ds.get_eval(*row, *col) else { panic!("{what}: no number for {id}") };
                assert!(label.text.as_ref().unwrap().contains(&model.format_value(value)), "{what}: {id} is {:?}", label.text);
                checked += 1;
            }
            assert!(checked > 1 || matches!(kind, Stacked100Column | Stacked100Bar | Scatter | Bubble | Gantt), "{what}: {checked}");
        }
    }

    #[test]
    fn a_name_on_the_slide_has_its_cell() {
        for (kind, has_legend) in KINDS.into_iter().flat_map(|kind| [(kind, false), (kind, true)]) {
            let mut model = chart(kind);
            model.legend = has_legend.then(Default::default);
            let ds = saved(&starter_datasheet(ID, kind));
            let compiled = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
            let ids = drawn_parts(&model, &ds).0;
            let parts = names_of(&model, &ds, ids.iter().map(String::as_str).zip(1..));
            let (mut rows, mut cols) = (0, 0);
            for part in &parts {
                let id = &ids[part.shape_id as usize - 1];
                let text = compiled.overlay_shapes.iter().find(|s| &s.cc_shape_id == id).and_then(|s| s.text.clone()).unwrap_or_default();
                let name = ds.get_raw(part.row, part.col.unwrap());
                assert!(!name.is_empty() && text.contains(name.trim()), "{kind:?}: {id} says {text:?}, the cell {name:?}");
                if part.row == 0 { cols += 1 } else { rows += 1 }
            }
            if matches!(kind, StackedColumn | StackedBar | ClusteredColumn | Line) {
                assert!(rows > 0 && cols > 0, "{kind:?} {has_legend}: {rows} {cols}");
            }
        }
    }

    #[test]
    fn guessed_cells_stay_marked_until_confirmed_or_typed_over() {
        let mut model = chart(StackedColumn);
        model.guessed = vec![(0, 1), (1, 0)];
        with_session(&model, &starter_datasheet(ID, StackedColumn), |mut session| {
            let none = after(&mut session, json!({ "action": "reload" }));
            assert!(none.get("guessed").is_none() && none.get("more_guessed").is_none());
            session.more_guessed = Some(3);
            session.mark_guessed();
            let typed = after(&mut session, json!({ "action": "set_cell", "row": 1, "col": 0, "raw": "Japan" }));
            assert_eq!((&typed["guessed"], &typed["more_guessed"]), (&json!([[0, 1]]), &json!(3)));
            assert_eq!(after(&mut session, json!({ "action": "undo" }))["guessed"], json!([[0, 1], [1, 0]]));
            assert_eq!(after(&mut session, json!({ "action": "names_fit" }))["guessed"], json!([]));
        });
    }

    #[test]
    fn a_map_asks_about_the_names_that_are_not_on_it() {
        let mut model = chart(SequenceChartKind::Map);
        model.map.place = "europe".into();
        let ds = sheet(&[&["Country", "Share"], &["Germany", "62"], &["Swizerland", "66"], &["Nordics", "61"], &["Itlay", "37"], &["FR", "48"]]);
        with_session(&model, &ds, |mut session| {
            let state = after(&mut session, json!({ "action": "reload" }));
            assert_eq!(state["map"]["of"], "countries");
            let row = |row: usize, typed: &str, meant: Option<&str>| json!({ "row": row, "typed": typed, "meant": meant });
            assert_eq!(state["map"]["unknown"], json!([row(2, "Swizerland", Some("Switzerland")), row(3, "Nordics", None), row(4, "Itlay", Some("Italy"))]));
            let state = after(&mut session, json!({ "action": "take_names", "names": [[2, "Switzerland"], [4, "Italy"]] }));
            assert_eq!((&state["map"]["unknown"], &state["last"]), (&json!([row(3, "Nordics", None)]), &json!("2 names changed")));
            assert_eq!(after(&mut session, json!({ "action": "undo" }))["map"]["unknown"].as_array().unwrap().len(), 3, "one step");
            assert_eq!(after(&mut session, json!({ "action": "take_names", "names": [[2, "Switzerland"]] }))["last"], "Swizerland → Switzerland");
            let colors: Vec<_> = row_colors(&model, &session.datasheet).iter().map(Option::is_some).collect();
            assert_eq!(colors, [false, true, true, false, false, true]);
            assert_eq!(parts_of_map(&model, &session.datasheet, [("cc_chart_1_fb_aCH", 41), ("cc_chart_1_fb_aPL", 42), ("cc_chart_1_fb_aFR#2", 43)].into_iter()), [(41, 2), (43, 5)].map(|(shape_id, row)| Part { shape_id, row, col: Some(1), arc: None }));
        });
        let state = with_session(&chart(StackedColumn), &ds, |session| serde_json::to_value(session.state(false, None)).unwrap());
        assert!(state.get("map").is_none(), "any other chart takes every name");
    }

    #[test]
    fn a_list_without_headings_keeps_its_first_country() {
        let mut model = chart(SequenceChartKind::Map);
        model.map.place = "europe".into();
        with_session(&model, &maps::starter("europe"), |mut session| {
            let state = after(&mut session, paste(0, 0, "Germany\t62\nFrance\t48\n"));
            for (row, cells) in [["Country", "Name 1"], ["Germany", "62"], ["France", "48"]].into_iter().enumerate() {
                assert_eq!([0, 1].map(|col| &state["grid"]["raw_grid"][row][col]), cells.map(|cell| json!(cell)).each_ref(), "row {row}");
            }
            assert_eq!((&state["last"], &state["map"]["note"]), (&json!("Type your names over “Name 1”."), &json!(null)));
            after(&mut session, json!({ "action": "undo" }));
            let state = after(&mut session, paste(0, 0, "Country\t2025\nFrance\t48\nFR\t5\n"));
            assert_eq!(state["grid"]["raw_grid"][0][1], "2025");
            assert_eq!((&state["last"], &state["map"]["note"]), (&json!(null), &json!("France has more than one row. The last one counts.")));
        });
    }

    #[test]
    fn a_change_that_takes_a_country_off_the_map_says_so_at_once() {
        let mut model = chart(SequenceChartKind::Map);
        (model.map.place, model.map.view) = ("europe".into(), maps::MapView::Size);
        with_session(&model, &sheet(&[&["Country", "Sales"], &["Italy", "55"], &["Spain", "50"]]), |mut session| {
            assert_eq!(after(&mut session, type_in(1, 1, "-12"))["last"], "Italy Sales: 55 → -12. Italy has no size above zero, so it is not drawn.");
            assert_eq!(after(&mut session, type_in(2, 1, "60"))["last"], "Spain Sales: 50 → 60", "said once");
        });
    }

    #[test]
    fn an_open_sheet_follows_a_map_to_another_kind_and_another_color() {
        let (mut model, data) = (chart(SequenceChartKind::Map), extract_series_from_datasheet(&maps::starter("europe")));
        model.map.place = "europe".into();
        let look = |model: &SequenceChartModel| look_of(&crate::chart_host::series_colors(model, &compile_sequence_chart(model, &data, None)), &crate::maps::options(model));
        let before = look(&model);
        assert_eq!(before, look(&model));
        model.map.view = maps::MapView::Tiles;
        let tiles = look(&model);
        assert_ne!(before, tiles);
        model.highlight = Some(cc_charts::highlight::Highlight::Series(1));
        assert_ne!(tiles, look(&model));
    }

    #[test]
    fn a_name_that_is_left_out_is_kept_with_the_map() {
        let mut model = chart(SequenceChartKind::Map);
        (model.map.place, model.title) = ("spain".into(), maps::starter_title("spain").into());
        let ds = sheet(&[&["Region", "Share"], &["Madrid", "62"], &["The North", "61"]]);
        with_fake(None, crate::pull::tests::SLIDE, |app| {
            let _closes = Closes;
            crate::art::tests::fake_says(crate::pull::tests::SLIDE, crate::pull::tests::PLAN);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            ACTIVE_DATASHEET.set(Some(session(app, &model, &ds)));
            let state = serde_json::to_value(action(r#"{"action":"leave_out","name":"The North"}"#).unwrap()).unwrap();
            crate::ACTIVE_HOST.set(None);
            assert_eq!((&state["error"], &state["committed"], &state["map"]["unknown"]), (&json!(null), &json!(true), &json!([])));
            assert_eq!(state["title"], "Sales by region", "numbers of its own are not called made up");
        });
    }

    #[test]
    fn a_title_calls_only_the_numbers_it_came_with_made_up() {
        for kind in [SequenceChartKind::Map, ForestPlot, KaplanMeier] {
            let (mut model, mut ds) = (chart(kind), starter_datasheet(ID, kind));
            if kind == SequenceChartKind::Map {
                (model.map.place, model.title, ds) = ("spain".into(), maps::starter_title("spain").into(), maps::starter("spain"));
            }
            let new = model.title.clone();
            assert!(new.contains(" (made-up "), "{new}");
            unmark_title(&mut model, &ds);
            assert_eq!(model.title, new, "still the example");
            ds.set_cell(1, 1, "7");
            unmark_title(&mut model, &ds);
            assert!(!model.title.contains("made-up") && model.title.len() > 10, "{}", model.title);
            model.title = "My guess (made-up numbers)".into();
            unmark_title(&mut model, &ds);
            assert_eq!(model.title, "My guess (made-up numbers)");
        }
    }

    #[test]
    fn the_made_up_numbers_of_a_ready_made_slide_are_an_example_too() {
        let charts: Vec<_> = slides::charts().collect();
        assert!(charts.iter().any(|(_, data)| !data.is_empty()));
        for (kind, data) in charts {
            let mut ds = saved(&slides::datasheet(ID, kind, data));
            assert!(is_example(&chart(kind), &ds), "{kind:?}: {data:?}");
            ds.set_cell(1, 1, "4321");
            assert!(!is_example(&chart(kind), &ds), "{kind:?}: {data:?}");
        }
    }

    #[test]
    fn a_new_map_is_an_example_of_its_own_place() {
        let mut model = chart(SequenceChartKind::Map);
        model.map.place = "spain".into();
        assert!(is_example(&model, &saved(&maps::starter("spain"))));
        assert!(!is_example(&model, &saved(&maps::starter("germany"))));
    }

    #[test]
    fn a_part_of_another_chart_or_no_number_has_no_cell() {
        let ds = saved(&starter_datasheet(ID, StackedColumn));
        let ids = ["cc_chart_10_fb_s0_c0", "cc_chart_2_fb_s0_c0", "cc_chart_1_lbl_s0_c0", "cc_chart_1_frame", "cc_chart_1_fb_s1003_c0", "cc_chart_1_fb_line_s0_1", "cc_chart_1_deco_3_txt"];
        assert_eq!(parts_of(ID, &ds, ids.into_iter().zip(1..)), []);
    }

    #[test]
    fn the_slide_says_which_shape_a_part_is_and_where_the_numbers_come_from() {
        let link = r#"{"path":"/Data/Sales 2026.xlsx","sheet":"Data","cells":"Data!A1:E6","is_turned":false,"hash":1}"#;
        with_session(&chart(StackedColumn), &starter_datasheet(ID, StackedColumn), |mut session| {
            let host = fake_host(&session.slide);
            fake_says(&[("Count", 1), ("Id", 41)], &[("CC_SHAPE_ID", "cc_chart_1_fb_s1_c2")]);
            session.find_parts(&host);
            assert_eq!((session.parts.as_slice(), &session.link), (&[Part { shape_id: 41, row: 2, col: Some(3), arc: None }][..], &None));
            fake_says(&[("Count", 1), ("Id", 41)], vec![("CC_SHAPE_ID", "cc_chart_1_frame"), ("CC_SOURCE", link)].leak());
            session.find_parts(&host);
            assert_eq!((session.parts.as_slice(), session.link.as_deref()), (&[][..], Some("From Sales 2026.xlsx, Data!A1:E6")));
        });
    }

    #[test]
    fn a_slice_says_which_part_of_its_circle_it_is() {
        for (kind, is_full) in [(Pie, true), (Doughnut, false)] {
            with_session(&chart(kind), &sheet(&[&["", "2025"], &["A", "50"], &["B", "25"], &["C", "25"]]), |mut session| {
                let host = fake_host(&session.slide);
                fake_says(&[("Count", 1), ("Id", 41)], &[("CC_SHAPE_ID", "cc_chart_1_fb_s1")]);
                session.find_parts(&host);
                let part = serde_json::to_value(session.state(false, None)).unwrap()["parts"][0].clone();
                assert_eq!((&part["row"], &part["arc"]["start_deg"], &part["arc"]["end_deg"]), (&json!(2), &json!(90.0), &json!(180.0)), "{kind:?}");
                assert_eq!(part["arc"]["hole"] == json!(0.0), is_full, "{kind:?}");
            });
        }
    }

    #[test]
    fn while_cells_move_no_part_has_a_wrong_one() {
        with_session(&chart(StackedColumn), &starter_datasheet(ID, StackedColumn), |mut session| {
            let part = Part { shape_id: 41, row: 2, col: Some(3), arc: None };
            session.parts = vec![part.clone()];
            assert_eq!(after(&mut session, type_in(2, 3, "7"))["parts"], json!([{ "shape_id": 41, "row": 2, "col": 3 }]), "nothing moved");
            for action in ["undo", "transpose"].map(|name| json!({ "action": name })).into_iter().chain([json!({ "action": "insert_row", "at": 1 }), json!({ "action": "delete_col", "at": 1 })]) {
                session.parts = vec![part.clone()];
                assert_eq!(after(&mut session, action.clone())["parts"], json!([]), "{action}");
            }
            session.parts = vec![part.clone()];
            after(&mut session, paste(1, 1, &"1\t2\n".repeat(50_001)));
            assert_eq!(session.parts, [part], "not taken, and so not drawn again");
        });
    }

    #[test]
    fn rows_have_the_colors_of_the_chart() {
        for kind in KINDS {
            let (mut model, ds) = (chart(kind), with_odd_rows(kind));
            for is_highlighted in [false, true] {
                model.highlight = is_highlighted.then_some(cc_charts::highlight::Highlight::Series(1));
                let shapes = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None).fallback_geometry_shapes;
                let (ids, parts) = drawn_parts(&model, &ds);
                let colors = row_colors(&model, &ds);
                assert_eq!(colors.len(), ds.rows, "{kind:?}");
                for (row, color) in colors.iter().enumerate() {
                    let own: Vec<_> = parts.iter().filter(|part| part.row == row).filter_map(|part| shapes.iter().find(|s| s.cc_shape_id == ids[part.shape_id as usize - 1])).collect();
                    match color {
                        Some(rgb) => assert!(own.iter().any(|s| s.fill_rgb.or(s.line_rgb) == Some(*rgb)), "{kind:?}, row {row}"),
                        None => assert!(own.is_empty(), "{kind:?}, row {row}: {own:?}"),
                    }
                }
            }
        }
        // A row alone in a waterfall is green, red and grey, and has no color of its own.
        let ds = sheet(&[&["", "Base", "Price", "Cost", "Net"], &["Total sales", "100", "20", "-30", "="]]);
        assert_eq!(row_colors(&chart(Waterfall), &ds), [None; 6]);
    }

    #[test]
    fn a_new_chart_is_an_example_until_the_first_change() {
        for kind in KINDS {
            with_session(&chart(kind), &starter_datasheet(ID, kind), |mut session| {
                assert_eq!(serde_json::to_value(session.state(false, None)).unwrap()["is_example"], true, "{kind:?}");
                assert_eq!(after(&mut session, type_in(1, 1, "12"))["is_example"], false, "{kind:?}");
                assert_eq!(after(&mut session, json!({ "action": "undo" }))["is_example"], true, "{kind:?}");
                assert_eq!(after(&mut session, json!({ "action": "insert_row", "at": 1 }))["is_example"], false, "{kind:?}");
            });
        }
    }

    #[test]
    fn the_first_paste_takes_the_example_away() {
        with_session(&chart(StackedColumn), &starter_datasheet(ID, StackedColumn), |mut session| {
            let example = session.datasheet.cells.clone();
            // The names are above and beside the numbers. Where the click was does not count.
            let state = after(&mut session, paste(3, 2, "\tNorth\tSouth\nBikes\t1.234,56\t\nBoats\t5\t-\n"));
            let grid = [["", "North", "South", ""], ["Bikes", "1.234,56", "", ""], ["Boats", "5", "-", ""], [""; 4], [""; 4], [""; 4]];
            assert_eq!(state["grid"]["raw_grid"], json!(grid));
            assert_eq!(state["grid"]["display_grid"][1][1], "1234.56");
            assert_eq!([&state["is_example"], &state["last"], &state["error"]], [&json!(false), &json!(null), &json!(null)]);
            let state = after(&mut session, json!({ "action": "undo" }));
            assert_eq!((&session.datasheet.cells, &state["is_example"], &state["last"]), (&example, &json!(true), &json!(null)), "one step brings all back");
            assert_eq!(state["grid"]["can_undo"], false);

            // Only numbers: a chart without names shows nothing.
            let state = after(&mut session, paste(0, 0, "2024\t10\t–\n2025\t(12)\t30\n"));
            let grid = [["", "Name 1", "Name 2", "Name 3"], ["Name 1", "2024", "10", "–"], ["Name 2", "2025", "(12)", "30"], [""; 4], [""; 4], [""; 4]];
            assert_eq!(state["grid"]["raw_grid"], json!(grid));
            assert_eq!(state["last"], "Type your names over “Name 1”.");
            assert_eq!(extract_series_from_datasheet(&session.datasheet).series.len(), 2);
            after(&mut session, json!({ "action": "undo" }));

            // Nothing in it, or too much of it: the example stays.
            for (text, error) in [("", json!(null)), ("\t\t\n\t\t\n", json!(null)), (&"1\t2\n".repeat(50_001), json!("This table is too large. A sheet takes up to 50000 rows."))] {
                let state = after(&mut session, paste(0, 0, text));
                assert_eq!((&state["error"], &state["is_example"], &state["grid"]["can_undo"]), (&error, &json!(true), &json!(false)));
            }
        });
        // Names on one side only are names.
        for text in ["FY25\tFY26\n1\t2\n", "Bikes\t1\nBoats\t2\n"] {
            with_session(&chart(Pie), &starter_datasheet(ID, Pie), |mut session| {
                let first = text.split(['\t', '\n']).next().unwrap();
                assert_eq!(after(&mut session, paste(2, 2, text))["grid"]["raw_grid"][0][0], first);
            });
        }
    }

    #[test]
    fn a_later_paste_goes_to_the_cell() {
        let ds = sheet(&[&["", "FY25", "FY26"], &["US", "10", "20"], &["EU5", "30", "40"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let state = after(&mut session, paste(1, 2, "21\n=C2*2\n"));
            assert_eq!([(0, 1), (1, 1), (1, 2), (2, 1)].map(|(row, col)| session.datasheet.get_raw(row, col)), ["FY25", "10", "21", "30"]);
            assert_eq!((&state["grid"]["display_grid"][2][2], &state["last"]), (&json!("=C2*2"), &json!("2 numbers changed")), "only what is typed is a formula");
            let state = after(&mut session, paste(0, 0, &"1\t2\n".repeat(50_001)));
            assert_eq!((&state["error"], &state["problem"]), (&json!("This table is too large. A sheet takes up to 50000 rows."), &json!(null)));
            // The save comes 16 ms later, and nobody has read it by then.
            let state = serde_json::to_value(session.state(true, None)).unwrap();
            assert_eq!((&state["committed"], &state["error"]), (&json!(true), &json!("This table is too large. A sheet takes up to 50000 rows.")));
        });
    }

    #[test]
    fn a_formula_that_cannot_work_changes_nothing() {
        let ds = sheet(&[&["", "FY25", "FY26"], &["US", "10", "20"], &["EU5", "30", "=B3+5"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let before = session.datasheet.cells.clone();
            let texts = [
                ("=B2/0", "This formula divides by zero. Nothing was changed."),
                ("=C2+1", "This formula needs the number of its own cell. Nothing was changed."),
                ("=SUMME(B2:B3)", "This formula uses a word that is not known here. SUM, AVERAGE, MIN, MAX and COUNT work. Nothing was changed."),
                ("=SUM(B2:B3", "This formula does not work. Write it like =SUM(B2:B4) or =B2+C3, with cells that hold numbers. Nothing was changed."),
                ("= A2 * 2", "This formula does not work. Write it like =SUM(B2:B4) or =B2+C3, with cells that hold numbers. Nothing was changed."),
            ];
            for (raw, why) in texts {
                let state = after(&mut session, type_in(1, 2, raw));
                assert_eq!([&state["error"], &state["problem"], &state["ok"], &state["last"]], [&json!(why), &json!([1, 2]), &json!(false), &json!(null)], "{raw}");
                assert_eq!((&session.datasheet.cells, &state["grid"]["can_undo"]), (&before, &json!(false)), "{raw}");
            }
            // The save that follows says it again, unless something worse happened.
            assert_eq!(serde_json::to_value(session.state(true, None)).unwrap()["problem"], json!([1, 2]));
            let state = serde_json::to_value(session.state(false, Some("Not saved.".into()))).unwrap();
            assert_eq!([&state["error"], &state["problem"]], [&json!("Not saved."), &json!(null)]);

            for (raw, shown) in [("=SUM(B2:B3)", "40"), ("=", "="), ("1.234,5", "1234.5"), ("#N/A", "#N/A")] {
                let state = after(&mut session, type_in(1, 2, raw));
                assert_eq!([&state["error"], &state["problem"], &state["grid"]["display_grid"][1][2]], [&json!(null), &json!(null), &json!(shown)]);
            }
        });
    }

    #[test]
    fn a_date_that_a_plan_cannot_read_changes_nothing() {
        let ds = sheet(&[&["Activity", "Type", "Start", "End", "Label", "Owner"], &["Build", "Bar", "2026-04-01", "2026-05-31", "Code", "Ann"]]);
        with_session(&chart(Gantt), &ds, |mut session| {
            let before = session.datasheet.cells.clone();
            let why = json!("A plan cannot read this date. Write it like 2026-04-01. Nothing was changed.");
            for (col, raw) in [(2, "32 Foo 2026"), (3, "31.05.2026"), (3, "2026-02-30"), (2, "20260401")] {
                let state = after(&mut session, type_in(1, col, raw));
                assert_eq!([&state["error"], &state["problem"]], [&why, &json!([1, col])], "{raw}");
                assert_eq!(session.datasheet.cells, before, "{raw}");
            }
            // All that the plan reads, what stands for no date, and what stands in another column.
            let taken = [(1, 2, " 2026-04-02 "), (1, 2, "46120"), (1, 3, "=C2+30"), (1, 3, ""), (1, 3, "–"), (1, 3, "TBD"), (1, 4, "soon"), (1, 5, "soon"), (0, 2, "From")];
            for (row, col, raw) in taken {
                assert_eq!(after(&mut session, type_in(row, col, raw))["error"], json!(null), "{raw}");
            }
        });
        // Only a plan has dates.
        with_session(&chart(StackedColumn), &ds, |mut session| assert_eq!(after(&mut session, type_in(1, 2, "soon"))["error"], json!(null)));
    }

    #[test]
    fn the_line_says_what_changed() {
        let ds = sheet(&[&["", "FY26", "FY27E"], &["US", "100", "200"], &[], &["EU5", "200", "240"], &["Total", "=SUM(B2:B4)", "=SUM(C2:C4)"]]);
        let mut model = chart(StackedColumn);
        with_session(&model, &ds, |mut session| {
            let mut says = |action| after(&mut session, action)["last"].clone();
            assert_eq!(says(type_in(3, 2, "255")), "EU5 FY27E: $240M → $255M", "as the chart writes it");
            assert_eq!(says(json!({ "action": "undo" })), "EU5 FY27E: $255M → $240M");
            assert_eq!(says(paste(1, 1, "1\t2\n\n")), "2 numbers changed");
            assert_eq!(says(paste(1, 1, "7\t8\n\t\n9\t240\n")), "3 numbers changed");
            assert_eq!(says(type_in(3, 0, "Europe")), json!(null), "a name");
            assert_eq!(says(json!({ "action": "insert_row", "at": 1 })), json!(null), "a new row");
            assert_eq!(says(type_in(1, 0, "Japan")), json!(null), "its name");
            assert_eq!(says(type_in(1, 2, "5")), "Japan FY27E: $0M → $5M");
            assert_eq!(says(type_in(5, 1, "9999")), json!(null), "no number of the chart");
            assert_eq!(says(json!({ "action": "delete_row", "at": 1 })), json!(null));
            for action in ["transpose", "undo", "redo"] {
                assert_eq!(says(json!({ "action": action })), json!(null), "the same numbers, turned: {action}");
            }
        });
        (model.decimals, model.decimal_comma) = (1, true);
        with_session(&model, &ds, |mut session| {
            assert_eq!(after(&mut session, type_in(3, 2, "1255.25"))["last"], "EU5 FY27E: $240,0M → $1.255,3M");
        });
    }

    #[test]
    fn a_word_is_told_as_it_is_and_not_as_a_zero() {
        let ds = sheet(&[&["Product", "Growth", "Margin", "Group"], &["Alpha", "1", "2", "Core"], &["Beta", "3", "4", "n/a"]]);
        with_session(&chart(Scatter), &ds, |mut session| {
            let mut says = |action| after(&mut session, action)["last"].clone();
            assert_eq!(says(type_in(1, 3, "9")), "Alpha Group: Core → 9");
            assert_eq!(says(type_in(1, 3, "Core")), "Alpha Group: 9 → Core");
            assert_eq!(says(type_in(1, 3, "Retail")), json!(null), "a name for another");
            assert_eq!(says(type_in(2, 3, "5")), "Beta Group: n/a → 5");
        });
    }

    #[test]
    fn the_cells_of_a_formula() {
        let ds = sheet(&[&["", "FY25", "FY26"], &["US", "10", "20"], &["EU5", "30", "40"], &["Japan", "5", "6"]]);
        let cells = |raw: &str| cells_of(&ds, raw).into_iter().collect::<Vec<_>>();
        assert_eq!(cells("=SUM(B2:B4)"), [(1, 1), (2, 1), (3, 1)]);
        assert_eq!(cells("=sum( $B$2 : B3 , c4)"), [(1, 1), (2, 1), (3, 2)]);
        assert_eq!(cells("=B2+C3"), [(1, 1), (2, 2)]);
        for (half, wanted) in [("=SUM(B2:B4", 3), ("=SUM(B2:B", 1), ("=SUM(B2:", 1), ("=B2+", 1), ("=SUM(", 0), ("=", 0), ("B2", 0), ("12", 0), ("=\"B2\"", 0), ("=B0+Z99", 0)] {
            assert_eq!(cells(half).len(), wanted, "{half}");
        }
        assert_eq!(cells(&format!("=SUM({})", vec!["A1:XFD1048576"; 500].join(","))).len(), ds.rows * ds.cols, "no more than there are");
    }

    /// The sheet in the panel must not outlive the fake PowerPoint, also when a test fails.
    struct Closes;
    impl Drop for Closes {
        fn drop(&mut self) {
            close();
        }
    }

    #[test]
    fn asking_for_the_cells_of_a_formula_reads_no_slide() {
        let (calls, answer) = with_fake(None, &[], |slide| {
            let _closes = Closes;
            let open = session(slide, &chart(StackedColumn), &starter_datasheet(ID, StackedColumn));
            ACTIVE_DATASHEET.set(Some(open));
            serde_json::to_value(action(r#"{"action":"cells","row":5,"col":3,"raw":"=SUM(D2:D3)"}"#).unwrap()).unwrap()
        });
        assert_eq!(answer, json!({ "cells": [[1, 3], [2, 3]] }));
        assert_eq!(calls, []);
    }

    #[test]
    fn a_change_that_was_not_taken_draws_nothing_and_is_named_once() {
        with_fake(None, &[], |slide| {
            let _closes = Closes;
            ACTIVE_DATASHEET.set(Some(session(slide, &chart(StackedColumn), &sheet(&[&["", "FY25"], &["US", "10"]]))));
            // Without PowerPoint, whoever wants to write to the slide hears so.
            let says = |json: serde_json::Value| {
                let state = serde_json::to_value(action(&json.to_string()).unwrap()).unwrap();
                (state["committed"] == true, state["error"].as_str().unwrap_or_default().split('.').next().unwrap().to_string())
            };
            let (wrong, save) = (type_in(1, 1, "=1/0"), json!({ "action": "commit" }));
            assert_eq!(says(wrong.clone()), (false, "This formula divides by zero".into()));
            assert_eq!(says(save.clone()), (true, "This formula divides by zero".into()), "the panel saves 16 ms after every change");
            let (is_saved, no_powerpoint) = says(save.clone());
            assert!(!is_saved && no_powerpoint.contains("PowerPoint"), "Save Now draws: {no_powerpoint}");
            // What is not saved yet is not forgotten.
            assert_eq!(says(type_in(1, 1, "12")), (false, String::new()));
            assert_eq!(says(wrong).0, false);
            assert_eq!(says(save), (false, no_powerpoint));
        });
    }

    #[test]
    fn the_sheet_says_which_chart_it_belongs_to() {
        let mut model = chart(StackedColumn);
        for (title, name) in [("Revenue by region ", "Revenue by region"), ("", "Chart")] {
            model.title = title.into();
            let state = with_session(&model, &starter_datasheet(ID, StackedColumn), |session| serde_json::to_value(session.state(false, None)).unwrap());
            assert_eq!([&state["title"], &state["slide_number"]], [&json!(name), &json!(3)]);
        }
    }

    #[test]
    fn a_state_has_all_that_the_card_shows() {
        // For the pictures of the Swift side.
        let folder = std::env::var("CC_SHEETS_JSON").ok();
        let state_of = |name: &str, title: &str, kind: SequenceChartKind, ds: &Datasheet, (row, col, raw): (usize, usize, &str), link: Option<&str>| {
            let model = SequenceChartModel { title: title.into(), ..chart(kind) };
            let state = with_session(&model, ds, |mut session| {
                session.parts = drawn_parts(&model, &session.datasheet).1;
                session.link = link.map(String::from);
                if raw.is_empty() { serde_json::to_value(session.state(false, None)).unwrap() } else { after(&mut session, type_in(row, col, raw)) }
            });
            if let Some(folder) = &folder {
                std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string_pretty(&state).unwrap()).unwrap();
            }
            state
        };
        let example = state_of("new_chart_example", "Stacked Column", StackedColumn, &starter_datasheet(ID, StackedColumn), (0, 0, ""), None);
        assert_eq!((&example["is_example"], &example["last"], &example["link"]), (&json!(true), &json!(null), &json!(null)));

        let ds = sheet(&[
            &["$M", "FY24", "FY25", "FY26E", "FY27E"],
            &["US", "290", "360", "430", "510"],
            &["EU5", "185", "200", "225", "240"],
            &[],
            &["Japan", "70", "85", "95", "120"],
            &["Rest of world", "40", "45", "60", "80"],
            &["Total", "=SUM(B2:B6)", "=SUM(C2:C6)", "=SUM(D2:D6)", "=SUM(E2:E6)"],
        ]);
        let stacked = state_of("stacked_total_and_empty_row", "Net sales by region", StackedColumn, &ds, (2, 4, "255"), Some("From Sales 2026.xlsx, Data!A1:E7"));
        assert_eq!((&stacked["is_example"], &stacked["last"]), (&json!(false), &json!("EU5 FY27E: $240M → $255M")));
        let has_color: Vec<bool> = stacked["row_rgb"].as_array().unwrap().iter().map(|rgb| !rgb.is_null()).collect();
        assert_eq!(has_color, [false, true, true, false, true, true, false]);
        assert_eq!(stacked["parts"].as_array().unwrap().len(), 16);

        let plan = state_of("plan", "Launch plan", Gantt, &starter_datasheet(ID, Gantt), (1, 4, "2026-07-10"), None);
        assert_eq!((&plan["last"], &plan["parts"][0]["col"]), (&json!(null), &json!(3)));
    }

    #[test]
    fn saving_one_chart_sheet_keeps_the_other_charts_data() {
        let sheet = |name: &str, value: &str| {
            let mut ds = Datasheet::new(name, 6, 4);
            ds.set_cell(1, 1, value);
            ds
        };
        let mut pkg = SlideContainerPackage {
            model: SlideModel {
                format_version: FORMAT_VERSION,
                container_id: "slide_1".into(),
                objects: Vec::new(),
            },
            datasheet: XlsxWorkbook::single_sheet(sheet("cc_chart_1", "10").to_xlsx_sheet()),
            meta: SlideContainerMeta::default(),
        };
        let chart_2 = sheet("cc_chart_2", "20").to_xlsx_sheet();
        pkg.datasheet.upsert_sheet(chart_2.clone());

        store_sheet(&mut pkg, Some("cc_chart_1"), &sheet("cc_chart_1", "99"));

        assert_eq!(pkg.datasheet.sheets.len(), 2);
        assert_eq!(pkg.datasheet.sheet_by_name("cc_chart_2"), Some(&chart_2));
        let saved = Datasheet::from_xlsx_sheet(pkg.datasheet.sheet_by_name("cc_chart_1").unwrap());
        assert_eq!(saved.get_raw(1, 1), "99");
    }

    #[test]
    fn undo_in_the_card_brings_back_what_was_set_by_hand_on_a_deleted_row() {
        use cc_charts::labels::ManualLabelOffset;
        // One save of the card: the settings follow, and the step is kept.
        let save = |steps: &mut Vec<Step>, model: &SequenceChartModel, old: &Datasheet, new: &Datasheet| {
            let (after, kept) = follow(steps, model, old, new);
            let step = Step { cells: saved(old).cells, before: model.clone(), after: after.clone() };
            remember(steps, kept, (after != *model).then_some(step));
            after
        };
        let four = sheet(&[&["", "FY24", "FY25"], &["North", "105", "118"], &["South", "82", "88"], &["East", "60", "70"], &["West", "40", "45"]]);
        let without = |ds: &Datasheet, row: usize| {
            let mut ds = ds.clone();
            ds.delete_row(row);
            ds
        };
        let (three, two) = (without(&four, 1), without(&without(&four, 1), 2));
        let mut m = chart(StackedColumn);
        m.start_in(cc_charts::style::Look::HOUSE);
        m.set_part_color(0, 0x7C3AED);
        m.set_part_color(2, 0x15803D);
        m.manual_label_offsets.insert(format!("{ID}_lbl_s0_c1"), ManualLabelOffset { dx_pt: 9.0, dy_pt: 0.0 });

        let mut steps = Vec::new();
        let no_north = save(&mut steps, &m, &four, &three);
        let no_east = save(&mut steps, &no_north, &three, &two);
        assert!(no_east.part_colors.is_empty() && no_east.manual_label_offsets.is_empty());
        assert_eq!(save(&mut steps, &no_east, &two, &three), no_north, "Undo");
        assert_eq!(save(&mut steps, &no_north, &three, &four), m, "Undo again");
        assert_eq!(save(&mut steps, &m, &four, &three), no_north, "Redo");
        // What was changed since stays, and the rest comes back.
        let mut changed = no_north.clone();
        changed.set_part_color(0, 0x111111);
        let back = save(&mut steps, &changed, &three, &four);
        assert_eq!((back.part_colors.get(&1), &back.manual_label_offsets), (Some(&0x111111), &m.manual_label_offsets));
        // Saved again without a change, nothing comes back.
        let mut recolored = m.clone();
        recolored.set_part_color(0, 0x222222);
        assert_eq!(save(&mut steps, &recolored, &four, &four), recolored);
    }

    #[test]
    fn an_open_sheet_follows_what_was_dragged_on_the_slide() {
        let sheet = |start: &str| {
            let mut ds = Datasheet::new("cc_chart_1", 6, 4);
            ds.set_cell(1, 2, start);
            ds.to_xlsx_sheet()
        };
        let mut seen = None;
        assert!(!changed_elsewhere(&mut seen, &sheet("2026-04-01")), "the first look is no change");
        assert!(!changed_elsewhere(&mut seen, &sheet("2026-04-01")));
        assert!(changed_elsewhere(&mut seen, &sheet("2026-06-01")), "dragged");
        assert!(changed_elsewhere(&mut seen, &sheet("2026-04-01")), "undone");
        seen = None;
        assert!(!changed_elsewhere(&mut seen, &sheet("2026-08-01")), "our own save");

        // A color picked on the slide leaves the sheet as it is, and the colors beside its rows have to follow.
        let colors = |model: &SequenceChartModel| -> Vec<u32> {
            let data = extract_series_from_datasheet(&starter_datasheet(ID, model.kind));
            compile_sequence_chart(model, &data, None).native.series.iter().map(|series| series.fill_rgb).collect()
        };
        let (mut seen, mut model) = (None, chart(StackedColumn));
        assert!(!changed_elsewhere(&mut seen, &colors(&model)));
        model.set_part_color(0, 0x7C3AED);
        assert!(changed_elsewhere(&mut seen, &colors(&model)));
    }
}
