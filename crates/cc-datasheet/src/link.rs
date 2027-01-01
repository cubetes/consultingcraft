//! The cells of a workbook that a chart shows, and how they are found again after the workbook changed.

use crate::formula::format_number;
use crate::{parse_numeric_token, Datasheet};
use cc_ooxml::xlsx::{a1_to_col_row, col_row_to_a1, XlsxCell, XlsxSheet, XlsxValue, XlsxWorkbook};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What a chart remembers of the cells its numbers come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcelLink {
    pub path: String,
    /// `'My sheet'!B3:E7`, where the cells were at the last update.
    pub cells: String,
    /// A named range. Excel itself keeps it on its cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The workbook has in its rows what the chart has in its columns.
    #[serde(default)]
    pub is_turned: bool,
    /// Stands for the content of the cells at the last update.
    pub hash: u64,
}

/// The linked cells as the workbook has them now, laid out for the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The link as it is after an update.
    pub link: ExcelLink,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

impl Area {
    fn holds(&self, row: usize, col: usize) -> bool {
        (self.row..self.row + self.rows).contains(&row) && (self.col..self.col + self.cols).contains(&col)
    }
}

type Texts = BTreeMap<(usize, usize), String>;

/// Finds what `text` names: a named range, a sheet, or cells such as `Sheet1!A1:D5`. Without a text it is the first table.
pub fn pick(book: &XlsxWorkbook, path: &str, text: &str, is_turned: bool) -> Result<Found, String> {
    let text = text.trim();
    let link = |name| ExcelLink { path: path.into(), cells: String::new(), name, is_turned, hash: 0 };
    if text.is_empty() {
        let table = book.sheets.iter().find_map(|sheet| Some((sheet, first_table(sheet)?)));
        let (sheet, area) = table.ok_or("This workbook has no table.")?;
        return found(link(None), sheet, area);
    }
    if let Some((name, cells)) = named(book, text) {
        let (sheet, area) = place(book, cells)?;
        return found(link(Some(name.clone())), sheet, area);
    }
    if let Some(sheet) = sheet_called(book, text) {
        let area = first_table(sheet).ok_or_else(|| format!("The sheet “{}” has no table.", sheet.name))?;
        return found(link(None), sheet, area);
    }
    let (sheet, area) = place(book, text)?;
    let is_one_cell = (area.rows, area.cols) == (1, 1);
    found(link(None), sheet, if is_one_cell { table_at(&filled(sheet), area.row, area.col) } else { area })
}

/// Finds the cells of a link again. `chart` is the sheet of the chart: it has their names and numbers.
pub fn look(book: &XlsxWorkbook, link: &ExcelLink, chart: &Datasheet) -> Result<Found, String> {
    if let Some(name) = &link.name {
        let (_, cells) = named(book, name).ok_or_else(|| format!("The name “{name}” is gone from the workbook."))?;
        let (sheet, area) = place(book, cells)?;
        return found(link.clone(), sheet, area);
    }
    let (sheet, was) = place(book, &link.cells)?;
    let same_place = found(link.clone(), sheet, was);
    if same_place.as_ref().is_ok_and(|found| found.link.hash == link.hash) {
        return same_place;
    }
    let shown = |r, c| plain(&chart.get_eval(r, c).display_string(None));
    let mut seen: Vec<Vec<String>> = (0..chart.rows).map(|r| (0..chart.cols).map(|c| shown(r, c)).collect()).collect();
    if link.is_turned {
        seen = turned(&seen);
    }
    let area = find_again(&texts(sheet), was, &seen).ok_or_else(|| format!("The linked cells are gone from the sheet “{}”.", sheet.name))?;
    found(link.clone(), sheet, area)
}

fn named<'a>(book: &'a XlsxWorkbook, text: &str) -> Option<&'a (String, String)> {
    book.names.iter().find(|(name, _)| name.to_lowercase() == text.to_lowercase())
}

fn sheet_called<'a>(book: &'a XlsxWorkbook, name: &str) -> Option<&'a XlsxSheet> {
    book.sheets.iter().find(|sheet| sheet.name.to_lowercase() == name.to_lowercase())
}

/// Reads `'My sheet'!$B$3:$E$7`. Without a sheet it is the first one.
fn place<'a>(book: &'a XlsxWorkbook, text: &str) -> Result<(&'a XlsxSheet, Area), String> {
    let (sheet, cells) = text.rsplit_once('!').map_or((None, text), |(sheet, cells)| (Some(sheet), cells));
    let corners: Option<Vec<_>> = cells.split(':').map(a1_to_col_row).collect();
    let (a, b) = match corners.as_deref() {
        Some([a]) => (*a, *a),
        Some([a, b]) => (*a, *b),
        _ => return Err(format!("“{text}” does not name cells. Write them like Sheet1!A1:D5.")),
    };
    let sheet = match sheet {
        None => book.sheets.first().ok_or("This workbook has no sheet.")?,
        Some(name) => {
            let name = unquoted(name);
            sheet_called(book, &name).ok_or_else(|| format!("The workbook has no sheet “{name}”."))?
        }
    };
    let (row, col) = (a.0.min(b.0), a.1.min(b.1));
    Ok((sheet, Area { row, col, rows: a.0.abs_diff(b.0) + 1, cols: a.1.abs_diff(b.1) + 1 }))
}

