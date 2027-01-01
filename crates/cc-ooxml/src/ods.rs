//! Reads an `.ods` workbook of LibreOffice Calc into the same `XlsxWorkbook` as an `.xlsx` file.

use crate::xlsx::{guard_xml_no_xxe, safe_read_zip_entries, xml_attr, xml_unescape};
use crate::xlsx::{XlsxCell, XlsxSheet, XlsxValue, XlsxWorkbook, MAX_ZIP_TOTAL_BYTES};
use crate::OoxmlError;

/// The grid of a sheet of Calc and of Excel.
const MAX_ROWS: usize = 1_048_576;
const MAX_COLS: usize = 16_384;
/// A few bytes can say that a cell is there a billion times.
const MAX_CELLS: usize = 500_000;
/// What a cell of Excel holds.
const MAX_TEXT: usize = 32_767;

pub fn read_ods(bytes: &[u8]) -> Result<XlsxWorkbook, OoxmlError> {
    let mut entries = safe_read_zip_entries(bytes)?;
    let content = entries.remove("content.xml").ok_or_else(|| OoxmlError::InvalidFormat("missing content.xml".into()))?;
    let content = String::from_utf8(content).map_err(|e| OoxmlError::Xml(format!("invalid UTF-8 in content.xml: {e}")))?;
    guard_xml_no_xxe(&content)?;
    read_content(&content)
}

enum Token<'a> {
    Open { name: &'a str, attrs: &'a str, is_empty: bool },
    Close(&'a str),
    /// Escaped text, or with `true` the content of a CDATA section.
    Text(&'a str, bool),
}

/// The next tag or text of `rest`. Comments and declarations are passed over.
fn next_token<'a>(rest: &mut &'a str) -> Option<Token<'a>> {
    loop {
        let all = *rest;
        if all.is_empty() {
            return None;
        }
        // What is before and after the end mark, or everything if it is missing.
        let until = |from: usize, end: &str| all[from..].split_once(end).unwrap_or((&all[from..], ""));
        if !all.starts_with('<') {
            let (text, after) = all.split_at(all.find('<').unwrap_or(all.len()));
            *rest = after;
            return Some(Token::Text(text, false));
        }
        if all.starts_with("<!--") {
            *rest = until(4, "-->").1;
        } else if all.starts_with("<![CDATA[") {
            let (text, after) = until(9, "]]>");
            *rest = after;
            return Some(Token::Text(text, true));
        } else {
            // A `>` inside quotes does not end the tag.
            let mut quote = 0u8;
            let end = all.bytes().position(|b| {
                match b {
                    b'>' if quote == 0 => return true,
                    b'"' | b'\'' if quote == 0 => quote = b,
                    _ if b == quote => quote = 0,
                    _ => {}
                }
                false
            })?;
            let tag = &all[1..end];
            *rest = &all[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                return Some(Token::Close(name.trim()));
            }
            let (tag, is_empty) = tag.strip_suffix('/').map_or((tag, false), |tag| (tag, true));
            let (name, attrs) = tag.split_once(|c: char| c.is_ascii_whitespace()).unwrap_or((tag, ""));
            return Some(Token::Open { name, attrs, is_empty });
        }
    }
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    xml_attr(attrs, name).map(xml_unescape)
}

/// How often a row or a cell is there.
fn repeats(attrs: &str, name: &str) -> usize {
    xml_attr(attrs, name).and_then(|n| n.parse().ok()).unwrap_or(1).max(1)
}

/// The cell that is being read.
#[derive(Default)]
struct OpenCell<'a> {
    attrs: &'a str,
    text: String,
    paragraphs: usize,
    open_paragraphs: usize,
}

