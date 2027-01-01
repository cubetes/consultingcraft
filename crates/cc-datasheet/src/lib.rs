pub mod clipboard;
pub mod formula;
pub mod link;

pub use clipboard::{is_missing, parse_clipboard, parse_csv, parse_numeric_token, ClipboardFormat, ParsedTable};
pub use formula::{evaluate_formula, tc_round_1d, EvalValue, Work};

use cc_ooxml::xlsx::{col_to_letters, XlsxCell, XlsxSheet, XlsxValue, XlsxWorkbook};
use formula::{reorder_formula_refs, shift_formula_refs, transpose_formula_refs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_UNDO_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellInput {
    pub raw: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_fmt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgb: Option<u32>,
    /// A name that was guessed, until it is confirmed or typed over. The mark moves with its cell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guessed: bool,
}

impl CellInput {
    pub fn new(raw: impl Into<String>) -> Self {
        Self {
            raw: raw.into(),
            guessed: false,
            num_fmt: None,
            fill_rgb: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DatasheetSnapshot {
    rows: usize,
    cols: usize,
    cells: BTreeMap<(usize, usize), CellInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasheetGridSnapshot {
    pub title: String,
    pub rows: usize,
    pub cols: usize,
    pub col_headers: Vec<String>,
    pub raw_grid: Vec<Vec<String>>,
    pub display_grid: Vec<Vec<String>>,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Debug, Clone)]
pub struct Datasheet {
    pub title: String,
    pub rows: usize,
    pub cols: usize,
    pub cells: BTreeMap<(usize, usize), CellInput>,
    pub evaluated: BTreeMap<(usize, usize), EvalValue>,
    undo_stack: Vec<DatasheetSnapshot>,
    redo_stack: Vec<DatasheetSnapshot>,
}

/// Far more than a chart can show. Charts are drawn from every cell between A1 and the last one, so one cell far away
/// would fill the memory.
pub const MAX_CELLS: usize = 250_000;

impl Datasheet {
    pub fn new(title: impl Into<String>, rows: usize, cols: usize) -> Self {
        Self {
            title: title.into(),
            rows: rows.max(1),
            cols: cols.max(1),
            cells: BTreeMap::new(),
            evaluated: BTreeMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn from_xlsx(wb: &XlsxWorkbook) -> Self {
        let Some(sheet) = wb.sheets.first() else {
            return Self::new("Sheet1", 6, 4);
        };
        Self::from_xlsx_sheet(sheet)
    }

    pub fn from_xlsx_sheet(sheet: &XlsxSheet) -> Self {
        let (max_r, max_c) = sheet.dimensions();
        let mut ds = Self::new(sheet.name.clone(), max_r.max(6), max_c.max(4));
        for (&(r, c), cell) in &sheet.cells {
            let raw = if let Some(ref f) = cell.formula {
                if f.starts_with('=') {
                    f.clone()
                } else {
                    format!("={f}")
                }
            } else {
                match &cell.value {
                    XlsxValue::Empty => String::new(),
                    XlsxValue::Number(v) | XlsxValue::DateSerial(v) => {
                        formula::format_number(*v, None)
                    }
                    XlsxValue::String(s) => as_text(s),
                    XlsxValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
                    XlsxValue::Error(e) => e.clone(),
                }
            };
            if !raw.is_empty() || cell.num_fmt.is_some() || cell.fill_rgb.is_some() {
                ds.cells.insert(
                    (r, c),
                    CellInput {
                        guessed: false,
                        raw,
                        num_fmt: cell.num_fmt.clone(),
                        fill_rgb: cell.fill_rgb,
                    },
                );
            }
        }
        ds.recalculate();
        ds
    }

    pub fn to_xlsx_sheet(&mut self) -> XlsxSheet {
        self.recalculate();
        let mut sheet = XlsxSheet::new(if self.title.is_empty() {
            "Sheet1".to_string()
        } else {
            self.title.clone()
        });
        for (&(r, c), input) in &self.cells {
            let is_formula = is_formula(&input.raw);
            let eval = self.evaluated.get(&(r, c)).cloned().unwrap_or(EvalValue::Empty);
            let value = match eval {
                EvalValue::Empty => XlsxValue::Empty,
                EvalValue::Number(v) => XlsxValue::Number(v),
                EvalValue::Text(s) => XlsxValue::String(s),
                EvalValue::Bool(b) => XlsxValue::Bool(b),
                EvalValue::Array(arr) => {
                    XlsxValue::String(EvalValue::Array(arr).display_string(None))
                }
                EvalValue::Error(e) => XlsxValue::Error(e),
            };
            sheet.set(
                r,
                c,
                XlsxCell {
                    value,
                    formula: is_formula.then(|| input.raw.trim().to_string()),
                    num_fmt: input.num_fmt.clone(),
                    fill_rgb: input.fill_rgb,
                },
            );
        }
        sheet
    }

    pub fn to_xlsx(&mut self) -> XlsxWorkbook {
        XlsxWorkbook::single_sheet(self.to_xlsx_sheet())
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(DatasheetSnapshot {
            rows: self.rows,
            cols: self.cols,
            cells: self.cells.clone(),
        });
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(DatasheetSnapshot {
            rows: self.rows,
            cols: self.cols,
            cells: self.cells.clone(),
        });
        self.rows = prev.rows;
        self.cols = prev.cols;
        self.cells = prev.cells;
        self.recalculate();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(DatasheetSnapshot {
            rows: self.rows,
            cols: self.cols,
            cells: self.cells.clone(),
        });
        self.rows = next.rows;
        self.cols = next.cols;
        self.cells = next.cells;
        self.recalculate();
        true
    }

    /// Marks these cells as guessed. One without anything in it cannot be.
    pub fn mark(&mut self, cells: &[(usize, usize)]) {
        for cell in cells {
            if let Some(cell) = self.cells.get_mut(cell) {
                cell.guessed = true;
            }
        }
    }

    pub fn marked(&self) -> Vec<(usize, usize)> {
        self.cells.iter().filter(|(_, cell)| cell.guessed).map(|(at, _)| *at).collect()
    }

    /// Takes all marks away for good: no step back brings them again.
    pub fn unmark(&mut self) {
        let steps = self.undo_stack.iter_mut().chain(&mut self.redo_stack).map(|step| &mut step.cells);
        for cell in steps.chain(std::iter::once(&mut self.cells)).flat_map(|cells| cells.values_mut()) {
            cell.guessed = false;
        }
    }

    pub fn set_cell(&mut self, row: usize, col: usize, raw: impl Into<String>) {
        self.set_cells([(row, col, raw.into())]);
    }

    /// Several cells as one step to undo.
    pub fn set_cells(&mut self, cells: impl IntoIterator<Item = (usize, usize, String)>) {
        self.push_undo();
        for (row, col, raw_s) in cells {
            if row + 1 > self.rows {
                self.rows = row + 1;
            }
            if col + 1 > self.cols {
                self.cols = col + 1;
            }
            if raw_s.is_empty() {
                self.cells.remove(&(row, col));
            } else {
                let entry = self.cells.entry((row, col)).or_insert_with(|| CellInput::new(""));
                entry.guessed &= entry.raw == raw_s;
                entry.raw = raw_s;
            }
        }
        self.recalculate();
    }

    pub fn paste_clipboard(&mut self, start_row: usize, start_col: usize, input: &str) -> Result<ClipboardFormat, String> {
        let parsed = parse_clipboard(input)?;
        if parsed.rows.is_empty() {
            return Ok(parsed.format);
        }
        self.push_undo();
        self.put_rows(start_row, start_col, &parsed.rows);
        Ok(parsed.format)
    }

    /// A sheet with just these cells.
    pub fn from_rows(title: impl Into<String>, rows: &[Vec<String>]) -> Self {
        let mut ds = Self::new(title, 6, 4);
        ds.put_rows(0, 0, rows);
        ds
    }

    fn put_rows(&mut self, start_row: usize, start_col: usize, rows: &[Vec<String>]) {
        for (dr, rvals) in rows.iter().enumerate() {
            let r = start_row + dr;
            if r + 1 > self.rows {
                self.rows = r + 1;
            }
            for (dc, val) in rvals.iter().enumerate() {
                let c = start_col + dc;
                if c + 1 > self.cols {
                    self.cols = c + 1;
                }
                if val.is_empty() {
                    self.cells.remove(&(r, c));
                } else {
                    let raw = as_text(val);
                    let guessed = self.cells.get(&(r, c)).is_some_and(|cell| cell.guessed && cell.raw == raw);
                    self.cells.insert((r, c), CellInput { guessed, ..CellInput::new(raw) });
                }
            }
        }
        self.recalculate();
    }

    pub fn transpose(&mut self) {
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if is_formula(&cell.raw) {
                cell.raw = transpose_formula_refs(&cell.raw);
            }
            next.insert((c, r), cell);
        }
        std::mem::swap(&mut self.rows, &mut self.cols);
        self.cells = next;
        self.recalculate();
    }

    /// Puts the rows, or the columns, into a new order as one step to undo: `order[new] = old`, and what stands past its end
    /// stays. `false` when that is no new order.
    pub fn reorder(&mut self, is_cols: bool, order: &[usize]) -> bool {
        let count = if is_cols { self.cols } else { self.rows };
        let mut new_of = vec![usize::MAX; order.len()];
        for (new, &old) in order.iter().enumerate() {
            let Some(place) = new_of.get_mut(old).filter(|place| **place == usize::MAX) else { return false };
            *place = new;
        }
        if order.len() > count || order.iter().enumerate().all(|(new, &old)| new == old) {
            return false;
        }
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if is_formula(&cell.raw) {
                cell.raw = reorder_formula_refs(&cell.raw, is_cols, &new_of);
            }
            let moved = |at: usize| new_of.get(at).copied().unwrap_or(at);
            next.insert(if is_cols { (r, moved(c)) } else { (moved(r), c) }, cell);
        }
        self.cells = next;
        self.recalculate();
        true
    }

    pub fn insert_row(&mut self, at: usize) {
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if is_formula(&cell.raw) {
                cell.raw = shift_formula_refs(&cell.raw, Some((at, 1)), None);
            }
            let nr = if r >= at { r + 1 } else { r };
            next.insert((nr, c), cell);
        }
        self.rows += 1;
        self.cells = next;
        self.recalculate();
    }

    pub fn delete_row(&mut self, at: usize) {
        if self.rows <= 1 || at >= self.rows {
            return;
        }
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if r == at {
                continue;
            }
            if is_formula(&cell.raw) {
                cell.raw = shift_formula_refs(&cell.raw, Some((at + 1, -1)), None);
            }
            let nr = if r > at { r - 1 } else { r };
            next.insert((nr, c), cell);
        }
        self.rows -= 1;
        self.cells = next;
        self.recalculate();
    }

    pub fn insert_col(&mut self, at: usize) {
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if is_formula(&cell.raw) {
                cell.raw = shift_formula_refs(&cell.raw, None, Some((at, 1)));
            }
            let nc = if c >= at { c + 1 } else { c };
            next.insert((r, nc), cell);
        }
        self.cols += 1;
        self.cells = next;
        self.recalculate();
    }

    pub fn delete_col(&mut self, at: usize) {
        if self.cols <= 1 || at >= self.cols {
            return;
        }
        self.push_undo();
        let mut next = BTreeMap::new();
        for ((r, c), mut cell) in std::mem::take(&mut self.cells) {
            if c == at {
                continue;
            }
            if is_formula(&cell.raw) {
                cell.raw = shift_formula_refs(&cell.raw, None, Some((at + 1, -1)));
            }
            let nc = if c > at { c - 1 } else { c };
            next.insert((r, nc), cell);
        }
        self.cols -= 1;
        self.cells = next;
        self.recalculate();
    }

    pub fn get_raw(&self, row: usize, col: usize) -> &str {
        self.cells.get(&(row, col)).map(|c| c.raw.as_str()).unwrap_or("")
    }

    /// What a cell with a name says: as `get_raw`, without the apostrophe that keeps it text.
    pub fn get_label(&self, row: usize, col: usize) -> &str {
        let raw = self.get_raw(row, col);
        kept_text(raw).unwrap_or(raw)
    }

    pub fn get_eval(&self, row: usize, col: usize) -> EvalValue {
        self.evaluated.get(&(row, col)).cloned().unwrap_or(EvalValue::Empty)
    }

    pub fn recalculate(&mut self) {
        let evaluate = |keys: Vec<(usize, usize)>| {
            let mut cache: BTreeMap<(usize, usize), EvalValue> = BTreeMap::new();
            let mut work = Work::default();
            for key in keys {
                let val = eval_cell_recursive(key.0, key.1, &self.cells, &mut work, &mut cache);
                cache.insert(key, val);
            }
            (cache, work.is_too_deep)
        };
        let (mut evaluated, is_too_deep) = evaluate(self.cells.keys().copied().collect());
        if is_too_deep {
            // A long list that adds up from below: from its end, each cell finds the next one worked out.
            let (from_below, is_still_too_deep) = evaluate(self.cells.keys().rev().copied().collect());
            if !is_still_too_deep {
                evaluated = from_below;
            }
        }
        self.evaluated = evaluated;
    }

    pub fn grid_snapshot(&self) -> DatasheetGridSnapshot {
        let mut raw_grid = Vec::with_capacity(self.rows);
        let mut display_grid = Vec::with_capacity(self.rows);
        for r in 0..self.rows {
            let mut rr = Vec::with_capacity(self.cols);
            let mut dd = Vec::with_capacity(self.cols);
            for c in 0..self.cols {
                rr.push(self.get_raw(r, c).to_string());
                dd.push(self.get_eval(r, c).display_string(None));
            }
            raw_grid.push(rr);
            display_grid.push(dd);
        }
        DatasheetGridSnapshot {
            title: self.title.clone(),
            rows: self.rows,
            cols: self.cols,
            col_headers: (0..self.cols).map(col_to_letters).collect(),
            raw_grid,
            display_grid,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        }
    }
}

/// A cell with nothing but `=` is a mark: it makes a waterfall column a total.
fn is_formula(raw: &str) -> bool {
    let raw = raw.trim();
    raw.len() > 1 && raw.starts_with('=')
}

/// An apostrophe in front keeps a cell text, as in Excel. None when there is no formula behind one.
fn kept_text(raw: &str) -> Option<&str> {
    raw.trim().strip_prefix('\'').filter(|rest| is_formula(rest))
}

/// For what comes from a file, the clipboard or a label on the slide: only what the user types into the sheet is a formula.
pub fn as_text(raw: &str) -> String {
    if is_formula(raw) { format!("'{raw}") } else { raw.into() }
}

fn eval_cell_recursive(
    row: usize,
    col: usize,
    cells: &BTreeMap<(usize, usize), CellInput>,
    work: &mut Work,
    cache: &mut BTreeMap<(usize, usize), EvalValue>,
) -> EvalValue {
    if let Some(cached) = cache.get(&(row, col)) {
        return cached.clone();
    }
    let Some(input) = cells.get(&(row, col)) else {
        return EvalValue::Empty;
    };
    let raw = input.raw.trim();
    if raw.is_empty() {
        return EvalValue::Empty;
    }
    if let Some(text) = kept_text(raw) {
        return EvalValue::Text(text.to_string());
    }
    if is_formula(raw) {
        if !work.begin((row, col)) {
            return EvalValue::Error("#CYCLE!".into());
        }
        let val = formula::evaluate_formula_with(
            raw,
            work,
            &mut |rr, cc, work| eval_cell_recursive(rr, cc, cells, work, cache),
            Some(cells),
        );
        work.end((row, col));
        // Also a circle: whoever meets one is on it or needs it, so the answer is the same from everywhere.
        cache.insert((row, col), val.clone());
        return val;
    }
    let val = if raw.eq_ignore_ascii_case("true") {
        EvalValue::Bool(true)
    } else if raw.eq_ignore_ascii_case("false") {
        EvalValue::Bool(false)
    } else if let Some(n) = raw.parse::<f64>().ok().filter(|n| n.is_finite()) {
        EvalValue::Number(if n == 0.0 { 0.0 } else { n })
    } else if let Some(n) = parse_numeric_token(raw) {
        EvalValue::Number(n)
    } else {
        EvalValue::Text(raw.to_string())
    };
    cache.insert((row, col), val.clone());
    val
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_moves_with_its_cell_and_goes_with_another_text() {
        let rows: Vec<Vec<String>> = [["", "A", "B"], ["x", "1", "2"], ["y", "3", "4"]].iter().map(|row| row.iter().map(ToString::to_string).collect()).collect();
        let mut ds = Datasheet::from_rows("s", &rows);
        ds.mark(&[(0, 1), (2, 0), (9, 9)]);
        assert_eq!(ds.marked(), [(0, 1), (2, 0)]);
        ds.set_cell(0, 1, "A");
        ds.insert_row(1);
        ds.insert_col(1);
        assert_eq!(ds.marked(), [(0, 2), (3, 0)]);
        ds.delete_col(1);
        ds.delete_row(1);
        ds.transpose();
        assert_eq!(ds.marked(), [(0, 2), (1, 0)]);
        ds.transpose();
        assert!(ds.reorder(false, &[0, 2, 1]));
        assert_eq!(ds.marked(), [(0, 1), (1, 0)]);
        ds.paste_clipboard(0, 1, "A").unwrap();
        assert_eq!(ds.marked(), [(0, 1), (1, 0)]);
        ds.set_cell(0, 1, "Q1");
        assert_eq!(ds.marked(), [(1, 0)]);
        ds.undo();
        assert_eq!(ds.marked(), [(0, 1), (1, 0)]);
        // Confirmed for good: an earlier step does not bring them back.
        ds.unmark();
        ds.undo();
        assert!(ds.marked().is_empty());
    }

    /// Fails instead of standing still. The stack is as big as that of PowerPoint; if it overflows, the test run ends.
    fn soon<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::Builder::new().stack_size(8 << 20).spawn(move || send.send(work())).unwrap();
        receive.recv_timeout(std::time::Duration::from_secs(10)).unwrap_or_else(|_| panic!("{what} takes too long"))
    }

    fn sheet(cells: impl IntoIterator<Item = (usize, usize, String)>) -> Datasheet {
        let mut ds = Datasheet::new("From a stranger", 6, 4);
        ds.cells = cells.into_iter().map(|(row, col, raw)| ((row, col), CellInput::new(raw))).collect();
        ds.recalculate();
        ds
    }

    #[test]
    fn a_formula_made_to_overflow_the_stack_is_an_error() {
        for formula in [
            format!("={}1{}", "(".repeat(30_000), ")".repeat(30_000)),
            format!("={}1", "-".repeat(4_000)),
            format!("=1{}", "^1".repeat(4_000)),
            format!("={}1{}", "SUM(".repeat(2_000), ")".repeat(2_000)),
        ] {
            let name = formula[..12].to_string();
            let value = soon("the formula", move || sheet([(0, 0, formula)]).get_eval(0, 0));
            assert!(matches!(value, EvalValue::Error(_)), "{name}: {value:?}");
        }
        // Down one column and up the next, so it is too deep from either end.
        let chain = (0..60_000).flat_map(|row| [(row, 0, format!("=A{}+1", row + 2)), (row, 1, if row == 0 { "=A1".into() } else { format!("=B{row}+1") })]);
        let ds = soon("the chain", move || sheet(chain));
        assert_eq!(ds.get_eval(59_999, 0), EvalValue::Number(1.0));
        assert!(matches!(ds.get_eval(0, 1), EvalValue::Error(_)));
    }

    #[test]
    fn formulas_people_write_have_room() {
        let below = soon("a list that adds up from below", || sheet((0..5_000).map(|row| (row, 0, format!("=A{}+1", row + 2)))));
        assert_eq!([0, 4_999].map(|row| below.get_eval(row, 0)), [5_000.0, 1.0].map(EvalValue::Number));
        let ones = (0..5_000).map(|row| (row, 0, "1".to_string()));
        let running = (0..5_000).map(|row| (row, 1, format!("=SUM(A$1:A{})", row + 1)));
        let running = soon("running totals", move || sheet(ones.chain(running)));
        assert_eq!(running.get_eval(4_999, 1), EvalValue::Number(5_000.0));
        let long: String = (0..700).map(|row| format!("+A{}", row + 1)).collect();
        let cells = (0..700).map(|row| (row, 0, "1".to_string())).chain([(0, 1, format!("={}", &long[1..])), (1, 1, "=((((((((1+1))))))))".into()), (2, 1, "=SUM(A1:A1048576)".into())]);
        let ds = sheet(cells);
        assert_eq!([0, 1, 2].map(|row| ds.get_eval(row, 1)), [700.0, 2.0, 700.0].map(EvalValue::Number));
    }

    #[test]
    fn a_sheet_made_to_keep_powerpoint_busy_ends_soon() {
        let far = soon("a range without an end", || sheet([(0, 0, "=SUM(B1:B9000000000000)".into()), (1, 0, "7".into())]));
        assert!(matches!(far.get_eval(0, 0), EvalValue::Error(_)));
        assert_eq!(far.get_eval(1, 0), EvalValue::Number(7.0));

        // Each cell asks the next one twice, and the last one asks itself.
        let circle = (0..60).map(|row| (row, 0, format!("=A{0}+A{0}", (row + 2).min(60))));
        let doubled = circle.map(|(row, col, raw)| (row, col, raw.replace("=A", "=SUM(A").replace("+A", ",A") + ")"));
        let ds = soon("a circle", move || sheet(doubled));
        assert_eq!(ds.get_eval(0, 0), EvalValue::Error("#CYCLE!".into()));

        // Every sum has all the rows below it.
        let sums = (0..12_000).map(|row| (row, 0, format!("=SUM(A{}:A12001)", row + 2)));
        soon("a pile of sums", move || sheet(sums));

        // A long list, asked for again and again.
        let list = (0..5_000).map(|row| (row, 1, "1".to_string())).chain([(0, 0, "=TCROUND(B1:B5000)".into())]);
        let many = (1..5_000).map(|row| (row, 0, "=SUM(A1,A1,A1,A1,A1,A1,A1,A1,A1,A1)".to_string()));
        soon("a list of lists", move || sheet(list.chain(many)));
    }

    #[test]
    fn evaluates_core_formulas_precedence_and_absolute_refs() {
        let mut ds = Datasheet::new("Test", 6, 4);
        ds.set_cell(0, 0, "Item");
        ds.set_cell(0, 1, "Val");
        ds.set_cell(1, 1, "10");
        ds.set_cell(2, 1, "20");
        ds.set_cell(3, 1, "30");
        ds.set_cell(4, 1, "=SUM(B2:B4)");
        ds.set_cell(4, 2, "=AVERAGE(B2:B4)");
        ds.set_cell(5, 0, "=MIN(B2:B4)");
        ds.set_cell(5, 1, "=MAX(B2:B4)");
        ds.set_cell(5, 2, "=COUNT(A1:B4)");
        ds.set_cell(1, 2, "=(2+3)*4-2^3^2/256+$B$2");

        assert_eq!(ds.get_eval(4, 1), EvalValue::Number(60.0));
        assert_eq!(ds.get_eval(4, 2), EvalValue::Number(20.0));
        assert_eq!(ds.get_eval(5, 0), EvalValue::Number(10.0));
        assert_eq!(ds.get_eval(5, 1), EvalValue::Number(30.0));
        assert_eq!(ds.get_eval(5, 2), EvalValue::Number(3.0));
        // 5*4 - 512/256 + 10 = 20 - 2 + 10 = 28
        assert_eq!(ds.get_eval(1, 2), EvalValue::Number(28.0));
    }

    #[test]
    fn rows_and_columns_change_places_and_formulas_follow_their_cells() {
        let raws = |ds: &Datasheet, cells: &[(usize, usize)]| cells.iter().map(|&(row, col)| ds.get_raw(row, col).to_string()).collect::<Vec<_>>();
        let rows: Vec<Vec<String>> = [["", "A", "B"], ["x", "1", "2"], ["y", "3", "4"], ["z", "5", "6"]].map(|row| row.map(String::from).into()).into();
        let mut ds = Datasheet::from_rows("", &rows);
        ds.set_cell(2, 3, "=B3+$C$3");
        ds.set_cell(4, 1, "=SUM(B2:B4)");
        ds.set_cell(4, 2, "=SUM(C2:C3)+$B2+C$4");
        ds.set_cell(5, 1, "=SUM(B3:B1048576)");
        let before = ds.cells.clone();
        // x goes below z.
        assert!(ds.reorder(false, &[0, 2, 3, 1]));
        assert_eq!([1, 2, 3].map(|row| ds.get_raw(row, 0)), ["y", "z", "x"]);
        // The same rows are summed as long as they lie together, and else the range is as it was written.
        assert_eq!(raws(&ds, &[(1, 3), (4, 1), (4, 2), (5, 1)]), ["=B2+$C$2", "=SUM(B2:B4)", "=SUM(C2:C3)+$B4+C$3", "=SUM(B3:B1048576)"]);
        assert_eq!(ds.get_eval(4, 1), EvalValue::Number(9.0));
        assert!(ds.undo());
        assert_eq!(ds.cells, before, "one step");

        // The columns B and C change places.
        assert!(ds.reorder(true, &[0, 2, 1]));
        assert_eq!(raws(&ds, &[(0, 1), (0, 2), (2, 3), (4, 2), (4, 1)]), ["B", "A", "=C3+$B$3", "=SUM(C2:C4)", "=SUM(B2:B3)+$C2+B$4"]);
        // No new order, and nothing that is no order, is a step to undo.
        let steps = ds.undo_stack.len();
        for order in [&[0, 1, 2][..], &[0, 1, 1], &[0, 9], &[]] {
            assert!(!ds.reorder(false, order), "{order:?}");
        }
        assert_eq!(ds.undo_stack.len(), steps);
    }

    #[test]
    fn tcround_preserves_exact_total_and_handles_decimals_and_negatives() {
        assert_eq!(tc_round_1d(&[33.33, 33.33, 33.34], 0), vec![33.0, 33.0, 34.0]);
        assert_eq!(tc_round_1d(&[-1.4, -1.4, -1.2], 0), vec![-1.0, -2.0, -1.0]);
        assert_eq!(tc_round_1d(&[10.04, 10.04, 10.04], 1), vec![10.1, 10.0, 10.0]);

        let mut ds = Datasheet::new("Round", 5, 3);
        ds.set_cell(1, 1, "33.33");
        ds.set_cell(2, 1, "33.33");
        ds.set_cell(3, 1, "33.34");
        ds.set_cell(4, 1, "=TCROUND(B2:B4, 0)");
        assert_eq!(ds.get_eval(4, 1), EvalValue::Array(vec![33.0, 33.0, 34.0]));
        assert_eq!(ds.get_eval(4, 1).display_string(None), "33, 33, 34");
    }

    #[test]
    fn cycle_detection_returns_cycle_error() {
        let mut ds = Datasheet::new("Cycle", 3, 3);
        ds.set_cell(0, 0, "=B1+1");
        ds.set_cell(0, 1, "=A1+1");
        assert_eq!(ds.get_eval(0, 0), EvalValue::Error("#CYCLE!".into()));
        assert_eq!(ds.get_eval(0, 1), EvalValue::Error("#CYCLE!".into()));
    }

    #[test]
    fn clipboard_tsv_csv_and_html_paste_work() {
        assert_eq!(parse_numeric_token("12, 24, 64"), None);
        assert_eq!(parse_numeric_token("1,234.56"), Some(1234.56));
        let mut ds = Datasheet::new("Paste", 4, 4);
        let fmt = ds.paste_clipboard(0, 0, "Region\tQ1\tQ2\nEMEA\t$10M\t(5.5%)\nAMER\t20\t30").unwrap();
        assert_eq!(fmt, ClipboardFormat::Tsv);
        assert_eq!(ds.get_eval(1, 1), EvalValue::Number(10.0));
        assert_eq!(ds.get_eval(1, 2), EvalValue::Number(-5.5));

        let html = "<table><tr><th>A</th><th>B &amp; C</th></tr><tr><td>1,234.5</td><td>42</td></tr></table>";
        let parsed = parse_clipboard(html).unwrap();
        assert_eq!(parsed.format, ClipboardFormat::Html);
        assert_eq!(parsed.rows, vec![vec!["A", "B & C"], vec!["1,234.5", "42"]]);
    }

    #[test]
    fn transpose_row_col_ops_and_undo_redo_work() {
        let mut ds = Datasheet::new("Ops", 4, 3);
        ds.set_cell(0, 0, "K");
        ds.set_cell(0, 1, "V");
        ds.set_cell(1, 0, "A");
        ds.set_cell(1, 1, "10");
        ds.set_cell(2, 1, "20");
        ds.set_cell(3, 1, "=SUM(B2:B3)+$B$2");
        assert_eq!(ds.get_eval(3, 1), EvalValue::Number(40.0));

        ds.insert_row(2);
        assert_eq!(ds.get_raw(4, 1), "=SUM(B2:B4)+$B$2");
        ds.delete_row(2);
        assert_eq!(ds.get_raw(3, 1), "=SUM(B2:B3)+$B$2");

        ds.transpose();
        assert_eq!(ds.get_eval(1, 1), EvalValue::Number(10.0));
        assert_eq!(ds.get_raw(1, 3), "=SUM(B2:C2)+$B$2");

        assert!(ds.undo()); // undo transpose
        assert_eq!(ds.get_raw(3, 1), "=SUM(B2:B3)+$B$2");
        assert!(ds.redo()); // redo transpose
        assert_eq!(ds.get_raw(1, 3), "=SUM(B2:C2)+$B$2");
    }

    #[test]
    fn xlsx_round_trip_preserves_formulas_and_values() {
        let mut ds = Datasheet::new("RT", 5, 2);
        ds.set_cell(0, 0, "Label");
        ds.set_cell(0, 1, "Value");
        ds.set_cell(1, 1, "33.33");
        ds.set_cell(2, 1, "33.33");
        ds.set_cell(3, 1, "33.34");
        ds.set_cell(4, 1, "=SUM(B2:B4)");
        let wb = ds.to_xlsx();
        let bytes = cc_ooxml::xlsx::write_xlsx(&wb).unwrap();
        let loaded_wb = cc_ooxml::xlsx::read_xlsx(&bytes).unwrap();
        let ds2 = Datasheet::from_xlsx(&loaded_wb);
        assert_eq!(ds2.get_raw(4, 1), "=SUM(B2:B4)");
        assert_eq!(ds2.get_eval(4, 1), EvalValue::Number(100.0));
    }

    #[test]
    fn a_lone_equals_sign_is_text_and_survives_saving() {
        let mut ds = Datasheet::new("Test", 3, 3);
        ds.set_cell(1, 1, "=");
        ds.set_cell(1, 2, "=1+1");
        ds.recalculate();
        assert_eq!(ds.get_eval(1, 1), EvalValue::Text("=".into()));
        let sheet = ds.to_xlsx_sheet();
        assert_eq!(sheet.cells[&(1, 1)].formula, None);
        assert_eq!(sheet.cells[&(1, 2)].formula.as_deref(), Some("=1+1"));
        ds.insert_col(1);
        let back = Datasheet::from_xlsx(&Datasheet::from_xlsx_sheet(&ds.to_xlsx_sheet()).to_xlsx());
        assert_eq!((back.get_raw(1, 2), back.get_raw(1, 3)), ("=", "=1+1"));
    }

    #[test]
    fn only_what_the_user_types_into_the_sheet_is_a_formula() {
        let text = |ds: &Datasheet, r, c| ds.get_eval(r, c) == EvalValue::Text("=SUM(B3:B4)".into());
        let file = parse_csv(b"Name,FY25\n=SUM(B3:B4),=SUM(B3:B4)\nShop,2\n =SUM(B3:B4),=\n").unwrap();
        let mut ds = Datasheet::from_rows("c", &file);
        assert!(text(&ds, 1, 0) && text(&ds, 1, 1) && text(&ds, 3, 0), "{:?}", ds.evaluated);
        assert_eq!((ds.get_raw(1, 1), ds.get_label(1, 1)), ("'=SUM(B3:B4)", "=SUM(B3:B4)"), "an apostrophe keeps it text, as in Excel");
        assert_eq!(ds.get_raw(3, 1), "=", "the mark of a total stays one");
        // It is still text after rows moved and after the deck was saved and opened again.
        ds.insert_row(0);
        let saved = ds.to_xlsx_sheet();
        assert_eq!((&saved.cells[&(2, 1)].value, &saved.cells[&(2, 1)].formula), (&XlsxValue::String("=SUM(B3:B4)".into()), &None));
        let bytes = cc_ooxml::xlsx::write_xlsx(&XlsxWorkbook::single_sheet(saved)).unwrap();
        assert!(text(&Datasheet::from_xlsx(&cc_ooxml::xlsx::read_xlsx(&bytes).unwrap()), 2, 1));
        // Pasted is the same, typed is a formula.
        let mut ds = Datasheet::new("c", 6, 4);
        ds.paste_clipboard(0, 0, "=SUM(B3:B4)\t2").unwrap();
        assert!(text(&ds, 0, 0), "{:?}", ds.evaluated);
        ds.paste_clipboard(0, 0, "<table><tr><td>=SUM(B3:B4)</td></tr></table>").unwrap();
        assert!(text(&ds, 0, 0), "{:?}", ds.evaluated);
        ds.set_cell(0, 0, "=1+1");
        assert_eq!(ds.get_eval(0, 0), EvalValue::Number(2.0));
        ds.set_cell(0, 0, "'=1+1");
        assert_eq!(ds.get_eval(0, 0), EvalValue::Text("=1+1".into()), "typed with an apostrophe it stays text");
    }

    #[test]
    fn non_finite_words_stay_text_and_never_poison_formulas() {
        let mut ds = Datasheet::new("Pharma", 4, 3);
        ds.set_cell(0, 0, "inf");
        ds.set_cell(0, 1, "-inf");
        ds.set_cell(0, 2, "Infinity");
        ds.set_cell(1, 0, "NaN");
        ds.set_cell(1, 1, "10");
        ds.set_cell(1, 2, "=SUM(A1:B2)");
        ds.recalculate();
        assert_eq!(ds.get_eval(0, 0), EvalValue::Text("inf".into()));
        assert_eq!(ds.get_eval(0, 1), EvalValue::Text("-inf".into()));
        assert_eq!(ds.get_eval(0, 2), EvalValue::Text("Infinity".into()));
        assert_eq!(ds.get_eval(1, 0), EvalValue::Text("NaN".into()));
        assert_eq!(ds.get_eval(1, 2), EvalValue::Number(10.0));
        let bytes = cc_ooxml::xlsx::write_xlsx(&ds.to_xlsx()).unwrap();
        let back = Datasheet::from_xlsx(&cc_ooxml::xlsx::read_xlsx(&bytes).unwrap());
        assert_eq!(back.get_eval(0, 0), EvalValue::Text("inf".into()));
        assert_eq!(back.get_eval(1, 0), EvalValue::Text("NaN".into()));
        assert_eq!(back.get_eval(1, 2), EvalValue::Number(10.0));
    }

    #[test]
    fn huge_sparse_sum_range_evaluates_instantly() {
        let mut ds = Datasheet::new("Sparse", 4, 3);
        ds.set_cell(0, 0, "15");
        ds.set_cell(1, 1, "25");
        ds.set_cell(0, 2, "=SUM(A1:B1048576)");
        ds.recalculate();
        assert_eq!(ds.get_eval(0, 2), EvalValue::Number(40.0));
    }
}
