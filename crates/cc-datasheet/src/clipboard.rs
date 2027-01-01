//! Zero-network Excel / clipboard tabular parser (TSV, RFC-4180 CSV, HTML `<table>`).

use cc_core::decimals::{number_switches, switch_numbers, DecimalMode};
use serde::{Deserialize, Serialize};

pub const MAX_PARSED_ROWS: usize = 50_000;
pub const MAX_PARSED_COLS: usize = 256;
pub const MAX_PARSED_CELLS: usize = 500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardFormat {
    Tsv,
    Csv,
    Html,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedTable {
    pub rows: Vec<Vec<String>>,
    pub format: ClipboardFormat,
}

const MISSING_TOKENS: &[&str] = &[
    "", "-", "–", "—", "na", "n/a", "#n/a", "#div/0!", "#value!", "#ref!", "null", "none", "tbd",
    "nm", "n/m",
];

/// Parses consulting/financial numeric tokens such as `"$1,234.5M"`, `"(12.3%)"`, `"1.234,56"`.
/// True for what stands for no number, such as a dash or "TBD".
pub fn is_missing(token: &str) -> bool {
    MISSING_TOKENS.contains(&token.trim().to_ascii_lowercase().as_str())
}

pub fn parse_numeric_token(raw: &str) -> Option<f64> {
    let trimmed = raw
        .replace('\u{00a0}', " ")
        .replace('\u{2212}', "-")
        .trim()
        .to_string();
    if is_missing(&trimmed) {
        return None;
    }

    let mut is_negative = false;
    let mut core = trimmed.as_str();
    if core.starts_with('(') && core.ends_with(')') && core.len() >= 2 {
        is_negative = true;
        core = core[1..core.len() - 1].trim();
    }

    // Strip leading currency signs / +/-.
    let mut start = 0usize;
    for (idx, ch) in core.char_indices() {
        if matches!(ch, '+' | '-' | '$' | '€' | '£' | '¥') || ch.is_whitespace() {
            if ch == '-' {
                is_negative = !is_negative;
            }
            start = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    core = &core[start..];

    if let Some(stripped) = core.strip_prefix("CHF").or_else(|| core.strip_prefix("chf")) {
        core = stripped.trim_start();
    }

    let mut s = core.trim_end().to_string();
    for suffix in [
        "usd", "eur", "gbp", "jpy", "pts", "pt", "bps", "pp", "bn", "mm", "%", "b", "m", "k", "t",
        "x",
    ] {
        if s.to_ascii_lowercase().ends_with(suffix) && s.len() > suffix.len() {
            let cut = s.len() - suffix.len();
            if s.is_char_boundary(cut) {
                s.truncate(cut);
                s = s.trim_end().to_string();
                break;
            }
        }
    }
    for suffix in ["%", "pp"] {
        if s.to_ascii_lowercase().ends_with(suffix) && s.len() > suffix.len() {
            let cut = s.len() - suffix.len();
            if s.is_char_boundary(cut) {
                s.truncate(cut);
                s = s.trim_end().to_string();
                break;
            }
        }
    }
    s = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() || MISSING_TOKENS.contains(&s.to_ascii_lowercase().as_str()) {
        return None;
    }
    // Reject comma-space-separated lists (e.g. "12, 24, 64" from TCROUND display) so they stay text.
    if trimmed.contains(", ") {
        return None;
    }
    if let Some(rest) = s.strip_prefix('-') {
        is_negative = !is_negative;
        s = rest.to_string();
    } else if let Some(rest) = s.strip_prefix('+') {
        s = rest.to_string();
    }

    let last_comma = s.rfind(',');
    let last_dot = s.rfind('.');
    let normalized = match (last_comma, last_dot) {
        (Some(lc), Some(ld)) => {
            if lc > ld {
                s.replace('.', "").replace(',', ".")
            } else {
                s.replace(',', "")
            }
        }
        (Some(lc), None) => {
            let count = s.matches(',').count();
            let after = s.len() - lc - 1;
            // No number has thousands after a lone zero.
            if count == 1 && (after != 3 || &s[..lc] == "0") {
                s.replace(',', ".")
            } else {
                s.replace(',', "")
            }
        }
        (None, Some(_)) => {
            if s.matches('.').count() > 1 {
                s.replace('.', "")
            } else {
                s
            }
        }
        (None, None) => s,
    };

    if normalized.is_empty()
        || normalized == "."
        || !normalized.chars().all(|c| c.is_ascii_digit() || c == '.')
        || normalized.matches('.').count() > 1
    {
        return None;
    }
    let val = normalized.parse::<f64>().ok()?;
    if !val.is_finite() {
        return None;
    }
    let signed = if is_negative { -val } else { val };
    Some(if signed == 0.0 { 0.0 } else { signed })
}

fn decode_html_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let lower = ent.to_ascii_lowercase();
            match lower.as_str() {
                "nbsp" => out.push(' '),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" | "#39" => out.push('\''),
                "amp" => out.push('&'),
                _ if lower.starts_with("#x") => {
                    if let Ok(cp) = u32::from_str_radix(&lower[2..], 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ if lower.starts_with('#') => {
                    if let Ok(cp) = lower[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(ent);
                    out.push(';');
                }
            }
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn strip_html_tags_linear(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for ch in html.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let t = tag.trim().to_ascii_lowercase();
                if t == "br" || t.starts_with("br ") || t.starts_with("br/") {
                    out.push(' ');
                }
                tag.clear();
            } else {
                tag.push(ch);
            }
        } else if ch == '<' {
            in_tag = true;
            tag.clear();
        } else {
            out.push(ch);
        }
    }
    out
}

fn find_tag_contents<'a>(html: &'a str, tag: &str) -> Vec<&'a str> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(&open) {
        let start = cursor + rel;
        let after = start + open.len();
        let next = lower.as_bytes().get(after).copied();
        if !matches!(next, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
            cursor = after;
            continue;
        }
        let Some(gt_rel) = lower[after..].find('>') else {
            break;
        };
        let content_start = after + gt_rel + 1;
        let Some(end_rel) = lower[content_start..].find(&close) else {
            break;
        };
        let end = content_start + end_rel;
        out.push(&html[content_start..end]);
        cursor = end + close.len();
    }
    out
}