impl OpenCell<'_> {
    /// Nothing for a cell without a value and without a formula.
    fn finish(self) -> Option<XlsxCell> {
        let value_of = |name: &str| attr(self.attrs, name);
        let number = |text: Option<String>| text.and_then(|t| t.parse::<f64>().ok()).filter(|n| n.is_finite()).map_or(XlsxValue::Empty, XlsxValue::Number);
        // `of:=SUM([.B2:.B4])`, in the language of Calc. Only its result is used.
        let formula = value_of("table:formula").map(|f| f.find('=').map_or_else(|| format!("={f}"), |at| f[at..].to_string()));
        let mut num_fmt = None;
        let kind = value_of("office:value-type");
        let value = if xml_attr(self.attrs, "calcext:value-type") == Some("error") {
            XlsxValue::Error(self.text)
        } else {
            match kind.as_deref() {
                Some("float" | "currency") => number(value_of("office:value")),
                Some("percentage") => {
                    num_fmt = Some("0%".to_string());
                    number(value_of("office:value"))
                }
                Some("date") => match value_of("office:date-value").as_deref().and_then(date_serial) {
                    Some(serial) => {
                        // Calc shows the date its own way, with quarters and month names in its language.
                        num_fmt = (!self.text.is_empty()).then(|| format!("\"{}\"", self.text.replace('"', "")));
                        XlsxValue::DateSerial(serial)
                    }
                    None => XlsxValue::Empty,
                },
                Some("time") => value_of("office:time-value").as_deref().and_then(day_part).map_or(XlsxValue::Empty, XlsxValue::Number),
                Some("boolean") => XlsxValue::Bool(value_of("office:boolean-value").as_deref() == Some("true")),
                Some(_) => XlsxValue::String(value_of("office:string-value").unwrap_or(self.text)),
                None if formula.is_none() && self.paragraphs > 0 => XlsxValue::String(self.text),
                None => XlsxValue::Empty,
            }
        };
        (value != XlsxValue::Empty || formula.is_some()).then_some(XlsxCell { value, formula, num_fmt, fill_rgb: None })
    }
}

/// `2026-04-01T18:00:00` as Excel counts days.
fn date_serial(text: &str) -> Option<f64> {
    let (date, clock) = text.split_once('T').unwrap_or((text, ""));
    let mut parts = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Counts in eras of 400 years that start in March, so a leap day comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, year_of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468 + 25_569;
    let seconds: f64 = clock.trim_end_matches('Z').split(':').zip([3600.0, 60.0, 1.0]).map(|(n, size)| n.parse::<f64>().unwrap_or(0.0) * size).sum();
    // A clock of a billion hours would put the date past every calendar.
    (0.0..=86_400.0).contains(&seconds).then(|| days as f64 + seconds / 86_400.0)
}

/// `PT13H30M00S` as a part of a day.
fn day_part(text: &str) -> Option<f64> {
    let parts = text.strip_prefix("PT")?.split_inclusive(['H', 'M', 'S']).map(|part| {
        let unit = part.chars().last()?;
        let size = match unit {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            _ => return None,
        };
        Some(part[..part.len() - 1].parse::<f64>().ok()? * size)
    });
    parts.sum::<Option<f64>>().map(|seconds| seconds / 86_400.0).filter(|n| n.is_finite())
}

/// `$'My sheet'.$A$1:.$B$2` as Excel writes it: `'My sheet'!$A$1:$B$2`. Nothing for cells across two sheets.
fn excel_address(address: &str) -> Option<String> {
    let address = address.strip_prefix('$').unwrap_or(address);
    // In quotes a sheet name can have dots, and it writes its own quotes twice.
    let mut is_quoted = false;
    let dot = address.char_indices().find(|&(_, c)| {
        is_quoted ^= c == '\'';
        c == '.' && !is_quoted
    })?;
    let (sheet, cells) = (&address[..dot.0], address[dot.0 + 1..].replace(":.", ":"));
    (!sheet.is_empty() && !cells.contains('.')).then(|| format!("{sheet}!{cells}"))
}

