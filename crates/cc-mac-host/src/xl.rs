//! The Excel side of the library: the .xlam loads it as the .ppam does in PowerPoint.

use crate::com::{raw_bstr_string, ComDispatch, ComVariant, RawVariant, VariantOps, LCID, LOCALE_ENGLISH_US, VT_BOOL, VT_BSTR, VT_I4, VT_R8};
use crate::frameworks::{is_live_excel_process, PowerPointFrameworks};
use crate::mailbox::{self, Book, Kind, Request, Sheet, MAX_CELLS, MAX_TEXT};
use crate::sources::{said_yes, MAX_COLS, MAX_ROWS, YES_FILE};
use crate::{window, write_log_line};
use cc_core::math::{tc_round_1d, tc_round_2d};
use cc_datasheet::link::{cells_text, sheet_of};
use cc_office_com::HostError;
use cc_ooxml::xlsx::XlsxValue;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::{c_void, CStr};
use std::sync::atomic::Ordering;
use std::time::Duration;

const POWERPOINT: &CStr = c"com.microsoft.Powerpoint";
/// How long Excel waits for PowerPoint to take what a button asks for.
const PATIENCE: Duration = Duration::from_secs(5);
const VT_CY: u16 = 6;
const VT_DATE: u16 = 7;
const VT_ERROR: u16 = 10;
/// More than this is too slow to read at every change.
// lean: above it the badge only follows what is saved; read a range as one array when that hurts.
const MAX_LIVE_CELLS: usize = 5_000;

thread_local! {
    static EXCEL: RefCell<Option<ComDispatch>> = const { RefCell::new(None) };
}

/// `app` is Excel's Application, lent by VBA. Only inside Excel is it taken.
pub(crate) fn open(app: *mut c_void) -> bool {
    write_log_line(&format!("event=cc_xl_auto_open pid={} app_non_null={}", std::process::id(), !app.is_null()));
    if !is_live_excel_process() || app.is_null() {
        return false;
    }
    let Some(ole_auto) = PowerPointFrameworks::load_live().ole_auto else {
        write_log_line("event=xl_com_init ok=false reason=missing_ole_automation");
        return false;
    };
    LCID.store(LOCALE_ENGLISH_US, Ordering::Relaxed);
    match unsafe { ComDispatch::acquire_from_borrowed(app, VariantOps::from(ole_auto)) } {
        Ok(excel) => {
            EXCEL.with(|cell| *cell.borrow_mut() = Some(excel));
            true
        }
        Err(err) => {
            write_log_line(&format!("event=xl_com_init ok=false err=\"{err}\""));
            false
        }
    }
}

pub(crate) fn close() {
    EXCEL.with(|cell| cell.borrow_mut().take());
    if let Some(folder) = mailbox::folder() {
        mailbox::unpublish_all(&folder);
    }
    write_log_line(&format!("event=cc_xl_auto_close pid={}", std::process::id()));
}

fn kind_of(id: &str) -> Option<Kind> {
    match id {
        "ccXlBtnCreateChart" => Some(Kind::Create),
        "ccXlBtnUpdateChart" => Some(Kind::Update),
        _ => None,
    }
}

/// A click on one of our buttons. An error is for the user.
pub(crate) fn click(id: &str) -> Result<(), String> {
    let Some(kind) = kind_of(id) else { return Ok(()) };
    let excel = EXCEL.with(|cell| cell.borrow().clone()).ok_or("ConsultingCraft is not running. Open Excel again.")?;
    if !window::is_app_running(POWERPOINT) {
        return Err("Open PowerPoint with your presentation first. Then click again.".into());
    }
    let request = request(&excel, kind)?;
    let sheet = request.book.sheets.first().map(|sheet| sheet.name.clone());
    let posted = mailbox::folder().ok_or("no folder").and_then(|folder| mailbox::post(&folder, &request));
    let file = posted.map_err(|why| {
        write_log_line(&format!("event=xl_post ok=false reason=\"{why}\""));
        "These cells cannot be sent to PowerPoint. Select fewer of them.".to_string()
    })?;
    window::bring_forward(POWERPOINT);
    if !mailbox::wait_taken(&file, PATIENCE) {
        return Err("PowerPoint did not answer. Show one of your slides there, close any open window or slide show, and click again.".into());
    }
    // What is here may be newer than the file: PowerPoint is to see that from now on.
    if let Ok(book) = excel.get_dispatch("ActiveWorkbook") {
        publish(&book, sheet);
    }
    Ok(())
}

