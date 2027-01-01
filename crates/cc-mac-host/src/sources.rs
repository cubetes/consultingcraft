//! Numbers for a chart from outside the deck.

use crate::arrange::tag;
use crate::chart_host::{rises_in, stored_chart};
use crate::com::ComDispatch;
use crate::dialog::{Answer, Dialog, DialogField, LinkRow, Mark, Row};
use crate::export::named;
use crate::host::MacPowerPointHost;
use crate::mailbox::{self, is_same_file, Book, Kind, Request};
use crate::overlay_bridge::{open_access, show_dialog};
use crate::sheet::is_other_table;
use crate::{reason, tell, write_log_line};
use crate::texts::ticked;
use cc_charts::decorations::{follow_sheet, line_moves};
use cc_charts::maps;
use cc_charts::sequence::{extract_series_from_datasheet, NumberFormatKind, SequenceChartKind, SequenceChartModel, SequenceData};
use cc_datasheet::link::{look, pick, Cells, ExcelLink, Found};
use cc_datasheet::{parse_csv, parse_numeric_token, Datasheet, EvalValue};
use cc_office_com::{HostError, Needed, OfficeHost, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::ods::read_ods;
use cc_ooxml::xlsx::{read_xlsx, XlsxWorkbook};
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID, TAG_SHAPE_ROLE};
use serde::Serialize;
use std::cell::{LazyCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

/// Every row and every value of a chart is a shape or a label on the slide.
pub(crate) const MAX_ROWS: usize = 500;
pub(crate) const MAX_COLS: usize = 100;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// On the frame of a linked chart. Clean Up and Save Slides take it out: a path names people and clients.
pub(crate) const TAG_SOURCE: &str = "CC_SOURCE";
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How a linked chart and its workbook stand to each other.
#[derive(Debug, Clone, PartialEq)]
enum State {
    UpToDate,
    /// With the rows that an update brings.
    Changed(Vec<Vec<String>>),
    Lost(String),
    /// The workbook is not here, as on the Mac of a colleague, or cannot be read right now.
    Away,
}

fn compare(link: &ExcelLink, book: &XlsxWorkbook, chart: &Datasheet) -> State {
    match look(book, link, chart) {
        Ok(found) if found.link.hash == link.hash => State::UpToDate,
        Ok(found) => State::Changed(found.rows),
        Err(why) => State::Lost(why),
    }
}

/// The cells of each workbook that this user has let into a deck, on this Mac.
pub(crate) type Yes = BTreeMap<String, BTreeSet<String>>;

pub(crate) static YES_FILE: LazyLock<PathBuf> =
    LazyLock::new(|| crate::real_home_dir().unwrap_or_default().join("Library/Group Containers/UBF8T346G9.Office/ConsultingCraft/links.json"));

/// A missing or damaged list is empty: the user is asked again.
pub(crate) fn said_yes(file: &Path) -> Yes {
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn is_known(yes: &Yes, link: &ExcelLink) -> bool {
    yes.get(&link.path).is_some_and(|cells| cells.contains(&link.cells))
}

/// Adds these cells, and gives back the whole list: it holds for this run even if it cannot be written.
fn say_yes(file: &Path, links: &[ExcelLink]) -> Yes {
    let mut yes = said_yes(file);
    for link in links {
        yes.entry(link.path.clone()).or_default().insert(link.cells.clone());
    }
    let write = || {
        std::fs::create_dir_all(file.parent().unwrap_or(file))?;
        // First beside it: on a full disk the list from before would be gone.
        let draft = file.with_extension("draft");
        std::fs::write(&draft, serde_json::to_vec(&yes)?)?;
        std::fs::rename(draft, file)
    };
    if let Err(err) = write() {
        write_log_line(&format!("event=keep_yes ok=false err=\"{err}\""));
    }
    yes
}

/// A linked chart of the deck: the number and the id of its slide, its own id, and its link.
type Chart = (usize, u32, String, ExcelLink);

thread_local! {
    /// The charts that wait for the answer to `question`, each with the cells it would read.
    static ASKED: RefCell<Vec<(Chart, ExcelLink)>> = RefCell::default();
}

/// Asked before cells go into a deck: it can name other cells of a workbook that was chosen for something else.
pub(crate) fn question(links: &[ExcelLink]) -> Dialog {
    let line = |link: &ExcelLink| {
        let folder = Path::new(&link.path).parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
        format!("“{}” in “{folder}”: {}", file_name(&link.path), link.cells)
    };
    let lines: BTreeSet<String> = links.iter().map(line).collect();
    Dialog {
        id: "data_links",
        title: "Read From the Workbook?".into(),
        text: "You have not confirmed these cells on this Mac. Whoever gets the file can read their numbers.".into(),
        ask: "Put the numbers of these cells into the deck?",
        busy: "Updating the charts. This takes a few seconds.",
        ok: "Update",
        fields: vec![DialogField { key: "confirm", kind: "lines", label: "Cells", options: lines.into_iter().collect(), ..Default::default() }],
        ..Default::default()
    }
}

/// Changes whenever the file is saved.
type Stamp = (u64, SystemTime);

fn stamp(path: &str) -> Option<Stamp> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.len(), file.modified().ok()?))
}

/// What the second thread found at a path: a file that was saved or that went away. No workbook if it cannot be read.
struct Seen {
    path: String,
    stamp: Option<Stamp>,
    book: Option<XlsxWorkbook>,
}

/// Of the file and what Excel has open, the newer counts. `saved` is None for a file that is not ours to read.
fn newer(saved: Option<Stamp>, open: Option<(Stamp, Book)>) -> Option<(Stamp, Book)> {
    open.filter(|((_, changed), _)| saved.is_none_or(|(_, written)| *changed >= written))
}

/// Nothing if what counts is still what is known.
fn see(path: String, known: Option<Stamp>, saved: Option<Stamp>, open: Option<(Stamp, Book)>) -> Option<Seen> {
    let open = newer(saved, open);
    let stamp = open.as_ref().map_or(saved, |(stamp, _)| Some(*stamp));
    (stamp != known).then(|| {
        let file = saved.and_then(|_| read_book(&path).ok());
        let book = match open {
            Some((_, open)) => Some(open.overlay(file)),
            None => file,
        };
        Seen { book, path, stamp }
    })
}

fn look_at(path: String, known: Option<Stamp>, is_allowed: impl Fn(&str) -> bool) -> Option<Seen> {
    let saved = if is_allowed(&path) { stamp(&path) } else { None };
    let open = mailbox::open_in_excel(&path);
    see(path, known, saved, open)
}

/// Keeps an eye on the workbooks of the slide on the screen.
#[derive(Default)]
struct Watch {
    /// By the tag of the chart, with the file it was compared to.
    states: HashMap<String, (Option<Stamp>, State)>,
    /// What an update changes, by the slide and the shape of the chart.
    details: HashMap<(u32, u32), Option<String>>,
    /// Files are read on a second thread: a network drive can take seconds, and PowerPoint would stand still.
    // lean: a drive that never answers stops the watch until PowerPoint restarts; add a time limit if that happens.
    running: Option<Receiver<Vec<Seen>>>,
    last: Option<Instant>,
}

/// A linked chart on the slide: its shape, its own id, its tag and the link in it.
type Linked<'a> = (u32, &'a str, &'a str, ExcelLink);

impl Watch {
    fn learn(&mut self, slide_id: u32, files: Vec<Seen>, linked: &[Linked], chart: impl Fn(&str) -> Option<(SequenceChartModel, Datasheet)>) {
        for file in files {
            for (_, element_id, source, link) in linked.iter().filter(|(.., link)| link.path == file.path) {
                let both = file.book.as_ref().zip(chart(element_id));
                let state = both.map_or(State::Away, |(book, (_, sheet))| compare(link, book, &sheet));
                self.states.insert(source.to_string(), (file.stamp, state));
            }
        }
        // Without a new file as well: the numbers of the chart can be others by now.
        for (shape_id, element_id, source, _) in linked {
            if let Some((_, State::Changed(rows))) = self.states.get(*source) {
                let detail = chart(element_id).and_then(|(model, sheet)| detail(&model, &sheet, rows));
                self.details.insert((slide_id, *shape_id), detail);
            }
        }
    }

    fn badges(&self, slide_id: u32, linked: &[Linked]) -> Vec<SourceBadge> {
        let badge = |(shape_id, element_id, source, _): &Linked| {
            let state = &self.states.get(*source)?.1;
            let detail = self.details.get(&(slide_id, *shape_id)).filter(|_| matches!(state, State::Changed(_)));
            Some(SourceBadge { shape_id: *shape_id, element_id: element_id.to_string(), text: badge_text(state)?.into(), detail: detail.cloned().flatten() })
        };
        linked.iter().filter_map(badge).collect()
    }
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::default();
}

/// Beside a chart that needs a look. A click updates it from its workbook; one without an element is only to read.
#[derive(Debug, Serialize)]
pub(crate) struct SourceBadge {
    shape_id: u32,
    element_id: String,
    text: String,
    /// `105 → 118` or `3 numbers changed`, as far as that is known.
    detail: Option<String>,
}

/// The warnings about curves, under the charts that are still on the slide.
fn rise_badges(shapes: &[ShapeSnapshot], rises: &[(String, String)]) -> Vec<SourceBadge> {
    let badge = |(element_id, text): &(String, String)| {
        let name = format!("{element_id}_frame");
        let frame = shapes.iter().find(|shape| shape.name == name)?;
        Some(SourceBadge { shape_id: frame.shape_id, element_id: String::new(), text: text.clone(), detail: None })
    };
    rises.iter().filter_map(badge).collect()
}

/// The slide that was looked at, when, and what its sheets said.
type Rises = (u32, Option<Instant>, Vec<(String, String)>);

thread_local! {
    static RISES: RefCell<Rises> = RefCell::default();
}