/// One pass without recursion: groups of rows can sit in each other as deep as a file likes.
fn read_content(xml: &str) -> Result<XlsxWorkbook, OoxmlError> {
    let mut book = XlsxWorkbook { sheets: Vec::new(), names: Vec::new() };
    let mut is_spreadsheet = false;
    let mut sheet: Option<XlsxSheet> = None;
    let (mut row, mut row_repeats, mut col) = (0usize, 1usize, 0usize);
    // The cells of the open row: column, how often, and what is in it.
    let mut in_row: Vec<(usize, usize, XlsxCell)> = Vec::new();
    let mut cell: Option<OpenCell> = None;
    // Comments, drawings and copies of other files have texts and tables of their own.
    let mut hidden = 0usize;
    let (mut cells_left, mut bytes_left) = (MAX_CELLS, MAX_ZIP_TOTAL_BYTES as usize);
    let too_big = || OoxmlError::SecurityGuard("this workbook claims more cells than a file of its size can have".into());
    let mut rest = xml;
    while let Some(token) = next_token(&mut rest) {
        match token {
            Token::Open { name, attrs, is_empty } => {
                let is_hidden = hidden > 0
                    || matches!(name, "office:annotation" | "table:dde-links" | "text:ruby-text")
                    || name.starts_with("draw:")
                    // The copy of another workbook that a formula reads: `'file:///other.ods'#Data`.
                    || (name == "table:table" && attr(attrs, "table:name").is_some_and(|n| n.starts_with('\'') && n.contains("'#")));
                if is_hidden {
                    hidden += usize::from(!is_empty);
                    continue;
                }
                match name {
                    "office:spreadsheet" => is_spreadsheet = true,
                    "table:table" => {
                        sheet = Some(XlsxSheet::new(attr(attrs, "table:name").unwrap_or_default()));
                        row = 0;
                        if is_empty {
                            book.sheets.extend(sheet.take());
                        }
                    }
                    "table:table-row" => {
                        (row_repeats, col) = (repeats(attrs, "table:number-rows-repeated"), 0);
                        in_row.clear();
                        if is_empty {
                            row = row.saturating_add(row_repeats);
                        }
                    }
                    "table:table-cell" | "table:covered-table-cell" => {
                        cell = Some(OpenCell { attrs, ..Default::default() });
                        if is_empty {
                            close_cell(&mut cell, &mut col, &mut in_row);
                        }
                    }
                    "table:named-range" => {
                        let cells = attr(attrs, "table:cell-range-address").as_deref().and_then(excel_address);
                        book.names.extend(attr(attrs, "table:name").zip(cells));
                    }
                    _ => {
                        let Some(cell) = cell.as_mut() else { continue };
                        match name {
                            "text:p" => {
                                if cell.paragraphs > 0 {
                                    cell.text.push('\n');
                                }
                                cell.paragraphs += 1;
                                cell.open_paragraphs += usize::from(!is_empty);
                            }
                            "text:s" => {
                                let count = repeats(attrs, "text:c").min(MAX_TEXT.saturating_sub(cell.text.len()));
                                cell.text.extend(std::iter::repeat_n(' ', count));
                            }
                            "text:tab" => cell.text.push('\t'),
                            "text:line-break" => cell.text.push('\n'),
                            _ => {}
                        }
                    }
                }
            }
            Token::Close(name) => {
                if hidden > 0 {
                    hidden -= 1;
                    continue;
                }
                match name {
                    "table:table" => book.sheets.extend(sheet.take()),
                    "table:table-cell" | "table:covered-table-cell" => close_cell(&mut cell, &mut col, &mut in_row),
                    "table:table-row" => {
                        for (first_col, col_repeats, content) in in_row.drain(..) {
                            // The limits are checked before a single copy is made.
                            let copies = row_repeats.saturating_mul(col_repeats);
                            let size = |text: &Option<String>| text.as_ref().map_or(0, String::len);
                            let text = match &content.value {
                                XlsxValue::String(s) | XlsxValue::Error(s) => s.len(),
                                _ => 0,
                            };
                            let bytes = text + size(&content.formula) + size(&content.num_fmt);
                            let is_inside = row.saturating_add(row_repeats) <= MAX_ROWS && first_col.saturating_add(col_repeats) <= MAX_COLS;
                            cells_left = cells_left.checked_sub(copies).filter(|_| is_inside).ok_or_else(too_big)?;
                            bytes_left = bytes_left.checked_sub(copies.saturating_mul(bytes)).ok_or_else(too_big)?;
                            if let Some(sheet) = sheet.as_mut() {
                                for r in row..row + row_repeats {
                                    for c in first_col..first_col + col_repeats {
                                        sheet.set(r, c, content.clone());
                                    }
                                }
                            }
                        }
                        row = row.saturating_add(row_repeats);
                    }
                    "text:p" => {
                        if let Some(cell) = cell.as_mut() {
                            cell.open_paragraphs = cell.open_paragraphs.saturating_sub(1);
                        }
                    }
                    _ => {}
                }
            }
            Token::Text(text, is_raw) => {
                if let Some(cell) = cell.as_mut().filter(|cell| hidden == 0 && cell.open_paragraphs > 0) {
                    if is_raw {
                        cell.text.push_str(text);
                    } else {
                        cell.text.push_str(&xml_unescape(text));
                    }
                }
            }
        }
    }
    if !is_spreadsheet {
        return Err(OoxmlError::InvalidFormat("not a spreadsheet".into()));
    }
    Ok(book)
}