/// These sheets as Excel has them now. None when that is too much to read, or nothing.
fn snapshot(book: &ComDispatch, path: String, sheets: &BTreeSet<String>) -> Option<Book> {
    let worksheets = book.get_dispatch("Worksheets").ok()?;
    let (mut size, mut open) = (0_usize, Vec::new());
    for name in sheets {
        let sheet = worksheets.call_get_with_args("Item", &[ComVariant::from_str(name, book.ops())]);
        // One that was renamed or deleted stays as the file has it.
        let Some(sheet) = sheet.ok().and_then(ComVariant::into_dispatch) else { continue };
        let used = Block::of(&sheet.get_dispatch("UsedRange").ok()?).ok()?;
        size = size.saturating_add(used.size());
        if size > MAX_LIVE_CELLS {
            return None;
        }
        open.push(Sheet { name: name.clone(), part: None, cells: read_cells(&sheet, used).ok()? });
    }
    (!open.is_empty()).then(|| Book { path, sheets: open, names: names(book) })
}

/// Puts what Excel has of a workbook where PowerPoint looks, when cells of it are in a deck.
fn publish(book: &ComDispatch, also: Option<String>) {
    let (Some(folder), Ok(path)) = (mailbox::folder(), book.get_string("FullName")) else { return };
    let linked = said_yes(&YES_FILE).into_iter().filter(|(other, _)| mailbox::is_same_file(other, &path));
    let sheets: BTreeSet<String> = linked.flat_map(|(_, cells)| cells).filter_map(|cells| sheet_of(&cells)).chain(also).collect();
    if sheets.is_empty() {
        return;
    }
    match snapshot(book, path.clone(), &sheets) {
        Some(open) => {
            if let Err(why) = mailbox::publish(&folder, &open) {
                write_log_line(&format!("event=xl_publish ok=false reason=\"{why}\""));
            }
        }
        // Nothing old may stay.
        None => mailbox::unpublish(&folder, &path),
    }
}

/// `book` is lent by VBA.
fn lent(book: *mut c_void) -> Option<ComDispatch> {
    let ops = EXCEL.with(|cell| cell.borrow().as_ref().map(ComDispatch::ops))?;
    if book.is_null() {
        return None;
    }
    unsafe { ComDispatch::acquire_from_borrowed(book, ops) }.ok()
}

/// A workbook was changed, calculated, opened or saved. Nothing in it is written: that would empty Excel's Undo.
pub(crate) fn changed(book: *mut c_void) {
    if let Some(book) = lent(book) {
        publish(&book, None);
    }
}

pub(crate) fn closing(book: *mut c_void) {
    if let (Some(book), Some(folder)) = (lent(book), mailbox::folder()) {
        if let Ok(path) = book.get_string("FullName") {
            mailbox::unpublish(&folder, &path);
        }
    }
}

/// Cells of a sheet, rows and columns counted from 0. At least one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Block {
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

impl Block {
    fn of(range: &ComDispatch) -> Result<Self, HostError> {
        let count = |name| range.get_dispatch(name)?.get_i32("Count").map(|count| count.max(1) as usize);
        let at = |name| range.get_i32(name).map(|at| at.max(1) as usize - 1);
        Ok(Block { row: at("Row")?, col: at("Column")?, rows: count("Rows")?, cols: count("Columns")? })
    }

    fn within(self, other: Self) -> Option<Self> {
        let (row, col) = (self.row.max(other.row), self.col.max(other.col));
        let rows = (self.row + self.rows).min(other.row + other.rows).checked_sub(row)?;
        let cols = (self.col + self.cols).min(other.col + other.cols).checked_sub(col)?;
        (rows > 0 && cols > 0).then_some(Block { row, col, rows, cols })
    }