fn unquoted(sheet: &str) -> String {
    sheet.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')).map_or(sheet.to_string(), |n| n.replace("''", "'"))
}

/// The sheet in `'My sheet'!B3:E7`.
pub fn sheet_of(cells: &str) -> Option<String> {
    cells.rsplit_once('!').map(|(sheet, _)| unquoted(sheet))
}

fn place_text(sheet: &str, area: Area) -> String {
    let is_plain = sheet.chars().all(|c| c.is_alphanumeric() || c == '_') && !sheet.starts_with(|c: char| c.is_ascii_digit());
    let sheet = if is_plain { sheet.to_string() } else { format!("'{}'", sheet.replace('\'', "''")) };
    let end_row = area.row.saturating_add(area.rows.saturating_sub(1));
    let end_col = area.col.saturating_add(area.cols.saturating_sub(1));
    format!("{sheet}!{}:{}", col_row_to_a1(area.row, area.col), col_row_to_a1(end_row, end_col))
}

/// `'My sheet'!B3:E7` for these cells, counted from 0. There is at least one.
pub fn cells_text(sheet: &str, row: usize, col: usize, rows: usize, cols: usize) -> String {
    place_text(sheet, Area { row, col, rows, cols })
}

/// Cells of one sheet, to ask what two sets of them have to do with each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cells {
    sheet: String,
    area: Area,
}

impl Cells {
    /// What a named range, or cells such as `Sheet1!A1:D5`, stand for in this workbook.
    pub fn of(book: &XlsxWorkbook, text: &str) -> Option<Self> {
        let (sheet, area) = place(book, named(book, text).map_or(text, |(_, cells)| cells)).ok()?;
        Some(Self { sheet: sheet.name.clone(), area })
    }

    pub fn is_one(&self) -> bool {
        (self.area.rows, self.area.cols) == (1, 1)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        let meet = |a: usize, a_len: usize, b: usize, b_len: usize| a < b + b_len && b < a + a_len;
        let (a, b) = (self.area, other.area);
        self.sheet == other.sheet && meet(a.row, a.rows, b.row, b.rows) && meet(a.col, a.cols, b.col, b.cols)
    }

    /// All of `other` is among these cells.
    pub fn holds(&self, other: &Self) -> bool {
        let (a, b) = (self.area, other.area);
        self.sheet == other.sheet && a.holds(b.row, b.col) && a.holds(b.row + b.rows - 1, b.col + b.cols - 1)
    }
}

/// The content of these cells, and the link to them.
fn found(link: ExcelLink, sheet: &XlsxSheet, area: Area) -> Result<Found, String> {
    let (rows, cols) = sheet.dimensions();
    let area = Area { rows: area.rows.min(rows.saturating_sub(area.row)), cols: area.cols.min(cols.saturating_sub(area.col)), ..area };
    if area.rows * area.cols > crate::MAX_CELLS {
        return Err("This table is too big for a chart.".into());
    }
    if area.rows == 0 || area.cols == 0 || !filled(sheet).range((area.row, 0)..(area.row + area.rows, 0)).any(|(r, c)| area.holds(*r, *c)) {
        return Err(format!("The linked cells in the sheet “{}” are empty.", sheet.name));
    }
    let mut content = vec![vec![String::new(); area.cols]; area.rows];
    for (r, row) in content.iter_mut().enumerate() {
        for (c, text) in row.iter_mut().enumerate() {
            let Some(cell) = sheet.get(area.row + r, area.col + c) else { continue };
            if cell.formula.is_some() && cell.value == XlsxValue::Empty {
                return Err("This workbook was saved without its results. Open it in Excel and save it again.".into());
            }
            *text = cell_text(cell, r == 0 || c == 0);
        }
    }
    let hash = hash(&content);
    let rows = if link.is_turned { turned(&content) } else { content };
    Ok(Found { link: ExcelLink { cells: place_text(&sheet.name, area), hash, ..link }, rows })
}

fn turned(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..cols).map(|c| rows.iter().map(|row| row.get(c).cloned().unwrap_or_default()).collect()).collect()
}