fn badge_text(state: &State) -> Option<&'static str> {
    match state {
        State::Changed(_) => Some("Data changed · Update"),
        State::Lost(_) => Some("Excel link lost · Choose Cells…"),
        State::UpToDate | State::Away => None,
    }
}

/// `budget.xlsx, Data!B3:E7`
fn cells_in_words(link: &ExcelLink) -> String {
    format!("{}, {}", file_name(&link.path), link.name.as_ref().unwrap_or(&link.cells))
}

/// `Slide 3: budget.xlsx, Data!B3:E7 (changed)`, and the same in its parts. `new` is how many numbers of the chart are others now.
fn link_row(slide: usize, link: &ExcelLink, state: &State, new: usize) -> (String, Row) {
    let (short, long, action) = match state {
        State::UpToDate => ("up to date", "Up to date".into(), ""),
        State::Changed(_) => ("changed", if new == 0 { "Changed in the workbook".into() } else { format!("{new} new number{}", if new == 1 { "" } else { "s" }) }, ""),
        State::Lost(_) => ("cells not found", "Cells not found".into(), "Choose Cells…"),
        State::Away => ("not found, or never chosen on this Mac", "File not found, or never chosen on this Mac".into(), "Choose Cells…"),
    };
    let (place, from) = (format!("Slide {slide}"), cells_in_words(link));
    (format!("{place}: {from} ({short})"), Row::Link(LinkRow { place, from, state: long, needs: *state != State::UpToDate, action }))
}

/// The series and the column of the number that a part of a chart shows: a bar, the dot of a line or the slice of a pie.
pub(crate) fn number_of(part: &str) -> Option<(usize, usize)> {
    let id = part.strip_prefix("fb_mk_").or_else(|| part.strip_prefix("fb_"))?.strip_prefix('s')?;
    // A pie has one column, and does not name it.
    let (series, column) = id.split_once('_').unwrap_or((id, "0"));
    Some((series.parse().ok()?, column.trim_start_matches('c').parse().ok()?))
}

/// The name of a part within its chart: `fb_s0_c1` for `cc_chart_1_fb_s0_c1`.
pub(crate) fn part_name<'a>(shape_id: &'a str, element_id: &str) -> Option<&'a str> {
    shape_id.strip_prefix(element_id)?.strip_prefix('_')
}

/// A number that an update replaces: its place in the sheet of the chart, and how the chart writes both.
pub(crate) struct Change {
    pub series: usize,
    pub column: usize,
    pub old: String,
    pub new: String,
}

/// Where a row or a column stands now. Goes by its name, or by its place when only the name is another one.
fn place_now(was: &[String], now: &[String], at: usize) -> Option<usize> {
    if now.get(at) == was.get(at) {
        return Some(at);
    }
    now.iter().position(|name| *name == was[at]).or_else(|| (now.len() == was.len() && !was.contains(&now[at])).then_some(at))
}

/// The numbers that someone who looks at the chart would see change.
pub(crate) fn changes(model: &SequenceChartModel, was: &SequenceData, now: &SequenceData) -> Vec<Change> {
    let columns = match model.kind {
        SequenceChartKind::Gantt => 0,
        SequenceChartKind::Pie | SequenceChartKind::Doughnut => 1,
        _ => was.categories.len(),
    };
    let [old_rows, new_rows] = [was, now].map(|data| data.series.iter().map(|series| series.name.clone()).collect::<Vec<_>>());
    // The numbers read a word as 0, so the line has the word itself.
    let word = |data: &SequenceData, series: usize, column: usize| match data.rows.get(*data.series_rows.get(series)?)?.get(column + 1)? {
        EvalValue::Empty | EvalValue::Number(_) => None,
        other => Some(other.display_string(None)),
    };
    // What only changed places has the same numbers, also where two have one name.
    let [rows_to, columns_to] = line_moves(was, now);
    let to_now = |to: &Option<Vec<usize>>, old: &[String], new: &[String], at: usize| match to {
        Some(to) => to.get(at).copied(),
        None => place_now(old, new, at),
    };
    // A map writes small numbers with more decimals.
    let numbers = |data: &SequenceData| data.series.iter().filter_map(|series| series.values.first().copied()).collect::<Vec<_>>();
    let decimals = if model.kind == SequenceChartKind::Map { maps::decimals_for(model, &[numbers(was), numbers(now)].concat()) } else { model.decimals };
    let model = SequenceChartModel { decimals, ..model.clone() };
    let mut changes = Vec::new();
    for (series, before) in was.series.iter().enumerate() {
        let Some(after) = to_now(&rows_to, &old_rows, &new_rows, series) else { continue };
        for (column, value) in before.values.iter().enumerate().take(columns) {
            let Some(to) = to_now(&columns_to, &was.categories, &now.categories, column) else { continue };
            let (old, new) = (model.format_value(*value), model.format_value(now.series[after].values[to]));
            if old != new {
                let (old, new) = (word(was, series, column).unwrap_or(old), word(now, after, to).unwrap_or(new));
                changes.push(Change { series, column, old, new });
            }
        }
    }
    changes
}

/// The numbers of a chart, and those that these rows of its workbook bring.
fn was_and_now(sheet: &Datasheet, rows: &[Vec<String>]) -> [SequenceData; 2] {
    [sheet, &Datasheet::from_rows("", rows)].map(extract_series_from_datasheet)
}

/// `105 → 118`, or how many numbers. `None` when nobody would see a difference, and for a table of another shape, where
/// numbers come and go that have no old or new one.
fn detail(model: &SequenceChartModel, sheet: &Datasheet, rows: &[Vec<String>]) -> Option<String> {
    let [was, now] = was_and_now(sheet, rows);
    let size = |data: &SequenceData| (data.series.len(), data.categories.len());
    if size(&was) != size(&now) || is_other_table(&was, &now) {
        return None;
    }
    match changes(model, &was, &now).as_slice() {
        [] => None,
        [one] => Some(format!("{} → {}", one.old, one.new)),
        all => Some(format!("{} numbers changed", all.len())),
    }
}

/// Each new number on its bar, its dot or its slice, else on its label, which is so small that the text of the mark hides it.
/// Only on the slide in view: another slide can have a chart of the same name.
// lean: a scatter or bubble chart gets no marks, as its numbers do not stand on the slide.
fn marks(view: &SelectionSnapshot, slide_id: u32, element_id: &str, row: usize, changes: &[Change]) -> Vec<Mark> {
    let mark = |Change { series, column, old, new }: &Change| {
        let label = format!("lbl_s{series}_c{column}");
        let find = |is_it: &dyn Fn(&str) -> bool| view.shapes.iter().find(|s| tag(s, TAG_SHAPE_ID).and_then(|id| part_name(id, element_id)).is_some_and(is_it));
        let shape = find(&|part| number_of(part) == Some((*series, *column))).or_else(|| find(&|part| part == label))?;
        Some(Mark { shape_id: shape.shape_id, row, old: old.clone(), new: new.clone() })
    };
    changes.iter().filter(|_| view.active_slide_id == slide_id).filter_map(mark).collect()
}

pub(crate) fn links_question(rows: Vec<(String, Row)>, marks: Vec<Mark>) -> Dialog {
    if rows.is_empty() {
        return Dialog {
            title: "Data Links".into(),
            text: "No chart in this deck is linked to a workbook. New Excel Link does that.".into(),
            ok: "OK",
            ..Default::default()
        };
    }
    let (options, rows) = rows.into_iter().unzip();
    Dialog {
        id: "data_links",
        title: "Data Links".into(),
        text: "Update gives the ticked charts the numbers that are in their workbooks now.".into(),
        ok: "Update",
        fields: vec![DialogField { key: "rows", kind: "list", label: "Charts", options, rows, ..Default::default() }],
        ask: "Give the ticked charts the new numbers from their workbooks",
        busy: "Updating the charts. This takes a few seconds.",
        marks,
        ..Default::default()
    }
}

/// `Slide 3 has the new numbers: 105 → 118, 82 → 88.`
fn new_numbers(slides: &[usize], new: &[Change]) -> String {
    let start = format!("{} {} the new numbers", named(slides), if slides.len() == 1 { "has" } else { "have" });
    let shown: Vec<String> = new.iter().take(3).map(|change| format!("{} → {}", change.old, change.new)).collect();
    match new.len() {
        0 => format!("{start}."),
        1..=3 => format!("{start}: {}.", shown.join(", ")),
        all => format!("{start}: {} and {} more.", shown.join(", "), all - 3),
    }
}

fn file_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or(path)
}

fn cannot(why: impl Into<String>) -> HostError {
    HostError::InvalidArgument(why.into())
}

fn read_file(path: &str) -> Result<Vec<u8>, HostError> {
    let io = |err: std::io::Error| HostError::Io(err.to_string());
    // A device has no size and no end.
    if !std::fs::metadata(path).map_err(io)?.is_file() {
        return Err(cannot("This is not a file."));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).map_err(io)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES { Err(cannot("This file is too big.")) } else { Ok(bytes) }
}

/// The workbook of a link in the deck. Whoever made the deck chose the path, so it must have been chosen here as well.
fn read_linked(path: &str) -> Result<XlsxWorkbook, HostError> {
    let is_allowed = open_access(path, false);
    let saved = if is_allowed { stamp(path) } else { None };
    // What Excel has open and has not saved yet counts as well.
    match newer(saved, mailbox::open_in_excel(path)) {
        Some((_, open)) => Ok(open.overlay(saved.and_then(|_| read_book(path).ok()))),
        None if is_allowed => read_book(path),
        None => Err(cannot(format!("“{}” was never chosen on this Mac. If you have it, link the chart to it with New Excel Link.", file_name(path)))),
    }
}

fn read_book(path: &str) -> Result<XlsxWorkbook, HostError> {
    let name = file_name(path);
    let bytes = read_file(path).map_err(|err| match err {
        HostError::Io(_) => cannot(format!("“{name}” cannot be opened. If it was moved or renamed, link the chart again with New Excel Link.")),
        too_big => too_big,
    })?;
    let read = if is_ods(path) { read_ods } else { read_xlsx };
    read(&bytes).map_err(|_| cannot(format!("“{name}” cannot be read. It may have a password. Save it again without one.")))
}