    fn around(self, other: Self) -> Self {
        let (row, col) = (self.row.min(other.row), self.col.min(other.col));
        let rows = (self.row + self.rows).max(other.row + other.rows) - row;
        let cols = (self.col + self.cols).max(other.col + other.cols) - col;
        Block { row, col, rows, cols }
    }

    fn size(self) -> usize {
        self.rows.saturating_mul(self.cols)
    }

    fn text(self, sheet: &str) -> String {
        cells_text(sheet, self.row, self.col, self.rows, self.cols)
    }
}

fn short(text: String) -> String {
    text.chars().take(MAX_TEXT).collect()
}

/// `CVErr(2007)` and its likes, as Excel writes them.
fn error_text(code: u32) -> String {
    match code & 0xFFFF {
        2000 => "#NULL!",
        2007 => "#DIV/0!",
        2023 => "#REF!",
        2029 => "#NAME?",
        2036 => "#NUM!",
        2042 => "#N/A",
        _ => "#VALUE!",
    }
    .to_string()
}

/// A `Value` of Excel as a cell of a workbook, with its number format where that says how to show it.
/// `text` is the value when it is one.
fn cell_value(raw: RawVariant, text: Option<String>, format: impl FnOnce() -> Option<String>) -> Option<(XlsxValue, Option<String>)> {
    let bits = raw.data[0];
    let (number, is_date) = match raw.vt {
        VT_BSTR => return Some((XlsxValue::String(short(text?)), None)),
        VT_BOOL => return Some((XlsxValue::Bool(bits as u16 != 0), None)),
        VT_ERROR => return Some((XlsxValue::Error(error_text(bits as u32)), None)),
        VT_R8 => (f64::from_bits(bits), false),
        VT_I4 => (f64::from(bits as u32 as i32), false),
        // A date says that it is one, in any language. A time of day stays a number.
        VT_DATE => (f64::from_bits(bits), f64::from_bits(bits) >= 1.0),
        // Money comes as a whole number of ten thousandths.
        VT_CY => (bits as i64 as f64 / 10_000.0, false),
        _ => return None,
    };
    if !number.is_finite() {
        return None;
    }
    let format = format().filter(|format| format != "General" && format.chars().count() <= MAX_TEXT);
    if !is_date {
        return Some((XlsxValue::Number(number), format));
    }
    // The first is the short date of the region, which a file writes as the second.
    let format = format.map(|format| if format == "m/d/yyyy" { "mm-dd-yy".into() } else { format });
    Some((XlsxValue::DateSerial(number), format))
}

type Cell = (u32, u32, XlsxValue, Option<String>);

/// Converts a column-major 2D matrix of `RawVariant` values (from `Range.Value`) into filled cells.
fn cells_from_matrix(
    block: Block,
    rows: usize,
    cols: usize,
    data: &[RawVariant],
    text_of: impl Fn(RawVariant) -> Option<String>,
    format_of: impl Fn(usize, usize) -> Option<String>,
) -> Option<Vec<Cell>> {
    if rows != block.rows || cols != block.cols || data.len() != rows.checked_mul(cols)? {
        return None;
    }
    let mut found = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let raw = data[c * rows + r];
            let (row, col) = (block.row + r, block.col + c);
            if let Some((value, format)) = cell_value(raw, text_of(raw), || format_of(row, col)) {
                found.push((row as u32, col as u32, value, format));
            }
        }
    }
    Some(found)
}