/// FNV-1a. The hash of the standard library may change with the compiler, and this one is stored in decks.
fn hash(rows: &[Vec<String>]) -> u64 {
    let bytes = rows.iter().flat_map(|row| row.iter().flat_map(|text| text.bytes().chain([0])).chain([1]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The content of a cell as it is typed into the sheet of a chart. Names show a date the way Excel does.
// lean: a year that Excel shows as 2026E by its number format comes as 2026; read more formats when somebody uses them.
fn cell_text(cell: &XlsxCell, is_name: bool) -> String {
    match &cell.value {
        XlsxValue::Empty => String::new(),
        XlsxValue::Number(v) if cell.num_fmt.as_ref().is_some_and(|fmt| fmt.contains('%')) => format!("{}%", format_number(v * 100.0, None)),
        XlsxValue::Number(v) => format_number(*v, None),
        XlsxValue::DateSerial(v) => date_text(*v, cell.num_fmt.as_deref().filter(|_| is_name)),
        XlsxValue::String(s) => s.trim().to_string(),
        XlsxValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        XlsxValue::Error(e) => e.clone(),
    }
}

fn date_text(serial: f64, fmt: Option<&str>) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (year, month, day) = civil_date(serial.floor() as i64);
    let iso = format!("{year:04}-{month:02}-{day:02}");
    // This one means the short date of the region, which the file does not name.
    let Some(fmt) = fmt.filter(|fmt| *fmt != "mm-dd-yy") else { return iso };
    let mut out = String::new();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        match c.to_ascii_lowercase() {
            '[' => while chars.next().is_some_and(|c| c != ']') {},
            '"' => while let Some(c) = chars.next().filter(|c| *c != '"') { out.push(c) },
            '\\' => out.extend(chars.next()),
            '_' | '*' => { chars.next(); }
            // The time of day, or how other values look.
            'h' | ';' => break,
            unit @ ('y' | 'm' | 'd') => {
                let mut count = 1;
                while chars.next_if(|c| c.to_ascii_lowercase() == unit).is_some() {
                    count += 1;
                }
                out += &match (unit, count) {
                    ('y', 1 | 2) => format!("{:02}", year % 100),
                    ('y', _) => year.to_string(),
                    ('m', 1) => month.to_string(),
                    ('m', 2) => format!("{month:02}"),
                    ('m', 3) => MONTHS[month as usize - 1][..3].to_string(),
                    ('m', _) => MONTHS[month as usize - 1].to_string(),
                    (_, 1) => day.to_string(),
                    (_, 2) => format!("{day:02}"),
                    // lean: no names of weekdays; add them when a chart needs one.
                    _ => String::new(),
                };
            }
            _ => out.push(c),
        }
    }
    if out.trim().is_empty() { iso } else { out.trim().to_string() }
}

/// Year, month and day of an Excel date. Counts in eras of 400 years that start in March, so a leap day comes last.
pub fn civil_date(serial: i64) -> (i64, i64, i64) {
    let days = serial - 25_569 + 719_468;
    let (era, day_of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day_of_year - (153 * shifted + 2) / 5 + 1)
}

/// A number the same way however it is written, so 1,234.50 and 1234.5 are equal.
fn plain(text: &str) -> String {
    parse_numeric_token(text).map_or_else(|| text.trim().to_string(), |v| format_number(v, None))
}

fn texts(sheet: &XlsxSheet) -> Texts {
    let plain = sheet.cells.iter().map(|(at, cell)| (*at, plain(&cell_text(cell, true))));
    plain.filter(|(_, text)| !text.is_empty()).collect()
}

fn filled(sheet: &XlsxSheet) -> BTreeSet<(usize, usize)> {
    sheet.cells.iter().filter(|(_, cell)| cell.value != XlsxValue::Empty).map(|(at, _)| *at).collect()
}

/// The table around a cell: it grows until everything around it is empty, like Excel's Select All.
fn table_at(filled: &BTreeSet<(usize, usize)>, row: usize, col: usize) -> Area {
    let (mut top, mut bottom, mut left, mut right) = (row, row, col, col);
    loop {
        let before = (top, bottom, left, right);
        let in_row = |row: usize, left: usize, right: usize| filled.range((row, left.saturating_sub(1))..=(row, right + 1)).next().is_some();
        let in_col = |col: usize, top: usize, bottom: usize| (top.saturating_sub(1)..=bottom + 1).any(|row| filled.contains(&(row, col)));
        while top > 0 && in_row(top - 1, left, right) { top -= 1 }
        while in_row(bottom + 1, left, right) { bottom += 1 }
        while left > 0 && in_col(left - 1, top, bottom) { left -= 1 }
        while in_col(right + 1, top, bottom) { right += 1 }
        if before == (top, bottom, left, right) {
            return Area { row: top, col: left, rows: bottom - top + 1, cols: right - left + 1 };
        }
    }
}

/// The first table with a row and a column of names. A title above it is none.
fn first_table(sheet: &XlsxSheet) -> Option<Area> {
    let filled = filled(sheet);
    let mut known: Vec<Area> = Vec::new();
    for (row, col) in &filled {
        if !known.iter().any(|area| area.holds(*row, *col)) {
            let area = table_at(&filled, *row, *col);
            if area.rows > 1 && area.cols > 1 {
                return Some(area);
            }
            known.push(area);
        }
    }
    None
}

/// A row or a column of a table: its name, and whether there is anything beside it.
struct Line<'a> {
    name: &'a str,
    has_values: bool,
}