/// A workbook of LibreOffice Calc.
fn is_ods(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ods"))
}

fn read_csv(path: &str) -> Result<Vec<Vec<String>>, HostError> {
    let bytes = read_file(path).map_err(|err| match err {
        HostError::Io(_) => cannot(format!("“{}” cannot be opened. It may have been moved or renamed.", file_name(path))),
        too_big => too_big,
    })?;
    parse_csv(&bytes).map_err(cannot)
}

/// The cells for External Data: all of a .csv file, or the first table of a workbook.
fn read_table(path: &str) -> Result<Vec<Vec<String>>, HostError> {
    if !is_ods(path) {
        return read_csv(path);
    }
    Ok(pick(&read_book(path)?, path, "", false).map_err(cannot)?.rows)
}

/// These rows as the sheet of a chart, if the chart can show them.
pub(crate) fn chart_sheet(name: &str, kind: SequenceChartKind, rows: &[Vec<String>]) -> Result<Datasheet, HostError> {
    if rows.len() > MAX_ROWS || rows.iter().any(|row| row.len() > MAX_COLS) {
        return Err(cannot(format!("This table is too big for a chart. It can have {MAX_ROWS} rows and {MAX_COLS} columns.")));
    }
    let ds = Datasheet::from_rows(name, rows);
    let is_number = |(&(row, col), value): (&(usize, usize), &EvalValue)| row > 0 && col > 0 && matches!(value, EvalValue::Number(_));
    let has_numbers = kind == SequenceChartKind::Gantt || ds.evaluated.iter().any(is_number);
    if !has_numbers || extract_series_from_datasheet(&ds).series.is_empty() {
        return Err(cannot("A chart cannot show this table. It needs names in the first row and the first column, and numbers in the rest."));
    }
    Ok(ds)
}

/// What a chart made from Excel shows instead of the made-up unit of a new one.
struct Face {
    title: String,
    decimals: u8,
    suffix: &'static str,
}

fn face(rows: &[Vec<String>]) -> Face {
    let numbers: Vec<(&str, f64)> = rows.iter().skip(1).flat_map(|row| row.iter().skip(1)).filter_map(|text| Some((text.as_str(), parse_numeric_token(text)?))).collect();
    let biggest = numbers.iter().fold(0.0, |biggest, (_, value)| f64::max(biggest, value.abs()));
    let room = if biggest >= 100.0 { 0 } else if biggest >= 10.0 { 1 } else { 2 };
    let places = |(text, _): &(&str, f64)| text.trim_end_matches('%').split_once('.').map_or(0, |(_, after)| after.len());
    let corner = rows.first().and_then(|row| row.first()).filter(|text| !text.is_empty());
    Face {
        title: corner.cloned().unwrap_or_else(|| SequenceChartKind::StackedColumn.display_name().into()),
        decimals: numbers.iter().map(places).max().unwrap_or(0).min(room) as u8,
        suffix: if !numbers.is_empty() && numbers.iter().all(|(text, _)| text.ends_with('%')) { "%" } else { "" },
    }
}

/// Which charts a click on Update Linked Chart means.
#[derive(Debug, PartialEq)]
enum Meant {
    /// This one takes the selected cells instead of its own.
    Repoint(usize),
    /// These get the new numbers of their own cells.
    Update(Vec<usize>),
}

/// `charts` are the cells of the linked charts of the workbook, as far as they are found. `chosen` is the one selected
/// in PowerPoint.
fn meant(charts: &[Option<Cells>], selected: &Cells, chosen: Option<usize>) -> Meant {
    let there: Vec<usize> = (0..charts.len()).filter(|&i| charts[i].as_ref().is_some_and(|cells| cells.overlaps(selected))).collect();
    let takes_them = |&chart: &usize| {
        !selected.is_one() && there.iter().all(|&i| i == chart) && !charts[chart].as_ref().is_some_and(|own| own.holds(selected))
    };
    chosen.filter(takes_them).map_or(Meant::Update(there.clone()), Meant::Repoint)
}

/// The selected one of these charts, or the only one. Otherwise the tool waits, and says `which` to click.
fn the_chart(snap: &SelectionSnapshot, charts: &[&str], which: &str) -> Result<String, HostError> {
    let selected = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id)).find_map(|s| tag(s, TAG_ELEMENT_ID));
    match (selected.filter(|id| charts.contains(id)), charts) {
        (Some(id), _) | (None, &[id]) => Ok(id.to_string()),
        (None, []) => Err(cannot("There is no chart on this slide. Insert one first.")),
        (None, _) => Err(HostError::Missing { what: Needed::Chart, say: which.into() }),
    }
}

impl MacPowerPointHost {
    fn chart_to_fill(&self, which: &str) -> Result<(u32, String), HostError> {
        let snap = self.selection_snapshot()?;
        let pkg = self.read_slide_package(snap.active_slide_id)?;
        let charts: Vec<&str> = pkg.iter().flat_map(|p| &p.model.objects).filter(|o| o.kind == "sequence_chart").map(|o| o.element_id.as_str()).collect();
        Ok((snap.active_slide_id, the_chart(&snap, &charts, which)?))
    }