/// Every filled cell of a block. Uses a single bulk `Range.Value` SAFEARRAY read when available.
fn read_cells(sheet: &ComDispatch, block: Block) -> Result<Vec<Cell>, HostError> {
    let (cells, ops) = (sheet.get_dispatch("Cells")?, sheet.ops());
    let cell_at = |row: usize, col: usize| {
        let place = [row, col].map(|at| ComVariant::from_i32(at as i32 + 1, ops));
        // A type mismatch, as the COM wrapper calls an answer that is not an object.
        cells
            .call_get_with_args("Item", &place)?
            .into_dispatch()
            .ok_or_else(|| HostError::ComFailure { operation: "Cells.Item".into(), hresult: -2147352571 })
    };
    if block.size() > 1 {
        let range = cell_at(block.row, block.col)
            .and_then(|start| cell_at(block.row + block.rows - 1, block.col + block.cols - 1).map(|end| (start, end)))
            .and_then(|(start, end)| {
                sheet
                    .call_get_with_args("Range", &[ComVariant::from_dispatch(&start), ComVariant::from_dispatch(&end)])?
                    .into_dispatch()
                    .ok_or_else(|| HostError::ComFailure { operation: "Worksheet.Range".into(), hresult: -2147352571 })
            });
        // Not Value2, which gives a date as any number.
        if let Ok(value) = range.and_then(|r| r.get_prop("Value")) {
            let bulk = value.with_variant_matrix(|rows, cols, data, matrix_ops| {
                cells_from_matrix(
                    block,
                    rows,
                    cols,
                    data,
                    |raw| raw_bstr_string(raw, matrix_ops),
                    |row, col| cell_at(row, col).ok()?.get_string("NumberFormat").ok(),
                )
            });
            if let Some(Some(found)) = bulk {
                return Ok(found);
            }
        }
    }
    let mut found = Vec::new();
    for row in block.row..block.row + block.rows {
        for col in block.col..block.col + block.cols {
            let cell = cell_at(row, col)?;
            // Not Value2, which gives a date as any number.
            let value = cell.get_prop("Value")?;
            if let Some((value, format)) = cell_value(value.as_raw(), value.as_string(), || cell.get_string("NumberFormat").ok()) {
                found.push((row as u32, col as u32, value, format));
            }
        }
    }
    Ok(found)
}

/// The named ranges of a workbook. One that cannot be read is left out.
fn names(book: &ComDispatch) -> Vec<(String, String)> {
    let Ok(names) = book.get_dispatch("Names") else { return Vec::new() };
    let count = names.get_i32("Count").unwrap_or(0).clamp(0, MAX_TEXT as i32);
    let name = |i| {
        let name = names.call_get_with_args("Item", &[ComVariant::from_i32(i, book.ops())]).ok()?.into_dispatch()?;
        let (full, cells) = (name.get_string("Name").ok()?, name.get_string("RefersTo").ok()?);
        // One of a sheet is `Sheet1!Sales`.
        let short_name = full.rsplit('!').next()?.to_string();
        let cells = cells.strip_prefix('=')?.to_string();
        let fits = short_name.chars().count() <= MAX_TEXT && cells.chars().count() <= MAX_TEXT;
        (fits && !short_name.starts_with("_xlnm") && !short_name.starts_with("_xlfn")).then_some((short_name, cells))
    };
    (1..=count).filter_map(name).collect()
}