impl Line<'_> {
    fn is_blank(&self) -> bool {
        self.name.is_empty() && !self.has_values
    }
}

/// Looks for the table that has the names, and then the numbers, of the one seen before.
fn find_again(texts: &Texts, was: Area, seen: &[Vec<String>]) -> Option<Area> {
    let at = |row: usize, col: usize| texts.get(&(row, col)).map_or("", String::as_str);
    let old = |row: usize, col: usize| seen.get(row).and_then(|r| r.get(col)).map_or("", String::as_str);
    let is_used = |row: &usize| (0..was.cols).any(|col| !old(*row, col).is_empty());
    let last_row = (0..seen.len()).rfind(is_used)?;
    let last_col = (0..seen[0].len()).rfind(|col| (0..=last_row).any(|row| !old(row, *col).is_empty()))?;
    let old_rows: Vec<Line> = (1..=last_row).map(|r| Line { name: old(r, 0), has_values: (1..=last_col).any(|c| !old(r, c).is_empty()) }).collect();
    let old_cols: Vec<Line> = (1..=last_col).map(|c| Line { name: old(0, c), has_values: (1..=last_row).any(|r| !old(r, c).is_empty()) }).collect();
    let named = |lines: &[Line]| lines.iter().filter(|line| !line.name.is_empty()).count();
    let names = named(&old_rows) + named(&old_cols);

    // Rows with half of the column names, and columns with half of the row names.
    let holders = |lines: &[Line], is_row: bool| {
        let wanted: BTreeSet<&str> = lines.iter().map(|line| line.name).filter(|name| !name.is_empty()).collect();
        let mut hits: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
        for ((row, col), text) in texts.iter().filter(|(_, text)| wanted.contains(text.as_str())) {
            hits.entry(if is_row { *row } else { *col }).or_default().insert(text);
        }
        hits.into_iter().filter(|(_, found)| found.len() * 2 >= wanted.len()).map(|(line, _)| line).collect::<BTreeSet<usize>>()
    };
    let (mut tops, mut lefts) = (holders(&old_cols, true), holders(&old_rows, false));
    tops.insert(was.row);
    lefts.insert(was.col);

    let end_row = texts.keys().map(|(row, _)| row + 1).max()?;
    let end_col = texts.keys().map(|(_, col)| col + 1).max()?;
    // lean: a table may have grown by 500 rows or columns at once.
    let reach = |start: usize, old: usize, end: usize| start + 1..end.min(start + 1 + 2 * old + 500);
    let mut fits: Vec<(usize, Area)> = Vec::new();
    // Nothing moved, but there may be many new names.
    let used = (0..=last_row).flat_map(|r| (0..=last_col).map(move |c| (r, c))).filter(|(r, c)| !old(*r, *c).is_empty());
    let (same, all) = used.fold((0, 0), |(same, all), (r, c)| (same + usize::from(old(r, c) == at(was.row + r, was.col + c)), all + 1));
    if same * 2 >= all {
        fits.push((same, was));
    }
    for &row in &tops {
        for &col in &lefts {
            let new_rows: Vec<Line> = reach(row, last_row, end_row)
                .map(|r| Line { name: at(r, col), has_values: (col + 1..=col + last_col).any(|c| !at(r, c).is_empty()) })
                .collect();
            let new_cols: Vec<Line> = reach(col, last_col, end_col)
                .map(|c| Line { name: at(row, c), has_values: (row + 1..=row + last_row).any(|r| !at(r, c).is_empty()) })
                .collect();
            let (rows, height) = pair_up(&old_rows, &new_rows);
            let (cols, width) = pair_up(&old_cols, &new_cols);
            if (rows.len() + cols.len()) * 2 < names || height == 0 || width == 0 {
                continue;
            }
            let area = Area { row, col, rows: height + 1, cols: width + 1 };
            let both = |pairs: &[(usize, usize)]| std::iter::once((0, 0)).chain(pairs.iter().map(|(a, b)| (a + 1, b + 1))).collect::<Vec<_>>();
            let cols = both(&cols);
            let is_same = |r: (usize, usize), c: (usize, usize)| !old(r.0, c.0).is_empty() && old(r.0, c.0) == at(row + r.1, col + c.1);
            let same = both(&rows).into_iter().map(|r| cols.iter().filter(|c| is_same(r, **c)).count()).sum::<usize>();
            // One or two new names say less than the old place.
            let is_there = (row, col) == (was.row, was.col);
            fits.push((same + if is_there { 2 } else { 0 }, area));
        }
    }
    let best = fits.iter().map(|(same, _)| *same).max()?;
    let mut best = fits.into_iter().filter(|(same, _)| *same == best).map(|(_, area)| area);
    let first = best.next()?;
    // Two that fit equally well: only the old place decides.
    let mut all = std::iter::once(first).chain(best);
    let is_there = |area: &Area| (area.row, area.col) == (was.row, was.col);
    let area = all.clone().find(is_there);
    area.or_else(|| all.next().filter(|_| all.next().is_none()))
}