    fn fill_chart(&self, slide_id: u32, element_id: &str, rows: &[Vec<String>], face: Option<&Face>) -> Result<Vec<Change>, HostError> {
        let Some(mut pkg) = self.read_slide_package(slide_id)? else { return Err(cannot("This chart has no data sheet.")) };
        let (mut model, before) = self.open_chart(slide_id, &pkg, element_id)?;
        let ds = chart_sheet(element_id, model.kind, rows)?;
        if let Some(face) = face {
            (model.title, model.decimals) = (face.title.clone(), face.decimals);
            (model.number_format, model.prefix, model.suffix) = (NumberFormatKind::Number, String::new(), face.suffix.into());
        }
        let (was, now) = (extract_series_from_datasheet(&before), extract_series_from_datasheet(&ds));
        model.decimal_comma = self.has_decimal_comma();
        let changes = changes(&model, &was, &now);
        follow_sheet(&mut model, &was, &now);
        self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, &mut pkg).map(|_| changes)
    }

    pub(crate) fn csv_dialog(&self) -> Result<Dialog, HostError> {
        let chart = self.chart_to_fill("Click the chart you want to fill.")?;
        self.asked.borrow_mut().chart = Some(chart);
        Ok(Dialog {
            id: "csv",
            title: "External Data".into(),
            text: "Choose a .csv file, or the .ods file of LibreOffice Calc (its first table). Its cells take the place of the numbers in the chart.".into(),
            ok: "Fill Chart",
            fields: vec![DialogField { key: "path", kind: "open", options: vec!["csv".into(), "ods".into()], ..Default::default() }],
            ..Default::default()
        })
    }

    pub(crate) fn fill_from_csv(&self, answer: &Answer) -> Result<(), HostError> {
        let Some(path) = answer.values.get("path") else { return Ok(()) };
        let chart = self.asked.borrow().chart.clone();
        let (slide_id, element_id) = chart.ok_or_else(|| cannot("Select the chart, then choose External Data again."))?;
        self.fill_chart(slide_id, &element_id, &read_table(path)?, None).map(|_| ())
    }

    pub(crate) fn frame_of(&self, slide_id: u32, element_id: &str) -> Result<ComDispatch, HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        self.find_shape_by_name(&slide, &format!("{element_id}_frame")).ok_or_else(|| cannot("This chart has lost its background. Insert a new one."))
    }

    fn link_on(&self, frame: &ComDispatch) -> Option<ExcelLink> {
        serde_json::from_str(&self.tag_on(frame, TAG_SOURCE)?).ok()
    }

    /// Where the numbers of a linked chart come from.
    pub(crate) fn origin(&self, frame: &ComDispatch) -> Option<String> {
        self.link_on(frame).map(|link| format!("From {}", cells_in_words(&link)))
    }

    /// The chart and its numbers as they are now.
    fn chart_and_sheet(&self, slide_id: u32, element_id: &str) -> Result<(SequenceChartModel, Datasheet), HostError> {
        let pkg = self.read_slide_package(slide_id)?.ok_or_else(|| cannot("This chart has no data sheet."))?;
        self.open_chart(slide_id, &pkg, element_id)
    }

    pub(crate) fn excel_dialog(&self) -> Result<Dialog, HostError> {
        let (slide_id, element_id) = self.chart_to_fill("Click the chart you want to link.")?;
        self.excel_question(slide_id, element_id)
    }

    /// The same question, for the chart in this row of Data Links, or for the one whose badge was clicked.
    pub(crate) fn choose_cells(&self, answer: &Answer) -> Result<Dialog, HostError> {
        let row = ticked(answer, "row").first().copied();
        let badge = answer.values.get("slide").and_then(|slide| slide.parse().ok()).zip(answer.values.get("element").cloned());
        let chart = badge.or_else(|| row.and_then(|row| self.asked.borrow().charts.get(row).cloned()));
        let gone = || cannot("This chart is not there any more. Open Data Links again.");
        let (slide_id, element_id) = chart.ok_or_else(gone)?;
        self.frame_of(slide_id, &element_id).map_err(|_| gone())?;
        self.excel_question(slide_id, element_id)
    }

    fn excel_question(&self, slide_id: u32, element_id: String) -> Result<Dialog, HostError> {
        let link = self.link_on(&self.frame_of(slide_id, &element_id)?);
        self.asked.borrow_mut().chart = Some((slide_id, element_id));
        let is_turned = link.as_ref().is_some_and(|link| link.is_turned).to_string();
        let cells = link.map(|link| link.name.unwrap_or(link.cells)).unwrap_or_default();
        Ok(Dialog {
            id: "excel_link",
            title: "New Excel Link".into(),
            text: "Choose a workbook. The chart shows its cells, and tells you when they have changed.".into(),
            ok: "Link Chart",
            fields: vec![
                DialogField { key: "path", kind: "open", options: vec!["xlsx".into(), "xlsm".into(), "ods".into()], ..Default::default() },
                DialogField { key: "cells", label: "Cells, sheet or name (empty: the first table)", value: cells, ..Default::default() },
                DialogField { key: "is_turned", kind: "check", label: "Swap rows and columns", value: is_turned, ..Default::default() },
            ],
            ..Default::default()
        })
    }

    pub(crate) fn link_chart(&self, answer: &Answer) -> Result<(), HostError> {
        let value = |key: &str| answer.values.get(key).map_or("", String::as_str);
        let path = value("path");
        let chart = self.asked.borrow().chart.clone();
        let (slide_id, element_id) = chart.ok_or_else(|| cannot("Select the chart, then choose New Excel Link again."))?;
        open_access(path, true);
        let found = pick(&read_book(path)?, path, value("cells"), value("is_turned") == "true").map_err(cannot)?;
        self.show_found(slide_id, &element_id, &found, None)?;
        // The user chose these just now.
        say_yes(&YES_FILE, &[found.link]);
        Ok(())
    }

    /// Fills the chart and stores the link, as one step to undo.
    fn show_found(&self, slide_id: u32, element_id: &str, found: &Found, face: Option<&Face>) -> Result<Vec<Change>, HostError> {
        let link = serde_json::to_string(&found.link).map_err(|err| HostError::Internal(err.to_string()))?;
        let mut new = Vec::new();
        self.edit_step(|| {
            new = self.fill_chart(slide_id, element_id, &found.rows, face)?;
            self.set_tag(&self.frame_of(slide_id, element_id)?, TAG_SOURCE, &link)
        })?;
        Ok(new)
    }

    /// What a button in Excel asked for. One at each look, so that PowerPoint stays usable.
    pub(crate) fn take_excel_requests(&self) {
        let Some(request) = mailbox::folder().and_then(|folder| mailbox::take(&folder)) else { return };
        write_log_line(&format!("event=excel_request kind={:?}", request.kind));
        if let Err(err) = self.serve_excel(&request) {
            tell("excel_request", &err);
        }
    }

    fn serve_excel(&self, request: &Request) -> Result<(), HostError> {
        let (book, path) = (request.book.workbook(), request.book.path.as_str());
        match request.kind {
            Kind::Create => self.chart_from_excel(&book, path, &request.cells),
            Kind::Update => {
                // Of a sheet that did not fit, only the table around the selection came along.
                let part = request.book.sheets.iter().find_map(|sheet| sheet.part.as_deref()).and_then(|part| Cells::of(&book, part));
                self.update_from_excel(&book, path, &request.cells, part.as_ref())
            }
        }
    }

    fn chart_from_excel(&self, book: &XlsxWorkbook, path: &str, cells: &str) -> Result<(), HostError> {
        let found = pick(book, path, cells, false).map_err(cannot)?;
        // Before anything is drawn.
        chart_sheet("new", SequenceChartKind::StackedColumn, &found.rows)?;
        let face = face(&found.rows);
        self.edit_step(|| {
            let (element_id, _) = self.insert_sequence_chart(SequenceChartKind::StackedColumn)?;
            let slide_id = self.active_slide()?.get_u32("SlideID")?;
            self.show_found(slide_id, &element_id, &found, Some(&face)).map(drop)
        })?;
        // The click in Excel is the yes to these cells.
        say_yes(&YES_FILE, std::slice::from_ref(&found.link));
        self.offer_undo(&format!("New chart from {}.", cells_in_words(&found.link)));
        Ok(())
    }

    fn update_from_excel(&self, book: &XlsxWorkbook, path: &str, cells: &str, part: Option<&Cells>) -> Result<(), HostError> {
        let selected = Cells::of(book, cells).ok_or_else(|| cannot("These cells cannot be read. Select them again in Excel."))?;
        let view = self.selection_snapshot()?;
        let clicked = view.shapes.iter().filter(|s| view.selected_shape_ids.contains(&s.shape_id)).find_map(|s| tag(s, TAG_ELEMENT_ID));
        let charts: Vec<Chart> = self.linked_charts()?.into_iter().filter(|(.., link)| is_same_file(&link.path, path)).collect();
        let (mut looked, mut here) = (Vec::new(), Vec::new());
        for (_, slide_id, element_id, link) in &charts {
            let is_in = part.is_none_or(|part| Cells::of(book, &link.cells).is_some_and(|stored| part.holds(&stored)));
            // One chart that cannot be read does not stop the others.
            let sheet = is_in.then(|| self.chart_and_sheet(*slide_id, element_id).ok()).flatten();
            let found = sheet.and_then(|(_, sheet)| look(book, link, &sheet).ok());
            here.push(found.as_ref().and_then(|found| Cells::of(book, &found.link.cells)));
            looked.push(found);
        }
        let chosen = charts.iter().position(|(_, slide_id, element_id, _)| *slide_id == view.active_slide_id && clicked == Some(element_id.as_str()));
        let updates: Vec<(&Chart, Found)> = match meant(&here, &selected, chosen) {
            Meant::Repoint(i) => vec![(&charts[i], pick(book, path, cells, charts[i].3.is_turned).map_err(cannot)?)],
            Meant::Update(all) => all.into_iter().filter_map(|i| Some((&charts[i], looked[i].take()?))).collect(),
        };
        if updates.is_empty() {
            return Err(cannot("No chart is linked to these cells. To give a chart these cells, click it in PowerPoint first, then click Update Linked Chart again."));
        }
        say_yes(&YES_FILE, &updates.iter().map(|(_, found)| found.link.clone()).collect::<Vec<_>>());
        let (mut slides, mut new) = (Vec::new(), Vec::new());
        self.edit_step(|| {
            for ((number, slide_id, element_id, _), found) in &updates {
                new.extend(self.show_found(*slide_id, element_id, found, None)?);
                slides.push(*number);
            }
            Ok(())
        })?;
        slides.dedup();
        self.offer_undo(&new_numbers(&slides, &new));
        Ok(())
    }

    /// The badge on a chart asks this, too, without a question before it.
    fn ask(&self, asked: Vec<(Chart, ExcelLink)>) {
        let deck = self.deck_path().unwrap_or_default();
        self.asked.borrow_mut().deck = deck;
        show_dialog(&question(&asked.iter().map(|(_, cells)| cells.clone()).collect::<Vec<_>>()));
        ASKED.set(asked);
    }

    pub(crate) fn update_chart(&self, element_id: &str) -> Result<(), HostError> {
        let SelectionSnapshot { active_slide_id: slide_id, active_slide_index, .. } = self.selection_snapshot()?;
        let link = self.link_on(&self.frame_of(slide_id, element_id)?).ok_or_else(|| cannot("This chart is not linked to a workbook."))?;
        let found = look(&read_linked(&link.path)?, &link, &self.chart_and_sheet(slide_id, element_id)?.1);
        let found = found.map_err(|why| cannot(format!("{why} Link the chart again with New Excel Link.")))?;
        if !is_known(&said_yes(&YES_FILE), &found.link) {
            self.ask(vec![((active_slide_index as usize, slide_id, element_id.into(), link), found.link)]);
            return Ok(());
        }
        let new = self.show_found(slide_id, element_id, &found, None)?;
        self.offer_undo(&new_numbers(&[active_slide_index as usize], &new));
        Ok(())
    }

    /// A survival curve that goes up. The sheet is in a hidden shape that the snapshot leaves out, so it is read
    /// only while a curve is on the slide, and not at every look.
    fn curve_warnings(&self, snap: &SelectionSnapshot) -> Vec<SourceBadge> {
        // The role of the lines that `cc_charts::clinical::km` draws for the arms.
        if !snap.shapes.iter().any(|shape| tag(shape, TAG_SHAPE_ROLE) == Some("chart_clin_curve")) {
            return Vec::new();
        }
        let (mut slide, mut read, mut rises) = RISES.take();
        if slide != snap.active_slide_id || read.is_none_or(|at| at.elapsed() > Duration::from_secs(1)) {
            rises = self.read_slide_package(snap.active_slide_id).ok().flatten().map_or_else(Vec::new, |pkg| rises_in(&pkg));
            (slide, read) = (snap.active_slide_id, Some(Instant::now()));
        }
        let badges = rise_badges(&snap.shapes, &rises);
        RISES.set((slide, read, rises));
        badges
    }

    /// The charts on this slide that need a look, as far as their workbooks have been read.
    pub(crate) fn source_badges(&self, snap: &SelectionSnapshot) -> Vec<SourceBadge> {
        let linked = snap.shapes.iter().filter_map(|shape| {
            let source = tag(shape, TAG_SOURCE)?;
            Some((shape.shape_id, tag(shape, TAG_ELEMENT_ID)?, source, serde_json::from_str::<ExcelLink>(source).ok()?))
        });
        let linked: Vec<Linked> = linked.collect();
        if linked.is_empty() {
            return self.curve_warnings(snap);
        }
        let mut watch = WATCH.take();
        if let Some(running) = watch.running.as_ref() {
            match running.try_recv() {
                Ok(files) => {
                    (watch.running, watch.last) = (None, Some(Instant::now()));
                    // Read once for all charts of the slide, and only when one of them asks.
                    let pkg = LazyCell::new(|| self.read_slide_package(snap.active_slide_id).ok().flatten());
                    watch.learn(snap.active_slide_id, files, &linked, |element_id| stored_chart((*pkg).as_ref()?, element_id));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    (watch.running, watch.last) = (None, Some(Instant::now()));
                    write_log_line("event=source_watch_disconnected");
                }
            }
        }
        if watch.running.is_none() && watch.last.is_none_or(|last| last.elapsed() > LOOK_EVERY) {
            // A file is known when every chart that shows it was compared to it.
            let mut files: BTreeMap<String, Option<Stamp>> = BTreeMap::new();
            for (.., source, link) in &linked {
                let known = watch.states.get(*source).and_then(|(stamp, _)| *stamp);
                files.entry(link.path.clone()).and_modify(|stamp| *stamp = stamp.filter(|s| Some(*s) == known)).or_insert(known);
            }
            let (send, receive) = channel();
            std::thread::spawn(move || send.send(files.into_iter().filter_map(|(path, known)| look_at(path, known, |path| open_access(path, false))).collect()));
            watch.running = Some(receive);
        }
        let mut badges = watch.badges(snap.active_slide_id, &linked);
        WATCH.set(watch);
        badges.extend(self.curve_warnings(snap));
        badges
    }

    /// Every linked chart of the deck.
    fn linked_charts(&self) -> Result<Vec<Chart>, HostError> {
        let mut charts = Vec::new();
        for (i, (slide_id, slide)) in self.slides()?.into_iter().enumerate() {
            for shape in self.items(&slide.get_dispatch("Shapes")?)? {
                if let Some(link) = self.link_on(&shape) {
                    charts.extend(self.tag_on(&shape, TAG_ELEMENT_ID).map(|id| (i + 1, slide_id, id, link)));
                }
            }
        }
        Ok(charts)
    }

    /// Every linked chart with its workbook, or why there is none. Each file is read once.
    fn linked_books(charts: &[Chart]) -> BTreeMap<&str, Result<XlsxWorkbook, HostError>> {
        let mut books = BTreeMap::new();
        for (.., link) in charts {
            books.entry(link.path.as_str()).or_insert_with(|| read_linked(&link.path));
        }
        books
    }

    pub(crate) fn data_links_dialog(&self) -> Result<Dialog, HostError> {
        let charts = self.linked_charts()?;
        let books = Self::linked_books(&charts);
        let (view, decimal_comma) = (self.selection_snapshot().ok(), self.has_decimal_comma());
        let (mut rows, mut seen) = (Vec::new(), Vec::new());
        for (number, slide_id, element_id, link) in &charts {
            let (mut state, mut new) = (State::Away, Vec::new());
            if let Ok(book) = &books[link.path.as_str()] {
                let (model, sheet) = self.chart_and_sheet(*slide_id, element_id)?;
                state = compare(link, book, &sheet);
                if let State::Changed(rows) = &state {
                    let [was, now] = was_and_now(&sheet, rows);
                    new = changes(&SequenceChartModel { decimal_comma, ..model }, &was, &now);
                }
            }
            seen.extend(view.iter().flat_map(|view| marks(view, *slide_id, element_id, rows.len(), &new)));
            rows.push(link_row(*number, link, &state, new.len()));
        }
        self.asked.borrow_mut().charts = charts.into_iter().map(|(_, slide_id, element_id, _)| (slide_id, element_id)).collect();
        Ok(links_question(rows, seen))
    }

    /// The answer to the Data Links list, or to the question about cells that are new on this Mac.
    pub(crate) fn update_links(&self, answer: &Answer) -> Result<(), HostError> {
        let mut charts = self.linked_charts()?;
        let yes = if answer.values.contains_key("confirm") {
            let asked = ASKED.take();
            charts.retain(|(_, slide, id, link)| asked.iter().any(|((_, s, i, l), _)| (s, i, l) == (slide, id, link)));
            say_yes(&YES_FILE, &asked.into_iter().map(|(_, cells)| cells).collect::<Vec<_>>())
        } else {
            let asked: Vec<_> = ticked(answer, "rows").into_iter().filter_map(|row| self.asked.borrow().charts.get(row).cloned()).collect();
            charts.retain(|(_, slide_id, element_id, _)| asked.iter().any(|chart| (chart.0, &chart.1) == (*slide_id, element_id)));
            said_yes(&YES_FILE)
        };
        let books = Self::linked_books(&charts);
        let (mut failed, mut asked) = (Vec::new(), Vec::new());
        let (mut slides, mut new) = (Vec::new(), Vec::new());
        self.edit_step(|| {
            for chart in &charts {
                let (number, slide_id, element_id, link) = chart;
                let mut update = || {
                    let book = books[link.path.as_str()].as_ref().map_err(|err| cannot(reason(err)))?;
                    let found = look(book, link, &self.chart_and_sheet(*slide_id, element_id)?.1).map_err(cannot)?;
                    if !is_known(&yes, &found.link) {
                        asked.push((chart.clone(), found.link));
                        return Ok(None);
                    }
                    self.show_found(*slide_id, element_id, &found, None).map(Some)
                };
                match update() {
                    Ok(Some(changes)) => {
                        slides.push(*number);
                        new.extend(changes);
                    }
                    Ok(None) => {}
                    Err(err) => failed.push(format!("Slide {number}: {}", reason(&err))),
                }
            }
            Ok(())
        })?;
        if !asked.is_empty() {
            self.ask(asked);
        }
        if !failed.is_empty() {
            return Err(cannot(format!("Some charts were not updated. {}", failed.join("\n"))));
        }
        slides.dedup();
        if !slides.is_empty() {
            self.offer_undo(&new_numbers(&slides, &new));
        }
        Ok(())
    }
}