fn close_cell(cell: &mut Option<OpenCell>, col: &mut usize, in_row: &mut Vec<(usize, usize, XlsxCell)>) {
    let Some(open) = cell.take() else { return };
    let repeats = repeats(open.attrs, "table:number-columns-repeated");
    in_row.extend(open.finish().map(|content| (*col, repeats, content)));
    *col = col.saturating_add(repeats);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsx::{XlsxSheet, XlsxValue};
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    /// Written by LibreOffice from `calc.fods` beside it.
    fn calc() -> XlsxWorkbook {
        read_ods(include_bytes!("../tests/fixtures/calc.ods")).unwrap()
    }

    fn value(sheet: &XlsxSheet, row: usize, col: usize) -> XlsxValue {
        sheet.get(row, col).map_or(XlsxValue::Empty, |cell| cell.value.clone())
    }

    fn text(of: &str) -> XlsxValue {
        XlsxValue::String(of.into())
    }

    fn zipped(content: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    /// A workbook with these rows in its one sheet.
    fn rows(rows: &str) -> Result<XlsxWorkbook, OoxmlError> {
        read_ods(&zipped(&format!(
            "<office:document-content><office:body><office:spreadsheet><table:table table:name=\"A\">{rows}\
             </table:table></office:spreadsheet></office:body></office:document-content>"
        )))
    }

    #[test]
    fn sheets_come_in_their_order_with_their_named_ranges() {
        let book = calc();
        assert_eq!(book.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Umsatz", "Second sheet", "It's"]);
        assert_eq!((value(&book.sheets[1], 1, 0), value(&book.sheets[1], 1, 1)), (text("a"), XlsxValue::Number(2.0)));
        assert_eq!(value(&book.sheets[2], 0, 0), XlsxValue::Number(3.0));
        let mut names = book.names.clone();
        names.sort();
        let named = |name: &str, cells: &str| (name.to_string(), cells.to_string());
        // `Rate` is a number with a name, not cells, and the filter of a sheet is no name either.
        assert_eq!(
            names,
            [
                named("Local", "Umsatz!$A$2:$B$4"),
                named("Quoted", "'It''s'!$A$1"),
                named("Revenue", "Umsatz!$A$1:$C$4"),
                named("Small", "'Second sheet'!$A$1:$B$2"),
            ]
        );
    }

    #[test]
    fn numbers_percentages_dates_and_times_are_read_whatever_the_language_shows() {
        let book = calc();
        let sheet = &book.sheets[0];
        // German formats: the file shows 1.234,50 and 45,5 % and 9.876,50 €.
        assert_eq!(value(sheet, 1, 1), XlsxValue::Number(1234.5));
        assert_eq!(value(sheet, 1, 2), XlsxValue::Number(-0.25));
        assert_eq!(value(sheet, 2, 1), XlsxValue::Number(0.455));
        assert!(sheet.get(2, 1).unwrap().num_fmt.as_deref().unwrap().contains('%'));
        assert_eq!(value(sheet, 3, 1), XlsxValue::Number(9876.5));
        assert_eq!(value(sheet, 3, 2), XlsxValue::Bool(true));
        // A date carries what Calc shows, so a name such as a quarter stays one.
        assert_eq!(value(sheet, 0, 3), XlsxValue::DateSerial(46296.0));
        assert_eq!(sheet.get(0, 3).unwrap().num_fmt.as_deref(), Some("\"Okt 26\""));
        assert_eq!(value(sheet, 0, 4), XlsxValue::DateSerial(46113.0));
        assert_eq!(sheet.get(0, 4).unwrap().num_fmt.as_deref(), Some("\"Q2 26\""));
        assert_eq!(value(sheet, 13, 2), XlsxValue::DateSerial(46113.75));
        assert_eq!(value(sheet, 13, 3), XlsxValue::Number(0.5625));
    }

    #[test]
    fn formulas_keep_their_results_and_errors() {
        let book = calc();
        let sheet = &book.sheets[0];
        let cell = |row, col| {
            let cell = sheet.get(row, col).unwrap();
            (cell.formula.clone().unwrap(), cell.value.clone())
        };
        assert_eq!(cell(4, 1), ("=SUM([.B2:.B4])".into(), XlsxValue::Number(11111.455)));
        assert_eq!(cell(13, 0), ("=1/0".into(), XlsxValue::Error("#DIV/0!".into())));
        assert_eq!(cell(13, 1), ("=\"a\"&\"b\"".into(), text("ab")));
    }

    #[test]
    fn repeated_and_empty_cells_stay_in_their_places() {
        let book = calc();
        let sheet = &book.sheets[0];
        assert_eq!((0..5).map(|col| value(sheet, 6, col)).collect::<Vec<_>>(), [7.0, 7.0, 7.0, 7.0].map(XlsxValue::Number).into_iter().chain([XlsxValue::Empty]).collect::<Vec<_>>());
        for row in 7..10 {
            assert_eq!((value(sheet, row, 0), value(sheet, row, 1)), (text("gleich"), XlsxValue::Number(1.0)));
        }
        assert_eq!((value(sheet, 11, 0), value(sheet, 11, 4), value(sheet, 11, 5)), (text("links"), XlsxValue::Empty, text("rechts")));
        // A merged cell takes two places.
        assert_eq!((value(sheet, 14, 0), value(sheet, 14, 1), value(sheet, 14, 2)), (text("merged"), XlsxValue::Empty, XlsxValue::Number(5.0)));
        assert_eq!(value(sheet, 15, 0), text("grouped"));
        // Nothing is stored for the empty cells that fill the rows to the end.
        assert_eq!(sheet.dimensions(), (16, 6));
    }

    #[test]
    fn texts_keep_spaces_and_lines_and_leave_comments_out() {
        let book = calc();
        let sheet = &book.sheets[0];
        assert_eq!(value(sheet, 0, 1), text("2025"));
        assert_eq!(value(sheet, 2, 0), text("Süd & <West>"));
        assert_eq!(value(sheet, 12, 0), text("  two   spaces"));
        assert_eq!(value(sheet, 12, 1), text("line one\nline two"));
        assert_eq!(value(sheet, 12, 2), text("see this "));
    }

    #[test]
    fn what_other_writers_may_put_in_a_cell_is_read() {
        let book = rows(
            "<table:table-row><table:table-cell office:value-type=\"string\"><!-- a > b --><text:p>a<text:tab/><text:span>b</text:span>\
             <text:line-break/><![CDATA[<c>]]></text:p><text:p/><text:p>d</text:p></table:table-cell>\
             <table:table-cell table:formula=\"of:=IF(1>0;2;3)\"/><table:table-cell><text:p>bare</text:p></table:table-cell></table:table-row>",
        )
        .unwrap();
        let sheet = &book.sheets[0];
        assert_eq!(value(sheet, 0, 0), text("a\tb\n<c>\n\nd"));
        // Saved without its result: the link says so rather than showing nothing.
        let cell = sheet.get(0, 1).unwrap();
        assert_eq!((cell.formula.as_deref(), &cell.value), (Some("=IF(1>0;2;3)"), &XlsxValue::Empty));
        assert_eq!(value(sheet, 0, 2), text("bare"));
    }

    #[test]
    fn copies_of_other_workbooks_are_not_sheets() {
        let book = read_ods(&zipped(
            "<office:spreadsheet><table:table table:name=\"Mine\"/><table:table table:name=\"'file:///other.ods'#Data\">\
             <table:table-row><table:table-cell office:value-type=\"float\" office:value=\"1\"/></table:table-row></table:table>\
             <table:dde-links><table:dde-link><table:table><table:table-row/></table:table></table:dde-link></table:dde-links></office:spreadsheet>",
        ))
        .unwrap();
        assert_eq!(book.sheets, [XlsxSheet::new("Mine")]);
    }

    #[test]
    fn a_small_file_that_claims_a_billion_cells_is_refused_at_once() {
        let started = std::time::Instant::now();
        let many = "table:number-columns-repeated=\"1000000000\"";
        let row = |cell: &str| format!("<table:table-row table:number-rows-repeated=\"1000000000\">{cell}</table:table-row>");
        let number = format!("<table:table-cell {many} office:value-type=\"float\" office:value=\"1\"/>");
        assert!(matches!(rows(&row(&number)), Err(OoxmlError::SecurityGuard(_))));
        // Within the grid of a sheet, but too many for a chart to ever need.
        let full = "<table:table-row table:number-rows-repeated=\"1048576\"><table:table-cell office:value-type=\"float\" office:value=\"1\"/></table:table-row>";
        assert!(matches!(rows(full), Err(OoxmlError::SecurityGuard(_))));
        // A long text that is copied many times.
        let long = format!(
            "<table:table-row><table:table-cell table:number-columns-repeated=\"16000\" office:value-type=\"string\"><text:p>{}</text:p></table:table-cell></table:table-row>",
            "abc".repeat(1000)
        );
        assert!(matches!(rows(&long), Err(OoxmlError::SecurityGuard(_))));
        // A cell past the end of every sheet.
        let beyond = format!("{}<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"1\"/></table:table-row>", row("<table:table-cell/>"));
        assert!(matches!(rows(&beyond), Err(OoxmlError::SecurityGuard(_))));
        // Empty cells are never stored, however many there are.
        let empty = row(&format!("<table:table-cell {many}/>")).repeat(1000);
        let empty = format!("<office:spreadsheet><table:table table:name=\"A\">{empty}</table:table></office:spreadsheet>");
        assert_eq!(read_content(&empty).unwrap().sheets[0].dimensions(), (0, 0));
        assert!(started.elapsed().as_secs() < 3, "{:?}", started.elapsed());
    }

    #[test]
    fn a_text_of_a_billion_spaces_is_cut() {
        let book = rows(&format!(
            "<table:table-row><table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell></table:table-row>",
            "<text:s text:c=\"4000000000\"/>".repeat(3)
        ))
        .unwrap();
        assert!(matches!(value(&book.sheets[0], 0, 0), XlsxValue::String(s) if s.len() == MAX_TEXT));
    }

    #[test]
    fn a_date_that_no_calendar_has_is_no_value() {
        assert_eq!(date_serial("2026-04-01T18:00:00.5Z").map(f64::floor), Some(46113.0));
        for date in ["2026-13-01", "99999-01-01", "2026-04-01T1e300:00:00", "2026-04-01TNaN:00", "soon"] {
            assert_eq!(date_serial(date), None, "{date}");
        }
    }

    #[test]
    fn a_damaged_file_is_never_a_crash() {
        let mut calc = safe_read_zip_entries(include_bytes!("../tests/fixtures/calc.ods")).unwrap();
        let content = calc.remove("content.xml").unwrap();
        // Cut off anywhere, and with one character swapped for one that means something.
        for at in 0..content.len() {
            let _ = read_content(&String::from_utf8_lossy(&content[..at]));
            let mut broken = content.clone();
            broken[at] = b"<>\"'&;.=:!-[?/ 9T"[at % 17];
            let _ = read_content(&String::from_utf8_lossy(&broken));
        }
    }

    #[test]
    fn folders_in_folders_are_read_without_going_deep() {
        let depth = 100_000;
        let content = format!(
            "<office:spreadsheet><table:table table:name=\"A\">{}<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"4\"/></table:table-row>{}</table:table></office:spreadsheet>",
            "<table:table-row-group>".repeat(depth),
            "</table:table-row-group>".repeat(depth)
        );
        assert_eq!(value(&read_content(&content).unwrap().sheets[0], 0, 0), XlsxValue::Number(4.0));
    }

    #[test]
    fn a_file_that_is_no_spreadsheet_or_that_brings_entities_is_refused() {
        assert!(matches!(read_ods(b"not a zip"), Err(OoxmlError::Zip(_))));
        assert!(matches!(read_ods(&zipped("<office:presentation/>")), Err(OoxmlError::InvalidFormat(_))));
        let entity = "<!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><office:spreadsheet/>";
        assert!(matches!(read_ods(&zipped(entity)), Err(OoxmlError::SecurityGuard(_))));
        // The same limit on what a file unpacks to as for `.xlsx`.
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default()).unwrap();
        zip.write_all(&vec![b' '; 256 * 1024]).unwrap();
        assert!(matches!(read_ods(&zip.finish().unwrap().into_inner()), Err(OoxmlError::SecurityGuard(_))));
    }
}