/// What a button sends: the selected cells, and enough of their sheet to find a chart's cells again.
fn request(excel: &ComDispatch, kind: Kind) -> Result<Request, String> {
    const SELECT: &str = "Select the cells of your table first.";
    let selection = excel.get_dispatch("Selection").map_err(|_| SELECT)?;
    if selection.get_dispatch("Areas").and_then(|areas| areas.get_i32("Count")).map_err(|_| SELECT)? != 1 {
        return Err("Select one block of cells, not several.".into());
    }
    let read = |err: HostError| {
        write_log_line(&format!("event=xl_read ok=false err=\"{err}\""));
        "Excel did not give these cells. Click a cell, then try again.".to_string()
    };
    let sheet = selection.get_dispatch("Worksheet").map_err(read)?;
    let book = sheet.get_dispatch("Parent").map_err(read)?;
    if book.get_string("Path").map_err(read)?.is_empty() {
        return Err("Save this workbook first, so that the chart can find it again. Then click again.".into());
    }
    let path = book.get_string("FullName").map_err(read)?;
    if ![".xlsx", ".xlsm", ".ods"].iter().any(|end| path.to_ascii_lowercase().ends_with(end)) {
        return Err("Save this workbook as .xlsx or .xlsm first. Then click again.".into());
    }
    let used = Block::of(&sheet.get_dispatch("UsedRange").map_err(read)?).map_err(read)?;
    let selected = Block::of(&selection).map_err(read)?.within(used).ok_or("These cells are empty. Select the cells of your table.")?;
    if selected.rows > MAX_ROWS || selected.cols > MAX_COLS {
        return Err(format!("This is too big for a chart. It can have {MAX_ROWS} rows and {MAX_COLS} columns."));
    }
    // lean: of a sheet with more cells than one message carries, only the table around the selection goes along.
    let is_whole = used.size() <= MAX_CELLS;
    let sent = if is_whole { used } else { Block::of(&selection.get_dispatch("CurrentRegion").map_err(read)?).map_err(read)?.around(selected) };
    if sent.size() > MAX_CELLS {
        return Err("There are too many cells around your selection. Put the table on a sheet of its own.".into());
    }
    let sheet_name = short(sheet.get_string("Name").map_err(read)?);
    let part = (!is_whole).then(|| sent.text(&sheet_name));
    let cells = read_cells(&sheet, sent).map_err(read)?;
    let names = names(&book);
    // A range with a name of its own keeps its link when rows come and go.
    let named = selection.get_dispatch("Name").and_then(|name| name.get_string("Name")).ok();
    let named = named.and_then(|full| full.rsplit('!').next().map(str::to_string));
    let chosen = named.filter(|name| names.iter().any(|(other, _)| other == name)).unwrap_or_else(|| selected.text(&sheet_name));
    Ok(Request::new(kind, chosen, Book { path, sheets: vec![Sheet { name: sheet_name, part, cells }], names }))
}