/// Cuts off what is no longer part of the table. An empty line ends it, unless the table had one already or the names on
/// both sides of the line were neighbors.
fn up_to_the_end<'a, 'b>(old: &[Line], new: &'b [Line<'a>]) -> &'b [Line<'a>] {
    let mut known_gaps = old.windows(2).filter(|pair| pair[1].is_blank() && !pair[0].is_blank()).count();
    let filled: Vec<&str> = old.iter().filter(|line| !line.is_blank()).map(|line| line.name).collect();
    let mut end = new.iter().position(|line| line.is_blank()).unwrap_or(new.len());
    while let Some(next) = new[end..].iter().position(|line| !line.is_blank()).map(|gap| end + gap) {
        let name = new[next].name;
        let were_neighbors = !name.is_empty()
            && match end.checked_sub(1).map(|last| new[last].name) {
                Some(above) => !above.is_empty() && filled.windows(2).any(|pair| pair == [above, name]),
                // Right under the headings, which are no line of their own here.
                None => filled.first() == Some(&name),
            };
        if !were_neighbors {
            let Some(left) = known_gaps.checked_sub(1) else { break };
            known_gaps = left;
        }
        end = new[next..].iter().position(|line| line.is_blank()).map_or(new.len(), |len| next + len);
    }
    &new[..end]
}