fn too_large(most: usize, what: &str) -> String {
    format!("This table is too large. A sheet takes up to {most} {what}.")
}

fn parse_html_table(input: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut total_cells = 0usize;
    for row_html in find_tag_contents(input, "tr") {
        if rows.len() >= MAX_PARSED_ROWS {
            return Err(too_large(MAX_PARSED_ROWS, "rows"));
        }
        let lower = row_html.to_ascii_lowercase();
        let mut cells = Vec::new();
        let mut cursor = 0usize;
        while cursor < lower.len() {
            let next_td = lower[cursor..].find("<td").map(|o| cursor + o);
            let next_th = lower[cursor..].find("<th").map(|o| cursor + o);
            let start = match (next_td, next_th) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => break,
            };
            let tag = &lower[start + 1..start + 3];
            let next_ch = lower.as_bytes().get(start + 3).copied();
            if !matches!(next_ch, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
                cursor = start + 3;
                continue;
            }
            let Some(gt_rel) = lower[start + 3..].find('>') else {
                break;
            };
            let content_start = start + 3 + gt_rel + 1;
            let close = format!("</{tag}>");
            let Some(end_rel) = lower[content_start..].find(&close) else {
                break;
            };
            let end = content_start + end_rel;
            if cells.len() >= MAX_PARSED_COLS {
                return Err(too_large(MAX_PARSED_COLS, "columns"));
            }
            total_cells += 1;
            if total_cells > MAX_PARSED_CELLS {
                return Err(too_large(MAX_PARSED_CELLS, "cells"));
            }
            let inner = strip_html_tags_linear(&row_html[content_start..end]);
            let decoded = decode_html_entities(&inner);
            let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
            cells.push(collapsed);
            cursor = end + close.len();
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    Ok(rows)
}

fn parse_delimited(input: &str, delim: char) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut total_cells = 0usize;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    cell.push('"');
                    i += 2;
                } else {
                    in_quotes = false;
                    i += 1;
                }
            } else {
                cell.push(ch);
                i += 1;
            }
        } else if ch == '"' && cell.is_empty() && delim != '\t' {
            in_quotes = true;
            i += 1;
        } else if ch == delim {
            if row.len() >= MAX_PARSED_COLS {
                return Err(too_large(MAX_PARSED_COLS, "columns"));
            }
            total_cells += 1;
            if total_cells > MAX_PARSED_CELLS {
                return Err(too_large(MAX_PARSED_CELLS, "cells"));
            }
            row.push(cell.trim().to_string());
            cell.clear();
            i += 1;
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.get(i + 1) == Some(&'\n') {
                i += 1;
            }
            row.push(cell.trim().to_string());
            cell.clear();
            if !(row.len() == 1 && row[0].is_empty()) {
                if rows.len() >= MAX_PARSED_ROWS {
                    return Err(too_large(MAX_PARSED_ROWS, "rows"));
                }
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            i += 1;
        } else {
            cell.push(ch);
            i += 1;
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell.trim().to_string());
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

pub fn parse_clipboard(input: &str) -> Result<ParsedTable, String> {
    let lower = input.to_ascii_lowercase();
    if lower.contains("<table") && lower.contains("<tr") {
        let rows = parse_html_table(input)?;
        return Ok(ParsedTable {
            rows,
            format: ClipboardFormat::Html,
        });
    }
    if input.contains('\t') {
        let rows = parse_delimited(input, '\t')?;
        return Ok(ParsedTable {
            rows,
            format: ClipboardFormat::Tsv,
        });
    }
    let rows = parse_delimited(input, ',')?;
    Ok(ParsedTable {
        rows,
        format: ClipboardFormat::Csv,
    })
}

fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], order: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|pair| order([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Not UTF-8: an older Windows Excel, where a byte is a letter and 0x80 the euro sign.
        _ => String::from_utf8(bytes.to_vec())
            .unwrap_or_else(|_| bytes.iter().map(|&b| if b == 0x80 { '€' } else { b as char }).collect()),
    }
}