/// Excel's TCROUND of a range given row by row: a row or a column keeps its sum, a table those of
/// its rows and of its columns.
pub(crate) fn tc_round(values: &[f64], columns: usize, digits: i32) -> Vec<f64> {
    // The math only rounds behind the point, so for tens and hundreds the numbers are made smaller first.
    let digits = digits.clamp(-15, 15);
    let step = 10f64.powi((-digits).max(0));
    let small: Vec<f64> = values.iter().map(|v| v / step).collect();
    let rounded = if columns == 1 || columns == small.len() {
        tc_round_1d(&small, digits)
    } else {
        tc_round_2d(&small.chunks(columns).map(<[f64]>::to_vec).collect::<Vec<_>>(), digits).concat()
    };
    rounded.into_iter().map(|v| v * step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_says, with_fake};
    use crate::cc_xl_tcround;

    #[test]
    fn every_button_in_the_excel_ribbon_does_something() {
        let xml = include_str!("../../../macos/ribbon/customUI14.excel.xml");
        let ids: Vec<&str> = xml.split("<button id=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert_eq!(ids.iter().map(|id| kind_of(id)).collect::<Vec<_>>(), [Some(Kind::Create), Some(Kind::Update)]);
    }

    #[test]
    fn blocks_of_cells_meet_and_grow() {
        let block = |row, col, rows, cols| Block { row, col, rows, cols };
        let used = block(0, 0, 10, 5);
        assert_eq!(block(2, 1, 100, 100).within(used), Some(block(2, 1, 8, 4)), "whole columns end where the sheet does");
        assert_eq!(block(10, 0, 1, 1).within(used), None);
        assert_eq!(block(0, 0, 3, 3).around(block(5, 4, 2, 2)), block(0, 0, 7, 6));
    }

    #[test]
    fn the_values_of_excel_become_cells_of_a_workbook() {
        let value = |vt, data: u64, format: &'static str| cell_value(RawVariant { vt, data: [data, 0], ..Default::default() }, None, || Some(format.to_string()));
        let number = |number: f64, format| value(VT_R8, number.to_bits(), format);
        let date = |number: f64, format| value(VT_DATE, number.to_bits(), format);
        assert_eq!(number(0.5, "0%"), Some((XlsxValue::Number(0.5), Some("0%".into()))));
        assert_eq!(number(1.5, "General"), Some((XlsxValue::Number(1.5), None)));
        assert!(matches!(number(1.5, "Estándar"), Some((XlsxValue::Number(_), _))), "no letter of a format makes a date");
        assert_eq!(date(46023.0, "m/d/yyyy"), Some((XlsxValue::DateSerial(46023.0), Some("mm-dd-yy".into()))));
        assert_eq!(date(46023.0, "mmm yy"), Some((XlsxValue::DateSerial(46023.0), Some("mmm yy".into()))));
        assert_eq!(date(0.5, "h:mm"), Some((XlsxValue::Number(0.5), Some("h:mm".into()))), "a time of day");
        assert_eq!(value(VT_CY, 12_345_000, "General"), Some((XlsxValue::Number(1234.5), None)));
        assert_eq!(number(f64::INFINITY, "General"), None);
        let text = cell_value(RawVariant { vt: VT_BSTR, ..Default::default() }, Some("é".repeat(2_000)), || None);
        assert!(matches!(text, Some((XlsxValue::String(text), None)) if text.chars().count() == MAX_TEXT));
        assert_eq!(value(VT_BOOL, 0xFFFF, ""), Some((XlsxValue::Bool(true), None)));
        assert_eq!([2007, 2042, 9999].map(|code| error_text(0x800A_0000 + code)), ["#DIV/0!", "#N/A", "#VALUE!"]);
    }

    #[test]
    fn bulk_matrix_reads_column_major_and_only_asks_format_for_numbers() {
        let block = Block { row: 2, col: 1, rows: 2, cols: 2 };
        let num = |n: f64| RawVariant { vt: VT_R8, data: [n.to_bits(), 0], ..Default::default() };
        let bstr = RawVariant { vt: VT_BSTR, ..Default::default() };
        let empty = RawVariant::default();
        // Column-major: col 0 = [10.0, empty], col 1 = [bstr, 20.0].
        let data = [num(10.0), empty, bstr, num(20.0)];
        let queried = RefCell::new(Vec::new());
        let found = cells_from_matrix(
            block,
            2,
            2,
            &data,
            |raw| (raw.vt == VT_BSTR).then(|| "Hi".to_string()),
            |r, c| {
                queried.borrow_mut().push((r, c));
                Some("0.0".to_string())
            },
        )
        .unwrap();
        assert_eq!(
            found,
            vec![
                (2, 1, XlsxValue::Number(10.0), Some("0.0".into())),
                (2, 2, XlsxValue::String("Hi".into()), None),
                (3, 2, XlsxValue::Number(20.0), Some("0.0".into())),
            ]
        );
        assert_eq!(*queried.borrow(), vec![(2, 1), (3, 2)]);
        assert_eq!(cells_from_matrix(block, 1, 2, &data[..2], |_| None, |_, _| None), None);
    }

    #[test]
    fn the_linked_sheets_of_an_open_workbook_are_taken_as_they_are() {
        let sheets = BTreeSet::from(["Data".to_string()]);
        let take = |numbers: &'static [(&'static str, i32)]| {
            with_fake(None, &[], |book| {
                fake_says(numbers, &[("RefersTo", "=Data!$A$1"), ("Name", "Data")]);
                snapshot(book, "/x/a.xlsx".into(), &sheets)
            })
            .1
        };
        let book = take(&[("Count", 1), ("Row", 1), ("Column", 1), ("Value", 7)]).unwrap();
        assert_eq!((book.path.as_str(), book.sheets[0].cells.as_slice()), ("/x/a.xlsx", &[(0, 0, XlsxValue::Number(7.0), None)][..]));
        assert_eq!(take(&[("Count", 100), ("Row", 1), ("Column", 1)]), None, "too much to read at every change");
    }

    #[test]
    fn the_selection_is_read_with_the_sheet_around_it() {
        let ask = |numbers: &'static [(&'static str, i32)], texts: &'static [(&'static str, &'static str)]| {
            with_fake(None, &[], |excel| {
                fake_says(numbers, texts);
                request(excel, Kind::Update)
            })
            .1
        };
        const NUMBERS: &[(&str, i32)] = &[("Count", 1), ("Row", 1), ("Column", 1), ("Value", 42)];
        let request = ask(NUMBERS, &[("Path", "/x"), ("FullName", "/x/a.xlsx"), ("Name", "Data"), ("NumberFormat", "General"), ("RefersTo", "=Data!$A$1")]).unwrap();
        assert_eq!((request.kind, request.cells.as_str(), request.book.path.as_str()), (Kind::Update, "Data!A1:A1", "/x/a.xlsx"));
        assert_eq!(request.book.sheets[0].cells, [(0, 0, XlsxValue::Number(42.0), None)]);
        assert_eq!(request.book.names, [("Data".to_string(), "Data!$A$1".to_string())]);
        assert!(ask(NUMBERS, &[("Path", "")]).unwrap_err().starts_with("Save this workbook first"));
        assert!(ask(NUMBERS, &[("Path", "/x"), ("FullName", "/x/a.xlsb")]).unwrap_err().contains(".xlsx"));
        assert!(ask(&[("Count", 2)], &[]).unwrap_err().contains("one block"));
    }

    fn round(values: &[f64], rows: i32, columns: i32, digits: i32) -> Option<Vec<f64>> {
        let mut out = vec![f64::NAN; values.len()];
        (cc_xl_tcround(values.as_ptr(), rows, columns, digits, out.as_mut_ptr()) == 1).then_some(out)
    }

    #[test]
    fn a_row_and_a_column_keep_their_sum() {
        let thirds = [100.0 / 3.0; 3];
        for (rows, columns) in [(1, 3), (3, 1)] {
            assert_eq!(round(&thirds, rows, columns, 1), Some(vec![33.4, 33.3, 33.3]));
        }
    }

    #[test]
    fn a_table_keeps_the_sums_of_its_rows_and_of_its_columns() {
        #[rustfmt::skip]
        let values = [
            8.33, 8.34, 8.34,
            8.33, 8.34, 8.34,
            8.33, 8.34, 8.34,
            8.33, 8.34, 8.29,
        ];
        let out = round(&values, 4, 3, 1).unwrap();
        let tenths = |v: f64| (v * 10.0).round();
        for r in 0..4 {
            let sum = |of: &[f64]| of[r * 3..r * 3 + 3].iter().sum::<f64>();
            assert_eq!(tenths(out[r * 3..r * 3 + 3].iter().sum()), tenths(sum(&values)), "row {r}: {out:?}");
        }
        for c in 0..3 {
            let sum = |of: &[f64]| of.iter().skip(c).step_by(3).sum::<f64>();
            assert_eq!(tenths(sum(&out)), tenths(sum(&values)), "column {c}: {out:?}");
        }
        assert!(out.iter().zip(values).all(|(o, v)| (o - v).abs() < 0.1), "{out:?}");
    }

    #[test]
    fn negative_digits_round_to_tens_and_hundreds() {
        assert_eq!(round(&[150.0, 250.0, 340.0], 1, 3, -2), Some(vec![200.0, 200.0, 300.0]));
        assert_eq!(round(&[15.0, 25.0, 34.0, 26.0], 2, 2, -1), Some(vec![20.0, 20.0, 30.0, 30.0]));
    }

    #[test]
    fn a_size_that_makes_no_sense_is_turned_down() {
        let mut out = [0.0];
        let one = [1.0];
        assert_eq!(cc_xl_tcround(std::ptr::null(), 1, 1, 0, out.as_mut_ptr()), 0);
        assert_eq!(cc_xl_tcround(one.as_ptr(), 1, 1, 0, std::ptr::null_mut()), 0);
        for (rows, columns) in [(0, 1), (1, -1), (100_001, 1), (1_000, 1_000), (i32::MAX, i32::MAX)] {
            assert_eq!(cc_xl_tcround(one.as_ptr(), rows, columns, 0, out.as_mut_ptr()), 0, "{rows}x{columns}");
        }
    }
}