/// Pairs the old lines with the new ones of the same name, in order, and counts the new lines that belong to the table.
fn pair_up(old: &[Line], new: &[Line]) -> (Vec<(usize, usize)>, usize) {
    // A name is worth more than all the lines skipped to get to it.
    const NAME: i64 = 100_000;
    let new = up_to_the_end(old, new);
    let mut best = vec![vec![0i64; new.len() + 1]; old.len() + 1];
    for j in 0..new.len() {
        best[0][j + 1] = best[0][j] - 1;
    }
    for i in 0..old.len() {
        for j in 0..new.len() {
            let is_same = !old[i].name.is_empty() && old[i].name == new[j].name;
            let paired = if is_same { best[i][j] + NAME } else { i64::MIN };
            best[i + 1][j + 1] = paired.max(best[i][j + 1]).max(best[i + 1][j] - 1);
        }
    }
    let last = &best[old.len()];
    let (mut i, mut j) = (old.len(), (0..=new.len()).rev().max_by_key(|j| last[*j]).unwrap_or(0));
    let mut pairs = Vec::new();
    while i > 0 && j > 0 {
        if best[i][j] == best[i - 1][j] {
            i -= 1;
        } else if best[i][j] == best[i][j - 1] - 1 {
            j -= 1;
        } else {
            (i, j) = (i - 1, j - 1);
            pairs.push((i, j));
        }
    }
    pairs.reverse();
    // Lines after the last pair have a new name, or never had one. A name with nothing beside it is the title of the next table.
    let (rest, mut end) = pairs.last().map_or((0, 0), |(i, j)| (i + 1, j + 1));
    for was in &old[rest..] {
        if new.get(end).is_some_and(|now| now.has_values || !now.is_blank() && !was.has_values) {
            end += 1;
        }
    }
    (pairs, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_as_big_as_a_whole_sheet_is_refused() {
        let mut sheet = XlsxSheet::new("Data");
        sheet.set(0, 0, XlsxCell::string("Name"));
        sheet.set(1_048_575, 16_383, XlsxCell::number(1.0));
        let why = pick(&XlsxWorkbook::single_sheet(sheet), "big.xlsx", "Data!A1:XFD1048576", false).unwrap_err();
        assert!(why.contains("too big"), "{why}");
    }
    use crate::{parse_csv, EvalValue};
    use cc_ooxml::xlsx::{read_xlsx, XlsxCell, XlsxSheet, XlsxValue};

    const TABLE: &str = "Segment,FY24,FY25,FY26E\nDirect,10,12,14\nShop,7,8,9\nOnline,3,5,8\nTotal,20,25,31";
    const OTHER: &str = "Segment,FY24,FY25,FY26E\nDirect,1,2,3\nShop,4,5,6\nOnline,7,8,9\nTotal,12,15,18";

    /// A sheet called Data with these tables, each at its row and column, counted from 0.
    fn book(tables: &[(usize, usize, &str)]) -> XlsxWorkbook {
        let mut sheet = XlsxSheet::new("Data");
        for (top, left, table) in tables {
            for (r, row) in parse_csv(table.as_bytes()).unwrap().iter().enumerate() {
                for (c, text) in row.iter().enumerate().filter(|(_, text)| !text.is_empty()) {
                    let cell = text.parse().map_or_else(|_| XlsxCell::string(text), XlsxCell::number);
                    sheet.set(top + r, left + c, cell);
                }
            }
        }
        XlsxWorkbook::single_sheet(sheet)
    }

    #[test]
    fn cells_know_whether_they_have_to_do_with_others() {
        let mut book = book(&[(0, 0, TABLE)]);
        book.names.push(("Sales".into(), "Data!$A$1:$D$5".into()));
        let cells = |text: &str| Cells::of(&book, text).unwrap();
        let table = cells("Sales");
        assert_eq!(table, cells("data!A1:D5"));
        assert!(table.overlaps(&cells("Data!D5:F9")) && !table.overlaps(&cells("Data!E1:F5")) && !table.overlaps(&cells("Data!A6:D6")));
        assert!(table.holds(&cells("Data!B2:C3")) && table.holds(&table) && !table.holds(&cells("Data!A1:D6")));
        assert!(cells("Data!B2").is_one() && !table.is_one());
        assert_eq!(Cells::of(&book, "Other!A1"), None);
        assert_eq!(cells_text("Data", 0, 0, 5, 4), "Data!A1:D5");
        assert_eq!(cells_text("Data", 0, 0, 0, 0), "Data!A1:A1");
        assert_eq!(cells_text("Data", 0, 0, 0, 3), "Data!A1:C1");
        assert_eq!(cells_text("Data", 0, 0, 3, 0), "Data!A1:A3");
        assert_eq!(cells_text("It's 2026", 2, 1, 1, 1), "'It''s 2026'!B3:B3");
        assert_eq!(["Data!A1:D5", "'It''s 2026'!B3:B3", "A1"].map(sheet_of), [Some("Data".into()), Some("It's 2026".into()), None]);
    }

    /// Links a chart to cells of the first workbook. Says what the link finds in the second.
    fn follow(before: &XlsxWorkbook, cells: &str, after: &XlsxWorkbook) -> Result<Found, String> {
        let found = pick(before, "/book.xlsx", cells, false).expect(cells);
        look(after, &found.link, &Datasheet::from_rows("c", &found.rows))
    }

    fn cells(found: Result<Found, String>) -> String {
        found.map_or_else(|why| why, |found| found.link.cells)
    }

    fn column(found: &Found, c: usize) -> Vec<&str> {
        found.rows.iter().map(|row| row[c].as_str()).collect()
    }

    #[test]
    fn a_link_names_cells_a_sheet_or_a_named_range() {
        let mut wb = book(&[(0, 0, "Revenue by segment"), (2, 1, TABLE), (10, 1, OTHER)]);
        wb.sheets.push(XlsxSheet { name: "It's empty".into(), cells: Default::default() });
        wb.names.push(("Sales".into(), "Data!$B$11:$E$15".into()));
        let at = |text: &str| cells(pick(&wb, "/book.xlsx", text, false));
        assert_eq!(at("Data!B3:E7"), "Data!B3:E7");
        assert_eq!(at(" $E$7:b3 "), "Data!B3:E7", "without a sheet it is the first one");
        assert_eq!(at("data"), "Data!B3:E7", "the first table of the sheet, not its title");
        assert_eq!(at(""), "Data!B3:E7");
        assert_eq!(at("Data!D12"), "Data!B11:E15", "one cell stands for its table");
        assert_eq!(at("sales"), "Data!B11:E15");
        assert_eq!(pick(&wb, "/book.xlsx", "sales", false).unwrap().link.name.as_deref(), Some("Sales"));
        assert_eq!(at("Data!A1:XFD1048576"), "Data!A1:E15", "no more than there is");
        for wrong in ["Nowhere!A1:B2", "'It''s empty'!A1:B2", "It's empty", "Data!A:D", "Profit", "Data!Z90:Z95"] {
            assert!(pick(&wb, "/book.xlsx", wrong, false).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_cells_come_as_excel_shows_them() {
        let mut wb = book(&[(0, 0, "Plan,46113,2026\nShare,0.123,1")]);
        let sheet = &mut wb.sheets[0];
        let as_date = |fmt: &str| XlsxCell { value: XlsxValue::DateSerial(46113.0), num_fmt: Some(fmt.into()), ..XlsxCell::empty() };
        sheet.set(0, 1, as_date("[$-409]mmm\\-yy;@"));
        sheet.cells.get_mut(&(1, 1)).unwrap().num_fmt = Some("0.0%".into());
        sheet.set(1, 2, as_date("mm-dd-yy"));
        sheet.set(1, 3, XlsxCell::formula("=1/0", XlsxValue::Error("#DIV/0!".into())));
        let found = pick(&wb, "/b.xlsx", "Data!A1:D2", false).unwrap();
        assert_eq!(found.rows, [["Plan", "Apr-26", "2026", ""], ["Share", "12.3%", "2026-04-01", "#DIV/0!"]]);
        for (fmt, text) in [("yyyy", "2026"), ("mmmm yyyy", "April 2026"), ("d/m/yy h:mm", "1/4/26"), ("\"KW\" dd.mm.", "KW 01.04."), ("mm-dd-yy", "2026-04-01")] {
            wb.sheets[0].set(0, 1, as_date(fmt));
            assert_eq!(pick(&wb, "/b.xlsx", "Data!A1:D2", false).unwrap().rows[0][1], text, "{fmt}");
        }
        let turned = pick(&wb, "/b.xlsx", "Data!A1:D2", true).unwrap();
        assert_eq!(turned.rows[1], ["2026-04-01", "12.3%"]);
        wb.sheets[0].set(1, 3, XlsxCell::formula("=B2", XlsxValue::Empty));
        assert!(pick(&wb, "/b.xlsx", "Data!A1:D2", false).unwrap_err().contains("without its results"), "zeros nobody asked for");
    }

    #[test]
    fn only_other_content_counts_as_changed() {
        let before = book(&[(2, 1, TABLE)]);
        let is_changed = |after: &XlsxWorkbook| {
            let link = pick(&before, "/book.xlsx", "Data!B3:E7", false).unwrap().link;
            follow(&before, "Data!B3:E7", after).unwrap().link.hash != link.hash
        };
        assert!(!is_changed(&before));
        assert!(!is_changed(&book(&[(2, 1, TABLE), (10, 1, OTHER)])), "another table");
        assert!(!is_changed(&book(&[(7, 3, TABLE)])), "the same cells in another place");
        assert!(is_changed(&book(&[(2, 1, &TABLE.replace("12", "13"))])));
        assert!(is_changed(&book(&[(2, 1, &TABLE.replace("Shop", "Stores"))])));
    }

    #[test]
    fn cells_are_found_after_rows_and_columns_came_and_went() {
        let before = book(&[(2, 1, TABLE), (10, 1, OTHER)]);
        let after = |top: usize, left: usize, table: &str, gap: usize| {
            cells(follow(&before, "Data!B3:E7", &book(&[(top, left, table), (top + table.lines().count() + gap, left, OTHER)])))
        };
        assert_eq!(after(6, 1, TABLE, 3), "Data!B7:E11", "four rows above");
        assert_eq!(after(10, 1, TABLE, 3), "Data!B11:E15", "so many that it is now where the other table was");
        assert_eq!(after(2, 4, TABLE, 3), "Data!E3:H7", "three columns to the left of it");
        assert_eq!(after(2, 1, &TABLE.replace("Online", "Partners,1,1,1\nWeb,2,2,2\nOnline"), 3), "Data!B3:E9", "two rows inside");
        assert_eq!(after(2, 1, "Segment,FY24,H1,FY25,FY26E\nDirect,10,6,12,14\nShop,7,4,8,9\nOnline,3,2,5,8\nTotal,20,12,25,31", 3), "Data!B3:F7", "a column inside");
        assert_eq!(after(2, 1, "Segment,FY25,FY26E\nDirect,12,14\nShop,8,9\nOnline,5,8\nTotal,25,31", 3), "Data!B3:D7", "a column less");
        assert_eq!(after(2, 1, "Segment,FY24,FY25,FY26E\nDirect,10,12,14\nShop,7,8,9\nOnline,3,5,8", 3), "Data!B3:E6", "the last row less, although the other table has one");
        assert_eq!(after(2, 1, "Segment,FY24,FY25,FY26E\nShop,7,8,9\nOnline,3,5,8\nTotal,10,13,17", 3), "Data!B3:E6", "the first row less");
        assert_eq!(after(2, 1, &format!("{TABLE}\nBudget,1,1,1"), 3), "Data!B3:E7", "a row added below is not linked, as in Excel");
        assert_eq!(after(2, 1, &TABLE.replace("\nDirect", "\n,,,\nDirect"), 3), "Data!B3:E8", "a new row under the heading, still empty");
        assert_eq!(after(2, 1, "Segment,,FY24,FY25,FY26E\nDirect,,10,12,14\nShop,,7,8,9\nOnline,,3,5,8\nTotal,,20,25,31", 3), "Data!B3:F7", "a new column beside the names, still empty");
    }

    #[test]
    fn new_names_keep_their_place_in_the_chart() {
        let before = book(&[(2, 1, TABLE), (10, 1, OTHER)]);
        let new = TABLE.replace("FY26E", "FY26A").replace("Total", "Sum").replace("14", "15");
        let found = follow(&before, "Data!B3:E7", &book(&[(2, 1, &new), (10, 1, OTHER)])).unwrap();
        assert_eq!(found.link.cells, "Data!B3:E7");
        assert_eq!((column(&found, 3), found.rows[4][0].as_str()), (vec!["FY26A", "15", "9", "8", "31"], "Sum"));
        let moved = follow(&before, "Data!B3:E7", &book(&[(5, 1, &new), (13, 1, OTHER)]));
        assert_eq!(cells(moved), "Data!B6:E10", "moved at the same time");
        let next_years = TABLE.replace("FY26E", "FY29").replace("FY25", "FY28").replace("FY24", "FY27");
        assert_eq!(cells(follow(&before, "Data!B3:E7", &book(&[(2, 1, &next_years)]))), "Data!B3:E7");
    }

    #[test]
    fn gaps_and_rows_without_a_name_stay_in() {
        let plan = "Activity,Type,Start\nDesign,Bar,2026-04-01\n,Diamond,2026-05-01\n,,\nBuild,Bar,2026-06-01\n,Band,2026-07-01";
        let before = book(&[(0, 0, plan)]);
        let after = book(&[(3, 0, &plan.replace("2026-07-01", "2026-08-01"))]);
        let found = follow(&before, "Data!A1:C6", &after).unwrap();
        assert_eq!(found.link.cells, "Data!A4:C9");
        assert_eq!(column(&found, 2)[5], "2026-08-01");
    }

    #[test]
    fn a_table_does_not_swallow_the_next_one() {
        let before = book(&[(2, 1, TABLE), (8, 1, OTHER)]);
        let renamed = TABLE.replace("Shop", "Stores").replace("Online", "Web").replace("Total", "Sum");
        assert_eq!(cells(follow(&before, "Data!B3:E7", &book(&[(2, 1, &renamed), (8, 1, OTHER)]))), "Data!B3:E7");
        let shorter = TABLE.split_once("\nOnline").unwrap().0;
        assert_eq!(cells(follow(&before, "Data!B3:E7", &book(&[(2, 1, shorter), (6, 1, OTHER)]))), "Data!B3:E5");
        let spaced = TABLE.replace("\nOnline", "\n,,,\nOnline").replace("12", "13");
        assert_eq!(cells(follow(&before, "Data!B3:E7", &book(&[(2, 1, &spaced), (9, 1, OTHER)]))), "Data!B3:E8", "an empty line put into the table");
        let titled = TABLE.replace("Total,20,25,31", "Costs,,,");
        assert_eq!(cells(follow(&before, "Data!B3:E7", &book(&[(2, 1, &titled), (8, 1, OTHER)]))), "Data!B3:E6", "a title is no new name for the last row");
    }

    #[test]
    fn a_link_that_could_mean_two_tables_is_lost() {
        let before = book(&[(2, 1, TABLE)]);
        let new = TABLE.replace(|c: char| c == '1', "4");
        let two = book(&[(6, 1, &new), (14, 1, &new)]);
        assert!(follow(&before, "Data!B3:E7", &two).is_err(), "showing the wrong one would go unnoticed");
        assert!(follow(&before, "Data!B3:E7", &book(&[(2, 1, "Name,Age\nAna,31\nBen,45")])).is_err());
        let mut renamed = before.clone();
        renamed.sheets[0].name = "Old data".into();
        assert!(follow(&before, "Data!B3:E7", &renamed).unwrap_err().contains("Data"));
    }

    #[test]
    fn a_chart_with_rows_and_columns_swapped_follows_too() {
        let before = book(&[(2, 1, TABLE)]);
        let found = pick(&before, "/book.xlsx", "Data!B3:E7", true).unwrap();
        assert_eq!(found.rows[0], ["Segment", "Direct", "Shop", "Online", "Total"]);
        let after = book(&[(2, 1, &TABLE.replace("Online", "Partners,1,1,1\nOnline"))]);
        let again = look(&after, &found.link, &Datasheet::from_rows("c", &found.rows)).unwrap();
        assert_eq!((again.link.cells.as_str(), again.rows[0].len(), again.rows.len()), ("Data!B3:E8", 6, 4));
    }

    #[test]
    fn a_workbook_of_a_real_spreadsheet_program_is_followed() {
        let read = |name: &str| read_xlsx(&std::fs::read(format!("{}/tests/fixtures/{name}.xlsx", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
        let start = read("start");
        for (after, cells, sum) in [("start", "B3:E7", 25.0), ("above", "B7:E11", 25.5), ("inside", "D7:G12", 26.5), ("deleted", "D7:G11", 18.5)] {
            for text in ["'Q1 ''26 P&L'!B3:E7", "Revenue"] {
                let found = follow(&start, text, &read(after)).unwrap();
                assert_eq!(found.link.cells, format!("'Q1 ''26 P&L'!{cells}"), "{after}, {text}");
                let ds = Datasheet::from_rows("c", &found.rows);
                assert_eq!(ds.get_eval(found.rows.len() - 1, 2), EvalValue::Number(sum), "{after}, {text}");
            }
        }
    }
}