/// Reads a `.csv` file. Numbers come out with a decimal point, however the file writes them.
pub fn parse_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let text = decode_text(bytes);
    if text.contains('\0') {
        return Err("This is not a text file.".into());
    }
    let first = text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
    let outside_quotes = || first.split('"').step_by(2);
    // On a tie the later one wins: a comma may stand in a name.
    let delim = [',', '\t', ';'].into_iter().max_by_key(|d| outside_quotes().map(|part| part.matches(*d).count()).sum::<usize>());
    let delim = delim.unwrap_or(',');
    let mut rows = parse_delimited(&text, delim)?;
    let count = |mode| rows.iter().flatten().map(|cell| number_switches(cell, mode).len()).sum::<usize>();
    let (commas, points) = (count(DecimalMode::CommaToDot), count(DecimalMode::DotToComma));
    // Excel separates with semicolons where the comma starts the decimals.
    if commas > points || commas == points && delim == ';' {
        rows.iter_mut().flatten().for_each(|cell| *cell = switch_numbers(cell, DecimalMode::CommaToDot));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> Result<Vec<Vec<String>>, String> {
        Ok(rows.iter().map(|row| row.iter().map(ToString::to_string).collect()).collect())
    }

    #[test]
    fn a_comma_behind_a_lone_zero_is_a_decimal() {
        for (typed, number) in [("0,625", 0.625), ("-0,625", -0.625), ("(0,625)", -0.625), ("0,625%", 0.625), ("€0,625", 0.625)] {
            assert_eq!(parse_numeric_token(typed), Some(number), "{typed}");
        }
        // Three digits behind any other comma are still thousands.
        for (typed, number) in [("1,625", 1625.0), ("10,625", 10625.0), ("1,234.56", 1234.56)] {
            assert_eq!(parse_numeric_token(typed), Some(number), "{typed}");
        }
        assert_eq!(parse_numeric_token("12, 24, 64"), None);
    }

    /// A saved sheet keeps the number, not what was typed.
    #[test]
    fn a_decimal_comma_is_still_there_after_saving() {
        let mut ds = crate::Datasheet::new("s", 1, 2);
        ds.set_cell(0, 0, "0,625");
        ds.set_cell(0, 1, "0,001");
        let saved = crate::Datasheet::from_xlsx_sheet(&ds.to_xlsx_sheet());
        assert_eq!((saved.get_raw(0, 0), saved.get_raw(0, 1)), ("0.625", "0.001"));
    }

    #[test]
    fn a_table_that_is_too_large_is_refused_in_plain_words() {
        let wide = |cell: &str, sep: &str| vec![cell; MAX_PARSED_COLS + 2].join(sep);
        let html = format!("<table><tr>{}</tr></table>", wide("<td>1</td>", ""));
        for refused in [parse_csv(wide("1", ",").as_bytes()).unwrap_err(), parse_html_table(&html).unwrap_err(), parse_csv("1\n".repeat(MAX_PARSED_ROWS + 1).as_bytes()).unwrap_err()] {
            assert!(refused.starts_with("This table is too large.") && refused.ends_with('.'), "{refused}");
        }
    }

    #[test]
    fn a_csv_file_from_a_us_excel_is_read() {
        let file = "Segment,FY25,FY26\r\n\"Direct, online\",\"1,234\",1.234\r\nShop,(5.5%),\r\n";
        assert_eq!(parse_csv(file.as_bytes()), table(&[&["Segment", "FY25", "FY26"], &["Direct, online", "1,234", "1.234"], &["Shop", "(5.5%)", ""]]));
    }

    #[test]
    fn a_csv_file_from_a_european_excel_means_the_same_numbers() {
        let file = "Segment;FY25;FY26\nDirect;1.234;1,234\nShop;1.234.567,8;-12,5 %\n\"A; B\";2;0,5\n";
        let rows = parse_csv(file.as_bytes()).unwrap();
        let number = |r: usize, c: usize| parse_numeric_token(&rows[r][c]);
        assert_eq!([number(1, 1), number(1, 2)], [Some(1234.0), Some(1.234)], "a dot groups thousands, a comma starts the decimals");
        assert_eq!([number(2, 1), number(2, 2), number(3, 2)], [Some(1234567.8), Some(-12.5), Some(0.5)]);
        assert_eq!(rows[3][0], "A; B");
        let only_thousands = parse_csv(b"Segment;FY25\nDirect;1.234\n").unwrap();
        assert_eq!(parse_numeric_token(&only_thousands[1][1]), Some(1234.0), "semicolons are used where the comma starts the decimals");
        let with_points = parse_csv(b"Segment;FY25\nDirect;12.5\nShop;1.234\n").unwrap();
        assert_eq!(parse_numeric_token(&with_points[2][1]), Some(1.234), "12.5 shows that this file uses points");
    }

    #[test]
    fn dates_and_names_in_a_csv_file_stay_as_they_are() {
        let file = "Name;31.12.2026;Q1, Q2\nPlan 2.0;2026-04-01;1,5\n";
        assert_eq!(parse_csv(file.as_bytes()), table(&[&["Name", "31.12.2026", "Q1, Q2"], &["Plan 2.0", "2026-04-01", "1.5"]]));
    }

    #[test]
    fn every_kind_of_text_file_excel_writes_is_read() {
        let text = "Größe;€\nA;1\n";
        let wanted = table(&[&["Größe", "€"], &["A", "1"]]);
        let utf16 = |order: fn(u16) -> [u8; 2]| std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(order).collect::<Vec<u8>>();
        assert_eq!(parse_csv(text.as_bytes()), wanted);
        assert_eq!(parse_csv(format!("\u{feff}{text}").as_bytes()), wanted, "with a mark at the start");
        assert_eq!(parse_csv(&utf16(u16::to_le_bytes)), wanted);
        assert_eq!(parse_csv(&utf16(u16::to_be_bytes)), wanted);
        assert_eq!(parse_csv(b"Gr\xf6\xdfe;\x80\nA;1\n"), wanted, "from an older Windows Excel");
        assert_eq!(parse_csv("Größe\t€\rA\t1\r".as_bytes()), wanted, "tabs, and the line ends of an old Mac");
        assert!(parse_csv(b"PK\x03\x04\0\0\x08").is_err(), "a workbook with the wrong ending");
        assert_eq!(parse_csv(b""), Ok(Vec::new()));
    }
}