// Every reader of what comes from outside, in one test file; its line would stand in lib.rs.
#[cfg(test)]
#[path = "damaged.rs"]
mod damaged;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::arrange::tests::shape;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use crate::mailbox::Sheet;
    use cc_ooxml::xlsx::{XlsxCell, XlsxSheet, XlsxValue};
    use cc_charts::sequence::{compile_sequence_chart, LabelContentMode};
    use cc_office_com::{SelectionKind, ShapeSnapshot};
    use cc_ooxml::persistence::RectPtBaseline;
    use cc_charts::sequence::{take_typed, SequenceChartModel};
    use cc_office_com::RectPt;

    fn rows(text: &str) -> Vec<Vec<String>> {
        parse_csv(text.as_bytes()).unwrap()
    }

    #[test]
    fn a_workbook_of_libreoffice_calc_is_known_by_its_name() {
        let ods = concat!(env!("CARGO_MANIFEST_DIR"), "/../cc-ooxml/tests/fixtures/calc.ods");
        let table = read_table(ods).unwrap();
        // The cells read as they would from .xlsx: a percentage keeps its sign, a date in a name looks as in Calc.
        assert_eq!(table[0], ["", "2025", "2026", "Okt 26", "Q2 26"]);
        assert_eq!(table[2][..3], ["Süd & <West>", "45.5%", "12%"]);
        assert_eq!(table[4][..2], ["Summe", "11111.455"]);
        let named = pick(&read_book(ods).unwrap(), ods, "Small", false).unwrap();
        assert_eq!(named.rows, rows("k,v\na,2"));
        assert!(is_ods("/x/Budget.ODS") && !is_ods("/x/ods.xlsx"));
    }

    #[test]
    fn a_csv_file_that_is_gone_is_named() {
        let HostError::InvalidArgument(why) = read_csv("/nowhere/sales.csv").unwrap_err() else { panic!("not a text for the user") };
        assert_eq!(why, "“sales.csv” cannot be opened. It may have been moved or renamed.");
    }

    #[test]
    fn a_click_in_excel_means_the_charts_on_those_cells_or_the_one_selected_in_powerpoint() {
        let mut sheet = XlsxSheet::new("Data");
        sheet.set(0, 0, XlsxCell::number(1.0));
        let book = XlsxWorkbook::single_sheet(sheet);
        let cells = |text: &str| Cells::of(&book, text).unwrap();
        // The third one has lost its cells.
        let charts = [Some(cells("Data!A1:C3")), Some(cells("Data!E1:F3")), None];
        let meant = |selected: &str, chosen| meant(&charts, &cells(selected), chosen);
        let update = |charts: &[usize]| Meant::Update(charts.to_vec());
        assert_eq!(meant("Data!B2", None), update(&[0]));
        assert_eq!(meant("Data!B2", Some(1)), update(&[0]), "one cell says what changed, not where a chart goes");
        assert_eq!(meant("Data!B2:C3", Some(0)), update(&[0]), "a part of its cells");
        assert_eq!(meant("Data!A1:C5", Some(0)), Meant::Repoint(0), "its table has grown");
        assert_eq!(meant("Data!A1:C5", None), update(&[0]));
        assert_eq!(meant("Data!A1:F3", Some(0)), update(&[0, 1]), "another chart is there too");
        assert_eq!(meant("Data!H1:I3", Some(1)), Meant::Repoint(1));
        assert_eq!(meant("Data!H1:I3", Some(2)), Meant::Repoint(2), "new cells for a lost one");
        assert_eq!(meant("Data!H1:I3", None), update(&[]));
        assert_eq!(meant("Data!H1", Some(1)), update(&[]));
    }

    #[test]
    fn a_chart_from_excel_takes_its_heading_and_its_digits_from_the_cells() {
        let of = |table: &str| {
            let face = face(&rows(table));
            (face.title, face.decimals, face.suffix)
        };
        assert_eq!(of("Region,A,B\nNorth,1.25,3\n"), ("Region".into(), 2, ""));
        assert_eq!(of(",A\nx,45.5%\ny,12%\n"), ("Stacked Column".into(), 1, "%"), "no made-up unit");
        assert_eq!(of(",A,B\nx,1234.5678,45%\n"), ("Stacked Column".into(), 0, ""));
        assert_eq!(of(",2025\nx,42.125\n"), ("Stacked Column".into(), 1, ""), "the year is a name, not a number");
    }

    #[test]
    fn a_workbook_open_in_excel_is_read_as_excel_has_it() {
        let ods = concat!(env!("CARGO_MANIFEST_DIR"), "/../cc-ooxml/tests/fixtures/calc.ods");
        let saved = stamp(ods).unwrap();
        let cells = vec![(0, 0, XlsxValue::Number(7.0), None)];
        let open = |at| Some(((1, at), Book { path: ods.into(), sheets: vec![Sheet { name: "Unsaved".into(), part: None, cells: cells.clone() }], names: Vec::new() }));
        let has_it = |seen: &Seen| seen.book.as_ref().unwrap().sheet_by_name("Unsaved").is_some();
        let later = saved.1 + Duration::from_secs(1);
        let seen = see(ods.into(), None, Some(saved), open(later)).unwrap();
        assert!(has_it(&seen) && seen.stamp == Some((1, later)) && seen.book.unwrap().sheets.len() > 1, "with the other sheets of the file");
        assert!(see(ods.into(), Some((1, later)), Some(saved), open(later)).is_none(), "nothing new");
        let seen = see(ods.into(), None, Some(saved), open(SystemTime::UNIX_EPOCH)).unwrap();
        assert!(!has_it(&seen) && seen.stamp == Some(saved), "the file was saved after that");
        let seen = see(ods.into(), None, None, open(SystemTime::UNIX_EPOCH)).unwrap();
        assert!(has_it(&seen) && seen.book.unwrap().sheets.len() == 1, "a file that PowerPoint may not read itself");
    }

    #[test]
    fn a_table_becomes_the_sheet_of_a_chart() {
        let ds = chart_sheet("c", SequenceChartKind::StackedColumn, &rows("Segment,FY25,FY26\nDirect,1.5,2\nShop,3,\n")).unwrap();
        let data = extract_series_from_datasheet(&ds);
        assert_eq!(data.categories, ["FY25", "FY26"]);
        assert_eq!(data.series.iter().map(|s| (s.name.as_str(), s.values.as_slice())).collect::<Vec<_>>(), [("Direct", &[1.5, 2.0][..]), ("Shop", &[3.0, 0.0])]);
    }

    #[test]
    fn a_table_no_chart_can_show_is_refused() {
        let why = |kind, table: &str| match chart_sheet("c", kind, &rows(table)) {
            Err(HostError::InvalidArgument(why)) => why,
            other => panic!("{table:?} gave {:?}", other.map(|ds| ds.cells)),
        };
        let columns = SequenceChartKind::StackedColumn;
        for table in ["", "just a line\n", "Name,FY25\n", ",\n,5\n", "Name,Owner\nDirect,Ana\n"] {
            assert!(why(columns, table).contains("first row"), "{table:?}");
        }
        assert!(why(columns, &"A,1\n".repeat(501)).contains("500"), "PowerPoint would hang for minutes");
        assert!(why(columns, &format!("{}\n", "1,".repeat(120))).contains("100"));
        assert!(chart_sheet("c", SequenceChartKind::Gantt, &rows("Activity,Start\nDesign,2026-04-01\n")).is_ok(), "a plan has dates");
    }

    fn link(path: &str, cells: &str) -> ExcelLink {
        ExcelLink { path: path.into(), cells: cells.into(), name: None, is_turned: false, hash: 1 }
    }

    fn data(table: &str) -> SequenceData {
        extract_series_from_datasheet(&Datasheet::from_rows("c", &rows(table)))
    }

    fn model(kind: SequenceChartKind) -> SequenceChartModel {
        let bounds = RectPtBaseline { left: 0.0, top: 0.0, width: 400.0, height: 300.0 };
        SequenceChartModel { number_format: NumberFormatKind::Number, prefix: String::new(), suffix: String::new(), ..SequenceChartModel::new("c1", kind, bounds) }
    }

    fn texts(new: &[Change]) -> Vec<String> {
        new.iter().map(|c| format!("s{} c{}: {} → {}", c.series, c.column, c.old, c.new)).collect()
    }

    /// One chart that changed, one that did not, and one whose cells are gone.
    pub(crate) fn three_links() -> Dialog {
        let budget = "/Users/ana/budget.xlsx";
        let rows = vec![
            link_row(3, &link(budget, "Data!B3:E7"), &changed(), 2),
            link_row(9, &link(budget, "Costs!A1:D6"), &State::UpToDate, 0),
            link_row(16, &link("/Users/ana/plan.xlsx", "Plan!A1:D6"), &State::Lost("The linked cells are gone.".into()), 0),
        ];
        let mark = |shape_id, old: &str, new: &str| Mark { shape_id, row: 0, old: old.into(), new: new.into() };
        links_question(rows, vec![mark(12, "105", "118"), mark(15, "82", "88")])
    }

    #[test]
    fn a_linked_chart_is_a_row_that_says_what_it_needs() {
        let row = |state: State, new| match link_row(3, &link("/Users/ana/budget.xlsx", "Data!B3:E7"), &state, new) {
            (text, Row::Link(row)) => {
                assert!(text.starts_with("Slide 3: budget.xlsx, Data!B3:E7 ("), "the list of today: {text}");
                assert_eq!((row.place.as_str(), row.from.as_str()), ("Slide 3", "budget.xlsx, Data!B3:E7"));
                (row.state, row.needs, row.action)
            }
            _ => panic!("not a chart"),
        };
        assert_eq!(row(changed(), 2), ("2 new numbers".into(), true, ""));
        assert_eq!(row(changed(), 1), ("1 new number".into(), true, ""));
        assert_eq!(row(changed(), 0), ("Changed in the workbook".into(), true, ""), "a new row, or a new name");
        assert_eq!(row(State::Lost("Gone.".into()), 0), ("Cells not found".into(), true, "Choose Cells…"));
        assert_eq!(row(State::Away, 0), ("File not found, or never chosen on this Mac".into(), true, "Choose Cells…"), "the question starts with the file");
        assert_eq!(row(State::UpToDate, 0), ("Up to date".into(), false, ""));
        let json = serde_json::to_value(three_links()).unwrap();
        assert_eq!(json["fields"][0]["rows"][2], serde_json::json!({"place": "Slide 16", "from": "plan.xlsx, Plan!A1:D6", "state": "Cells not found", "needs": true, "action": "Choose Cells…"}));
        assert_eq!(json["marks"][0], serde_json::json!({"shape_id": 12, "row": 0, "old": "105", "new": "118"}));
    }

    #[test]
    fn the_new_numbers_are_found_by_their_names() {
        let before = data("Segment,FY25,FY26\nDirect,105,82\nShop,30,40\n");
        let new = |table: &str| texts(&changes(&model(SequenceChartKind::StackedColumn), &before, &data(table)));
        assert!(new("Segment,FY25,FY26\nDirect,105,82\nShop,30,40\n").is_empty());
        assert_eq!(new("Segment,FY25,FY26\nDirect,118,88\nShop,30,40\n"), ["s0 c0: 105 → 118", "s0 c1: 82 → 88"]);
        assert_eq!(new("Segment,FY25,FY26\nOnline,7,8\nDirect,105,82\nShop,30,41\n"), ["s1 c1: 40 → 41"], "a row came in above");
        assert_eq!(new("Segment,FY25,FY26A\nDirect,105,82\nShop,30,41\n"), ["s1 c1: 40 → 41"], "a column has another name");
        assert!(new("Segment,FY25,FY26\nDirect,105,82\n").is_empty(), "a row that is gone has no new number");
        let comma = SequenceChartModel { decimal_comma: true, decimals: 1, ..model(SequenceChartKind::StackedColumn) };
        assert_eq!(texts(&changes(&comma, &data("S,A\nX,1.5\n"), &data("S,A\nX,2.5\n"))), ["s0 c0: 1,5 → 2,5"], "as the chart writes it");
        let money = SequenceChartModel::new("c1", SequenceChartKind::StackedColumn, comma.bounds_pt);
        assert_eq!(texts(&changes(&money, &data("S,A\nX,105\n"), &data("S,A\nX,118\n"))), ["s0 c0: $105M → $118M"]);
        let whole = SequenceChartModel { decimals: 0, ..model(SequenceChartKind::StackedColumn) };
        assert!(changes(&whole, &data("S,A\nX,1.1\n"), &data("S,A\nX,1.2\n")).is_empty(), "nobody would see a difference");
        let other = data("Segment,FY25,FY26\nDirect,118,88\nShop,30,40\n");
        let shares = [data("Country,Sales\nItaly,0.4\nSpain,0.04\n"), data("Country,Sales\nItaly,0.35\nSpain,0.02\n")];
        assert_eq!(texts(&changes(&model(SequenceChartKind::Map), &shares[0], &shares[1])), ["s0 c0: 0.40 → 0.35", "s1 c0: 0.04 → 0.02"], "as the map writes numbers below 1");
        assert_eq!(changes(&model(SequenceChartKind::Pie), &before, &other).len(), 1, "a pie shows the first column");
        assert!(changes(&model(SequenceChartKind::Gantt), &before, &other).is_empty(), "a plan has days, not numbers");
    }

    /// A chart whose workbook has other cells.
    fn changed() -> State {
        State::Changed(Vec::new())
    }

    fn part(shape_id: u32, chart: &str, id: &str) -> ShapeSnapshot {
        shape(shape_id, &[(TAG_ELEMENT_ID, chart), (TAG_SHAPE_ID, id)])
    }

    fn view(shapes: Vec<ShapeSnapshot>) -> SelectionSnapshot {
        SelectionSnapshot { active_slide_id: 256, active_slide_index: 1, zoom_percent: 100.0, selection_kind: SelectionKind::None, selected_shape_ids: Vec::new(), shapes }
    }

    #[test]
    fn only_a_number_on_the_slide_gets_a_mark() {
        let change = |series, column| Change { series, column, old: "105".into(), new: "118".into() };
        let slide = view(vec![part(2, "c1", "c1_fb_s0_c0"), part(3, "c1", "c1_lbl_s0_c0"), part(4, "c1", "c1_fb_s1_c0"), part(5, "c2", "c2_lbl_s1_c0"), part(6, "c1", "c1_fb_mk_s2_4"), part(7, "c1", "c1_fb_s3"), part(8, "c1", "c1_lbl_s4_c0")]);
        let ids = |slide_id, new: &[Change]| marks(&slide, slide_id, "c1", 2, new).into_iter().map(|mark| (mark.shape_id, mark.row)).collect::<Vec<_>>();
        assert_eq!(ids(256, &[change(0, 0), change(1, 0), change(2, 4), change(3, 0), change(4, 0)]), [2, 4, 6, 7, 8].map(|id| (id, 2)), "the bar, the dot or the slice, else the label");
        assert!(ids(256, &[change(0, 1), change(9, 0)]).is_empty(), "too small to be drawn");
        assert!(ids(257, &[change(0, 0)]).is_empty(), "the chart is on another slide, and has the same name as one here");
    }

    #[test]
    fn the_marks_stand_on_the_bars_and_not_on_their_labels() {
        use SequenceChartKind::*;
        let before = data("Segment,FY25,FY26\nDirect,105,82\nShop,30,40\n");
        let after = data("Segment,FY25,FY26\nDirect,118,82\nShop,30,40\n");
        for kind in [StackedColumn, StackedBar, Stacked100Column, ClusteredColumn, ClusteredBar, Line, Area, Combo, Waterfall, WaterfallBar, Mekko, Pie, Doughnut] {
            for label_content in [LabelContentMode::Value, LabelContentMode::None] {
                let model = SequenceChartModel { label_content, ..model(kind) };
                let chart = compile_sequence_chart(&model, &before, None);
                let drawn: Vec<_> = chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes).map(|s| s.cc_shape_id.as_str()).collect();
                let slide = view(drawn.iter().zip(0..).map(|(id, shape_id)| part(shape_id, "c1", id)).collect());
                let on: Vec<_> = marks(&slide, 256, "c1", 0, &changes(&model, &before, &after)).iter().map(|mark| drawn[mark.shape_id as usize]).collect();
                let wanted: &[&str] = match kind {
                    // An area is one shape for the whole row.
                    Area if label_content == LabelContentMode::None => &[],
                    Area => &["c1_lbl_s0_c0"],
                    Line => &["c1_fb_mk_s0_0"],
                    Pie | Doughnut => &["c1_fb_s0"],
                    _ => &["c1_fb_s0_c0"],
                };
                assert_eq!(on, wanted, "{kind:?} {label_content:?}");
            }
        }
    }

    #[test]
    fn the_message_shows_at_most_three_new_numbers() {
        let new = |many: usize| [("105", "118"), ("82", "88"), ("7", "9"), ("1", "2"), ("3", "4")][..many].iter().map(|(old, new)| Change { series: 0, column: 0, old: old.to_string(), new: new.to_string() }).collect::<Vec<_>>();
        assert_eq!(new_numbers(&[3], &new(0)), "Slide 3 has the new numbers.");
        assert_eq!(new_numbers(&[3], &new(2)), "Slide 3 has the new numbers: 105 → 118, 82 → 88.");
        assert_eq!(new_numbers(&[3, 5], &new(3)), "Slides 3 and 5 have the new numbers: 105 → 118, 82 → 88, 7 → 9.");
        assert_eq!(new_numbers(&[3], &new(5)), "Slide 3 has the new numbers: 105 → 118, 82 → 88, 7 → 9 and 2 more.");
    }

    #[test]
    fn a_tool_waits_only_when_it_is_not_clear_which_chart_is_meant() {
        let of = |selected: &[u32], charts: &[&str]| the_chart(&SelectionSnapshot { selected_shape_ids: selected.to_vec(), ..view(vec![part(2, "c1", "x"), part(3, "c2", "x")]) }, charts, "Click it.");
        assert_eq!(of(&[3], &["c1", "c2"]), Ok("c2".into()));
        assert_eq!(of(&[], &["c1"]), Ok("c1".into()));
        assert_eq!(of(&[], &["c1", "c2"]), Err(HostError::Missing { what: Needed::Chart, say: "Click it.".into() }));
        assert!(matches!(of(&[], &[]), Err(HostError::InvalidArgument(_))), "there is nothing to click");
    }

    #[test]
    fn choose_cells_is_for_the_chart_of_the_row() {
        const DECK: &[(&str, i32)] = &[("Count", 2), ("SlideID", 7)];
        const SOURCE: (&str, &str) = (TAG_SOURCE, r#"{"path":"/Users/ana/plan.xlsx","cells":"Plan!A1:D6","hash":1}"#);
        const PLAN: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", "c1_frame"), (TAG_ELEMENT_ID, "c1"), SOURCE];
        const OTHER: &[(&str, &str)] = &[("FullName", "/Other.pptx"), ("Name", "c1_frame"), (TAG_ELEMENT_ID, "c1"), SOURCE];
        const GONE: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", "c2_frame"), (TAG_ELEMENT_ID, "c2"), SOURCE];
        let answer = |json: &str| serde_json::from_str::<Answer>(json).unwrap();
        with_fake(None, DECK, |app| {
            fake_says(DECK, PLAN);
            let host = fake_host(app);
            assert!(host.excel_dialog().is_err(), "no chart is selected");
            let choose = |row: &str| host.choose_cells(&answer(&format!(r#"{{"id": "choose_cells", "values": {{"row": "{row}"}}}}"#)));
            assert!(choose("3").is_err(), "nobody was asked yet");
            let badge = host.choose_cells(&answer(r#"{"id": "link_badge", "values": {"slide": "7", "element": "c1"}}"#)).unwrap();
            assert_eq!((badge.id, badge.fields[1].value.as_str()), ("excel_link", "Plan!A1:D6"));
            assert_eq!(host.data_links_dialog().unwrap().fields[0].rows.len(), 4);
            let dialog = choose("3").unwrap();
            assert_eq!((dialog.id, dialog.fields[1].value.as_str()), ("excel_link", "Plan!A1:D6"));
            assert_eq!(host.asked.borrow().chart, Some((7, "c1".to_string())));
            assert!(choose("4").is_err(), "there are four");
            fake_says(DECK, GONE);
            assert!(choose("0").is_err(), "the chart was deleted, and another one stands in its row");
            host.asked.borrow_mut().deck = "/Plan.pptx".into();
            assert!(!host.is_in_another_deck());
            fake_says(DECK, OTHER);
            assert!(host.is_in_another_deck(), "its slides have the same ids");
        });
    }
    const BOOK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../cc-datasheet/tests/fixtures/start.xlsx");

    #[test]
    fn a_workbook_is_read_again_only_after_it_was_saved() {
        let look_at = |path, known| look_at(path, known, |_| true);
        let first = look_at(BOOK.into(), None).unwrap();
        assert!(first.book.is_some() && first.stamp.is_some());
        assert!(look_at(BOOK.into(), first.stamp).is_none(), "reading it every two seconds would be a waste");
        let older = first.stamp.map(|(len, time)| (len, time - Duration::from_secs(1)));
        assert!(look_at(BOOK.into(), older).unwrap().book.is_some());
        let gone = look_at("/nowhere/start.xlsx".into(), first.stamp).unwrap();
        assert!(gone.book.is_none() && gone.stamp.is_none());
    }

    #[test]
    fn a_deck_cannot_name_a_file_to_open() {
        assert!(look_at(BOOK.into(), None, |_| false).is_none(), "nobody chose it on this Mac");
        assert!(matches!(read_linked(BOOK), Err(HostError::InvalidArgument(why)) if why.contains("New Excel Link")));
        for no_file in ["/dev/zero", "/dev/null", "/usr"] {
            assert!(read_file(no_file).is_err(), "{no_file}");
        }
    }

    #[test]
    fn a_chart_on_the_next_slide_waits_for_its_own_answer() {
        let look_at = |path, known| look_at(path, known, |_| true);
        let found = pick(&read_book(BOOK).unwrap(), BOOK, "Revenue", false).unwrap();
        let chart = |_: &str| Some((model(SequenceChartKind::StackedColumn), Datasheet::from_rows("c", &found.rows)));
        let before = ExcelLink { hash: 1, ..found.link.clone() };
        let (first, second) = ([(1, "a", "tag a", found.link.clone())], [(2, "b", "tag b", before)]);
        let mut watch = Watch::default();
        watch.learn(256, Vec::from_iter(look_at(BOOK.into(), None)), &first, chart);
        let (known, state) = watch.states["tag a"].clone();
        assert_eq!(state, State::UpToDate);
        // Asked on the first slide, answered on the second: the file has not changed since the first chart saw it.
        watch.learn(256, Vec::from_iter(look_at(BOOK.into(), known)), &second, chart);
        assert!(!watch.states.contains_key("tag b"));
        watch.learn(256, Vec::from_iter(look_at(BOOK.into(), None)), &second, chart);
        assert_eq!(watch.states["tag b"].1, State::Changed(found.rows.clone()));
    }

    #[test]
    fn a_badge_says_what_an_update_changes() {
        // Direct 10.5, 12 and 14, Shop 7, 8 and 9.25, Online 3, 5 and 8.
        let found = pick(&read_book(BOOK).unwrap(), BOOK, "Revenue", false).unwrap();
        let before = ExcelLink { hash: 1, ..found.link.clone() };
        let slide = |link: ExcelLink| [(7, "c1", "tag", link)];
        let table = |edits: &[(usize, usize, &str)]| {
            let mut rows = found.rows.clone();
            edits.iter().for_each(|(row, col, text)| rows[*row][*col] = text.to_string());
            rows
        };
        // As the slide gives the sheet back.
        let sheet = |rows: &[Vec<String>]| Datasheet::from_xlsx_sheet(&Datasheet::from_rows("c1", rows).to_xlsx_sheet());
        let files = || Vec::from_iter(look_at(BOOK.into(), None, |_| true));
        let said = |watch: &Watch, slide_id: u32, link: &ExcelLink| serde_json::to_value(watch.badges(slide_id, &slide(link.clone()))).unwrap();
        let badge = |text: &str, detail: Option<&str>| serde_json::json!([{ "shape_id": 7, "element_id": "c1", "text": text, "detail": detail }]);
        let columns = model(SequenceChartKind::StackedColumn);
        let money = SequenceChartModel::new("c1", SequenceChartKind::StackedColumn, columns.bounds_pt);
        for (what, model, rows, detail) in [
            ("one number", &columns, table(&[(1, 2, "9")]), Some("9 → 12")),
            ("as the chart writes it", &money, table(&[(1, 2, "9")]), Some("$9M → $12M")),
            ("several", &columns, table(&[(1, 2, "9"), (2, 1, "6"), (3, 3, "1")]), Some("3 numbers changed")),
            ("none", &columns, table(&[]), None),
            ("one that looks the same", &columns, table(&[(1, 2, "12.1")]), None),
            ("a name and a number", &columns, table(&[(1, 0, "Direkt"), (1, 2, "9")]), Some("9 → 12")),
            ("a new row in the workbook", &columns, table(&[(1, 2, "9")])[..3].to_vec(), None),
            ("another table", &columns, rows("A,b,c,d\ne,1,2,3\nf,4,5,6\ng,7,8,9\n"), None),
        ] {
            let mut watch = Watch::default();
            watch.learn(256, files(), &slide(before.clone()), |_| Some((model.clone(), sheet(&rows))));
            assert_eq!(said(&watch, 256, &before), badge("Data changed · Update", detail), "{what}");
        }

        let (one, two) = (sheet(&table(&[(1, 2, "9")])), sheet(&table(&[(1, 2, "10")])));
        let mut watch = Watch::default();
        watch.learn(256, files(), &slide(before.clone()), |_| Some((columns.clone(), one.clone())));
        let known = watch.states["tag"].0;
        assert!(look_at(BOOK.into(), known, |_| true).is_none(), "the workbook is not read a second time");
        watch.learn(256, Vec::new(), &slide(before.clone()), |_| Some((columns.clone(), two.clone())));
        assert_eq!(said(&watch, 256, &before), badge("Data changed · Update", Some("10 → 12")), "somebody typed another number into the chart");
        assert_eq!(said(&watch, 257, &before), badge("Data changed · Update", None), "a copy on another slide can have other numbers");

        let lost = ExcelLink { name: Some("Gone".into()), ..before };
        watch.learn(256, files(), &slide(lost.clone()), |_| Some((columns.clone(), one.clone())));
        assert_eq!(said(&watch, 256, &lost), badge("Excel link lost · Choose Cells…", None));
        let gone = Seen { path: BOOK.into(), stamp: None, book: None };
        watch.learn(256, vec![gone], &slide(lost.clone()), |_| Some((columns.clone(), one.clone())));
        assert_eq!(said(&watch, 256, &lost), serde_json::json!([]), "without the workbook it is a normal chart");
    }

    #[test]
    fn a_linked_chart_says_how_it_stands() {
        let book = read_book(BOOK).unwrap();
        let found = pick(&book, "/Users/ana/start.xlsx", "Revenue", false).unwrap();
        let chart = Datasheet::from_rows("c", &found.rows);
        assert_eq!(compare(&found.link, &book, &chart), State::UpToDate);
        let before = ExcelLink { hash: 1, ..found.link.clone() };
        assert_eq!(compare(&before, &book, &chart), State::Changed(found.rows.clone()));
        let mut older = found.rows.clone();
        older[1][1] = "999".into();
        let [was, now] = [&older, &look(&book, &before, &Datasheet::from_rows("c", &older)).unwrap().rows].map(|rows| extract_series_from_datasheet(&Datasheet::from_rows("c", rows)));
        let new = changes(&model(SequenceChartKind::StackedColumn), &was, &now);
        assert_eq!((new.len(), new[0].old.as_str()), (1, "999"), "an update would replace this one");
        let mut without = book.clone();
        without.names.clear();
        let lost = compare(&found.link, &without, &chart);
        assert!(matches!(&lost, State::Lost(why) if why.contains("Revenue")), "{lost:?}");
        assert!(badge_text(&changed()).is_some() && badge_text(&lost).is_some());
        assert!(badge_text(&State::Away).is_none(), "a colleague without the workbook sees a normal chart");
        assert_eq!(link_row(3, &found.link, &changed(), 0).0, "Slide 3: start.xlsx, Revenue (changed)");
        let by_cells = pick(&book, "start.xlsx", "Notes!A1:A1", false).map(|found| link_row(1, &found.link, &State::Away, 0).0);
        assert_eq!(by_cells.unwrap(), "Slide 1: start.xlsx, Notes!A1:A1 (not found, or never chosen on this Mac)");
        assert!(matches!(read_book("/nowhere/plan.xlsx"), Err(HostError::InvalidArgument(why)) if why.contains("plan.xlsx") && !why.contains("nowhere")));
    }

    #[test]
    fn cells_that_were_never_confirmed_are_named_before_they_are_read() {
        let dir = std::env::temp_dir().join(format!("cc-yes-{}", std::process::id()));
        let file = dir.join("links.json");
        let link = |path: &str, cells: &str| ExcelLink { path: path.into(), cells: cells.into(), name: None, is_turned: false, hash: 7 };
        let budget = link("/Users/ana/Finance/budget.xlsx", "Data!B3:E7");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!is_known(&said_yes(&file), &budget), "nothing was confirmed on this Mac yet");
        say_yes(&file, std::slice::from_ref(&budget));
        assert!(is_known(&said_yes(&file), &budget));
        let again = ExcelLink { hash: 8, is_turned: true, ..budget.clone() };
        assert!(is_known(&said_yes(&file), &again), "new numbers or turned rows read the same cells");
        for other in [link(&budget.path, "Data!B3:E9"), link(&budget.path, "Salaries!B3:E7"), link("/Users/ana/Personal/budget.xlsx", "Data!B3:E7")] {
            assert!(!is_known(&said_yes(&file), &other), "{other:?}");
        }
        std::fs::write(&file, "half writ").unwrap();
        assert!(!is_known(&said_yes(&file), &budget), "a damaged list asks again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_question_names_the_workbook_and_the_cells() {
        let link = |cells: &str| ExcelLink { path: "/Users/ana/Finance/budget.xlsx".into(), cells: cells.into(), name: None, is_turned: false, hash: 0 };
        let dialog = question(&[link("Data!B3:E7"), link("Pay!A1:C9"), link("Data!B3:E7")]);
        assert_eq!(dialog.id, "data_links", "the answer comes back to the update of links");
        assert_eq!(dialog.fields[0].key, "confirm");
        assert_eq!(dialog.fields[0].kind, "lines");
        assert_eq!(dialog.fields[0].options, ["“budget.xlsx” in “Finance”: Data!B3:E7", "“budget.xlsx” in “Finance”: Pay!A1:C9"]);
    }

    #[test]
    fn the_answer_about_new_cells_is_for_the_deck_in_front() {
        with_fake(None, &[], |app| {
            fake_says(&[], &[("FullName", "/Plan.pptx")]);
            let (host, cells) = (fake_host(app), link("/Users/ana/plan.xlsx", "Plan!A1:D6"));
            assert!(host.is_in_another_deck(), "nothing was asked yet");
            host.ask(vec![((1, 7, "c1".into(), cells.clone()), cells)]);
            assert!(!host.is_in_another_deck(), "the badge on a chart asks without a question before it");
        });
    }

    #[test]
    fn a_formula_from_outside_is_a_name_on_the_chart() {
        let mut ds = chart_sheet("c", SequenceChartKind::StackedColumn, &rows("Segment,=1+1\n=2+2,5\n")).unwrap();
        let data = extract_series_from_datasheet(&ds);
        assert_eq!((data.categories.as_slice(), data.series[0].name.as_str()), (&["=1+1".to_string()][..], "=2+2"));
        // Also what is typed or pasted into a label on the slide: it is the name, not a sum.
        let bounds = cc_ooxml::persistence::RectPtBaseline { left: 0.0, top: 0.0, width: 400.0, height: 300.0 };
        let mut model = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, bounds);
        model.typed_labels.insert(1, "=3+3".into());
        take_typed(&mut model, &mut ds);
        assert_eq!(extract_series_from_datasheet(&ds).series[0].name, "=3+3");
        assert_eq!(ds.get_eval(1, 0), EvalValue::Text("=3+3".into()));
    }

    #[test]
    fn a_warning_stands_under_the_background_of_its_chart_and_is_only_to_read() {
        let shape = |shape_id, name: &str| ShapeSnapshot {
            shape_id,
            name: name.into(),
            bounds_pt: RectPt { left: 0.0, top: 0.0, width: 10.0, height: 10.0 },
            z_order: 0,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: false,
            text: None,
            tags: Vec::new(),
        };
        let shapes = [shape(7, "Title 1"), shape(9, "cc_chart_1_frame")];
        let said = ["cc_chart_1", "cc_chart_2"].map(|id| (id.to_string(), format!("Survival rises: {id}")));
        // The second chart is gone from the slide.
        let badges = rise_badges(&shapes, &said);
        assert_eq!(badges.len(), 1);
        assert_eq!((badges[0].shape_id, badges[0].element_id.as_str(), badges[0].text.as_str()), (9, "", "Survival rises: cc_chart_1"));
    }

    #[test]
    fn disconnected_source_watcher_clears_running_handle() {
        let (send, receive) = channel::<Vec<Seen>>();
        drop(send);
        WATCH.with_borrow_mut(|watch| {
            watch.running = Some(receive);
            watch.last = None;
        });

        let mut linked_shape = shape(9, &[(TAG_ELEMENT_ID, "c1"), (TAG_SOURCE, r#"{"path":"/Users/ana/budget.xlsx","cells":"Data!A1:B2","hash":1}"#)]);
        linked_shape.name = "c1_frame".into();
        let snap = view(vec![linked_shape]);
        with_fake(None, &[], |app| {
            let _ = fake_host(app).source_badges(&snap);
        });

        WATCH.with_borrow(|watch| {
            assert!(watch.running.is_none() && watch.last.is_some());
        });
        WATCH.take();
    }
}
