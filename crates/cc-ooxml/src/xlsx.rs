//! Standard OOXML `.xlsx` reader/writer with zip-bomb and XXE guards.

use crate::OoxmlError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const MAX_ZIP_ENTRIES: usize = 256;
pub const MAX_ZIP_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_ZIP_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_ZIP_RATIO: u64 = 100;
const RATIO_CHECK_MIN_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum XlsxValue {
    Empty,
    Number(f64),
    String(String),
    Bool(bool),
    DateSerial(f64),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XlsxCell {
    pub value: XlsxValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_fmt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgb: Option<u32>,
}

impl XlsxCell {
    pub fn empty() -> Self {
        Self {
            value: XlsxValue::Empty,
            formula: None,
            num_fmt: None,
            fill_rgb: None,
        }
    }

    pub fn number(v: f64) -> Self {
        Self {
            value: XlsxValue::Number(v),
            formula: None,
            num_fmt: None,
            fill_rgb: None,
        }
    }

    pub fn string(v: impl Into<String>) -> Self {
        Self {
            value: XlsxValue::String(v.into()),
            formula: None,
            num_fmt: None,
            fill_rgb: None,
        }
    }

    pub fn date_serial(serial: f64) -> Self {
        Self {
            value: XlsxValue::DateSerial(serial),
            formula: None,
            num_fmt: Some("yyyy-mm-dd".to_string()),
            fill_rgb: None,
        }
    }

    pub fn formula(formula: impl Into<String>, cached: XlsxValue) -> Self {
        Self {
            value: cached,
            formula: Some(formula.into()),
            num_fmt: None,
            fill_rgb: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XlsxSheet {
    pub name: String,
    /// Sparse map of `(row_0based, col_0based)` -> cell.
    pub cells: BTreeMap<(usize, usize), XlsxCell>,
}

impl XlsxSheet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            cells: BTreeMap::new(),
        }
    }

    pub fn set(&mut self, row: usize, col: usize, cell: XlsxCell) {
        self.cells.insert((row, col), cell);
    }

    pub fn get(&self, row: usize, col: usize) -> Option<&XlsxCell> {
        self.cells.get(&(row, col))
    }

    pub fn dimensions(&self) -> (usize, usize) {
        let mut max_r = 0usize;
        let mut max_c = 0usize;
        for &(r, c) in self.cells.keys() {
            max_r = max_r.max(r + 1);
            max_c = max_c.max(c + 1);
        }
        (max_r, max_c)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XlsxWorkbook {
    pub sheets: Vec<XlsxSheet>,
    /// The named ranges, each with its cells. They are read but not written.
    #[serde(default)]
    pub names: Vec<(String, String)>,
}

impl XlsxWorkbook {
    pub fn single_sheet(sheet: XlsxSheet) -> Self {
        Self {
            sheets: vec![sheet],
            names: Vec::new(),
        }
    }

    pub fn sheet_by_name(&self, name: &str) -> Option<&XlsxSheet> {
        self.sheets.iter().find(|s| s.name == name)
    }

    pub fn upsert_sheet(&mut self, sheet: XlsxSheet) {
        if let Some(existing) = self.sheets.iter_mut().find(|s| s.name == sheet.name) {
            *existing = sheet;
        } else {
            self.sheets.push(sheet);
        }
    }
}

pub fn col_to_letters(mut col: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

pub fn letters_to_col(letters: &str) -> Option<usize> {
    if letters.is_empty() {
        return None;
    }
    let mut acc: usize = 0;
    for b in letters.bytes() {
        let upper = b.to_ascii_uppercase();
        if !upper.is_ascii_uppercase() {
            return None;
        }
        acc = acc.checked_mul(26)?.checked_add((upper - b'A') as usize + 1)?;
    }
    Some(acc - 1)
}

pub fn col_row_to_a1(row: usize, col: usize) -> String {
    format!("{}{}", col_to_letters(col), row + 1)
}

pub fn a1_to_col_row(s: &str) -> Option<(usize, usize)> {
    let clean = s.trim().replace('$', "");
    let split = clean.find(|c: char| c.is_ascii_digit())?;
    let col = letters_to_col(&clean[..split])?;
    let row_1: usize = clean[split..].parse().ok()?;
    // A sheet of Excel ends at XFD1048576.
    ((1..=1_048_576).contains(&row_1) && col < 16_384).then(|| (row_1 - 1, col))
}

pub fn guard_xml_no_xxe(xml: &str) -> Result<(), OoxmlError> {
    let upper = xml.to_ascii_uppercase();
    if upper.contains("<!DOCTYPE") || upper.contains("<!ENTITY") {
        return Err(OoxmlError::SecurityGuard(
            "XML contains forbidden DOCTYPE or ENTITY declaration".into(),
        ));
    }
    Ok(())
}

pub fn safe_read_zip_entries(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, OoxmlError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| OoxmlError::Zip(e.to_string()))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(OoxmlError::SecurityGuard(format!(
            "ZIP entry count {} exceeds limit {}",
            archive.len(),
            MAX_ZIP_ENTRIES
        )));
    }
    let mut total: u64 = 0;
    let mut out = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| OoxmlError::Zip(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| OoxmlError::Zip(e.to_string()))?
            .into_owned();
        if name.contains("..") || name.starts_with('/') {
            return Err(OoxmlError::SecurityGuard(format!(
                "unsafe ZIP entry path: {name}"
            )));
        }
        let declared_size = entry.size();
        let compressed = entry.compressed_size().max(1);
        if declared_size > MAX_ZIP_FILE_BYTES {
            return Err(OoxmlError::SecurityGuard(format!(
                "ZIP entry '{name}' size {declared_size} exceeds limit {MAX_ZIP_FILE_BYTES}"
            )));
        }
        if declared_size > RATIO_CHECK_MIN_BYTES && declared_size / compressed > MAX_ZIP_RATIO {
            return Err(OoxmlError::SecurityGuard(format!(
                "ZIP entry '{name}' compression ratio exceeds limit {MAX_ZIP_RATIO}x"
            )));
        }
        let mut buf = Vec::new();
        let mut limited = entry.by_ref().take(MAX_ZIP_FILE_BYTES + 1);
        limited
            .read_to_end(&mut buf)
            .map_err(|e| OoxmlError::Zip(e.to_string()))?;
        if buf.len() as u64 > MAX_ZIP_FILE_BYTES {
            return Err(OoxmlError::SecurityGuard(format!(
                "ZIP entry '{name}' actual size exceeds limit {MAX_ZIP_FILE_BYTES}"
            )));
        }
        if buf.len() as u64 > RATIO_CHECK_MIN_BYTES
            && (buf.len() as u64) / compressed > MAX_ZIP_RATIO
        {
            return Err(OoxmlError::SecurityGuard(format!(
                "ZIP entry '{name}' actual compression ratio exceeds limit {MAX_ZIP_RATIO}x"
            )));
        }
        total = total.saturating_add(buf.len() as u64);
        if total > MAX_ZIP_TOTAL_BYTES {
            return Err(OoxmlError::SecurityGuard(format!(
                "ZIP total uncompressed size exceeds limit {MAX_ZIP_TOTAL_BYTES}"
            )));
        }
        out.insert(name, buf);
    }
    Ok(out)
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        // The longest is `&#x10FFFF;`. Looking further for each of many & would take minutes.
        if let Some(semi) = after.bytes().take(12).position(|b| b == b';') {
            let ent = &after[..semi];
            match ent {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    if let Ok(code) = u32::from_str_radix(&ent[2..], 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
                _ if ent.starts_with('#') => {
                    if let Ok(code) = ent[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(code) {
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

fn builtin_num_fmt(id: u32) -> Option<&'static str> {
    match id {
        0 => Some("General"),
        1 => Some("0"),
        2 => Some("0.00"),
        3 => Some("#,##0"),
        4 => Some("#,##0.00"),
        9 => Some("0%"),
        10 => Some("0.00%"),
        11 => Some("0.00E+00"),
        14 => Some("mm-dd-yy"),
        15 => Some("d-mmm-yy"),
        16 => Some("d-mmm"),
        17 => Some("mmm-yy"),
        22 => Some("m/d/yy h:mm"),
        _ => None,
    }
}

fn is_date_num_fmt(fmt: &str) -> bool {
    let lower = fmt.to_ascii_lowercase();
    let stripped = strip_quoted_fmt(&lower);
    stripped.contains('y') || stripped.contains('d')
}

fn strip_quoted_fmt(s: &str) -> String {
    let mut out = String::new();
    let mut in_quote = false;
    let mut in_bracket = false;
    for ch in s.chars() {
        match ch {
            '"' => in_quote = !in_quote,
            '[' if !in_quote => in_bracket = true,
            ']' if !in_quote => in_bracket = false,
            c if !in_quote && !in_bracket => out.push(c),
            _ => {}
        }
    }
    out
}

pub(crate) fn xml_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let mut i = 0usize;
    let bytes = attrs.as_bytes();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val = &attrs[val_start..i];
        if i < bytes.len() {
            i += 1;
        }
        if name == key {
            return Some(val);
        }
    }
    None
}

fn extract_tag_content<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find(&open) {
        let start = pos + rel;
        let after = start + open.len();
        let next = xml.as_bytes().get(after).copied();
        if matches!(next, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
            let gt = xml[after..].find('>')? + after;
            if xml.as_bytes().get(gt.saturating_sub(1)) == Some(&b'/') {
                return Some("");
            }
            let content_start = gt + 1;
            let end = xml[content_start..].find(&close)? + content_start;
            return Some(&xml[content_start..end]);
        }
        pos = after;
    }
    None
}

fn iter_elements<'a>(xml: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut results = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find(&open) {
        let start = pos + rel;
        let after = start + open.len();
        let next = xml.as_bytes().get(after).copied();
        if matches!(
            next,
            Some(b'>') | Some(b'/') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            let Some(gt_rel) = xml[after..].find('>') else {
                break;
            };
            let gt = after + gt_rel;
            let self_closing = xml.as_bytes().get(gt.saturating_sub(1)) == Some(&b'/');
            let attrs_end = if self_closing { gt - 1 } else { gt };
            let attrs = xml[after..attrs_end].trim();
            if self_closing {
                results.push((attrs, ""));
                pos = gt + 1;
            } else {
                let content_start = gt + 1;
                let Some(end_rel) = xml[content_start..].find(&close) else {
                    break;
                };
                let end = content_start + end_rel;
                results.push((attrs, &xml[content_start..end]));
                pos = end + close.len();
            }
        } else {
            pos = after;
        }
    }
    results
}

fn parse_argb_or_rgb(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() == 8 {
        u32::from_str_radix(hex.get(2..)?, 16).ok()
    } else if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

pub fn write_xlsx(workbook: &XlsxWorkbook) -> Result<Vec<u8>, OoxmlError> {
    if workbook.sheets.is_empty() {
        return Err(OoxmlError::InvalidFormat("workbook must have at least one sheet".into()));
    }

    // Collect deduplicated custom number formats, fills, and cellXfs.
    let mut num_fmts: Vec<String> = Vec::new();
    let mut num_fmt_ids: BTreeMap<String, u32> = BTreeMap::new();
    let mut fills: Vec<Option<u32>> = vec![None, None]; // 0 = none, 1 = gray125
    let mut fill_ids: BTreeMap<u32, usize> = BTreeMap::new();
    let mut cell_xfs: Vec<(u32, usize)> = vec![(0, 0)]; // (numFmtId, fillId)
    let mut xf_ids: BTreeMap<(u32, usize), usize> = BTreeMap::new();
    xf_ids.insert((0, 0), 0);

    for sheet in &workbook.sheets {
        for cell in sheet.cells.values() {
            let nf_id = if let Some(ref fmt) = cell.num_fmt {
                if let Some(&id) = num_fmt_ids.get(fmt) {
                    id
                } else {
                    let id = 164 + num_fmts.len() as u32;
                    num_fmts.push(fmt.clone());
                    num_fmt_ids.insert(fmt.clone(), id);
                    id
                }
            } else {
                0
            };
            let fl_id = if let Some(rgb) = cell.fill_rgb {
                if let Some(&id) = fill_ids.get(&rgb) {
                    id
                } else {
                    let id = fills.len();
                    fills.push(Some(rgb));
                    fill_ids.insert(rgb, id);
                    id
                }
            } else {
                0
            };
            let key = (nf_id, fl_id);
            if !xf_ids.contains_key(&key) {
                let id = cell_xfs.len();
                cell_xfs.push(key);
                xf_ids.insert(key, id);
            }
        }
    }

    let mut styles = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    );
    if !num_fmts.is_empty() {
        styles.push_str(&format!("<numFmts count=\"{}\">", num_fmts.len()));
        for (idx, fmt) in num_fmts.iter().enumerate() {
            styles.push_str(&format!(
                "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>",
                164 + idx,
                xml_escape(fmt)
            ));
        }
        styles.push_str("</numFmts>");
    }
    styles.push_str(
        r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>"#,
    );
    styles.push_str(&format!("<fills count=\"{}\">", fills.len()));
    styles.push_str(r#"<fill><patternFill patternType="none"/></fill>"#);
    styles.push_str(r#"<fill><patternFill patternType="gray125"/></fill>"#);
    for fill in fills.iter().skip(2) {
        if let Some(rgb) = fill {
            styles.push_str(&format!(
                r#"<fill><patternFill patternType="solid"><fgColor rgb="FF{:06X}"/><bgColor indexed="64"/></patternFill></fill>"#,
                rgb & 0x00FF_FFFF
            ));
        }
    }
    styles.push_str("</fills>");
    styles.push_str(r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#);
    styles.push_str(r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#);
    styles.push_str(&format!("<cellXfs count=\"{}\">", cell_xfs.len()));
    for &(nf_id, fl_id) in &cell_xfs {
        let apply_nf = if nf_id != 0 { r#" applyNumberFormat="1""# } else { "" };
        let apply_fl = if fl_id != 0 { r#" applyFill="1""# } else { "" };
        styles.push_str(&format!(
            r#"<xf numFmtId="{nf_id}" fontId="0" fillId="{fl_id}" borderId="0" xfId="0"{apply_nf}{apply_fl}/>"#
        ));
    }
    styles.push_str("</cellXfs></styleSheet>");

    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    let mut wb_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (idx, sheet) in workbook.sheets.iter().enumerate() {
        let n = idx + 1;
        content_types.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        wb_xml.push_str(&format!(
            r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#,
            xml_escape(&sheet.name)
        ));
        wb_rels.push_str(&format!(
            r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        ));
    }
    let styles_rid = workbook.sheets.len() + 1;
    wb_rels.push_str(&format!(
        r#"<Relationship Id="rId{styles_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#
    ));
    content_types.push_str("</Types>");
    wb_xml.push_str("</sheets></workbook>");
    wb_rels.push_str("</Relationships>");

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut out);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let write_entry = |z: &mut ZipWriter<&mut Cursor<Vec<u8>>>, name: &str, data: &str| {
            z.start_file(name, opts)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            z.write_all(data.as_bytes())
                .map_err(|e| OoxmlError::Zip(e.to_string()))
        };

        write_entry(&mut zip, "[Content_Types].xml", &content_types)?;
        write_entry(&mut zip, "_rels/.rels", root_rels)?;
        write_entry(&mut zip, "xl/workbook.xml", &wb_xml)?;
        write_entry(&mut zip, "xl/_rels/workbook.xml.rels", &wb_rels)?;
        write_entry(&mut zip, "xl/styles.xml", &styles)?;

        for (idx, sheet) in workbook.sheets.iter().enumerate() {
            let mut rows: BTreeMap<usize, Vec<(usize, &XlsxCell)>> = BTreeMap::new();
            for (&(r, c), cell) in &sheet.cells {
                rows.entry(r).or_default().push((c, cell));
            }
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
            );
            for (r, cols) in rows {
                xml.push_str(&format!("<row r=\"{}\">", r + 1));
                for (c, cell) in cols {
                    let a1 = col_row_to_a1(r, c);
                    let nf_id = cell
                        .num_fmt
                        .as_ref()
                        .and_then(|f| num_fmt_ids.get(f))
                        .copied()
                        .unwrap_or(0);
                    let fl_id = cell
                        .fill_rgb
                        .and_then(|rgb| fill_ids.get(&rgb))
                        .copied()
                        .unwrap_or(0);
                    let s_id = xf_ids.get(&(nf_id, fl_id)).copied().unwrap_or(0);
                    let s_attr = if s_id != 0 {
                        format!(" s=\"{s_id}\"")
                    } else {
                        String::new()
                    };
                    let f_xml = if let Some(ref f) = cell.formula {
                        let stripped = f.strip_prefix('=').unwrap_or(f);
                        format!("<f>{}</f>", xml_escape(stripped))
                    } else {
                        String::new()
                    };

                    match &cell.value {
                        XlsxValue::Empty if cell.formula.is_none() && s_id == 0 => {}
                        XlsxValue::Empty => {
                            xml.push_str(&format!("<c r=\"{a1}\"{s_attr}>{f_xml}</c>"));
                        }
                        XlsxValue::Number(v) | XlsxValue::DateSerial(v) => {
                            if v.is_finite() {
                                xml.push_str(&format!("<c r=\"{a1}\"{s_attr}>{f_xml}<v>{v}</v></c>"));
                            } else {
                                xml.push_str(&format!("<c r=\"{a1}\"{s_attr} t=\"e\">{f_xml}<v>#NUM!</v></c>"));
                            }
                        }
                        XlsxValue::Bool(b) => {
                            let bv = if *b { "1" } else { "0" };
                            xml.push_str(&format!(
                                "<c r=\"{a1}\"{s_attr} t=\"b\">{f_xml}<v>{bv}</v></c>"
                            ));
                        }
                        XlsxValue::Error(e) => {
                            xml.push_str(&format!(
                                "<c r=\"{a1}\"{s_attr} t=\"e\">{f_xml}<v>{}</v></c>",
                                xml_escape(e)
                            ));
                        }
                        XlsxValue::String(s) => {
                            if cell.formula.is_some() {
                                xml.push_str(&format!(
                                    "<c r=\"{a1}\"{s_attr} t=\"str\">{f_xml}<v>{}</v></c>",
                                    xml_escape(s)
                                ));
                            } else {
                                xml.push_str(&format!(
                                    "<c r=\"{a1}\"{s_attr} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                                    xml_escape(s)
                                ));
                            }
                        }
                    }
                }
                xml.push_str("</row>");
            }
            xml.push_str("</sheetData></worksheet>");
            write_entry(&mut zip, &format!("xl/worksheets/sheet{}.xml", idx + 1), &xml)?;
        }

        zip.finish().map_err(|e| OoxmlError::Zip(e.to_string()))?;
    }
    Ok(out.into_inner())
}

pub fn read_xlsx(bytes: &[u8]) -> Result<XlsxWorkbook, OoxmlError> {
    let entries = safe_read_zip_entries(bytes)?;

    let read_xml = |path: &str| -> Result<Option<String>, OoxmlError> {
        let Some(raw) = entries.get(path) else {
            return Ok(None);
        };
        let s = String::from_utf8(raw.clone())
            .map_err(|e| OoxmlError::Xml(format!("invalid UTF-8 in {path}: {e}")))?;
        guard_xml_no_xxe(&s)?;
        Ok(Some(s))
    };

    // Parse optional sharedStrings.xml.
    let mut shared_strings: Vec<String> = Vec::new();
    if let Some(ss_xml) = read_xml("xl/sharedStrings.xml")? {
        for (_, body) in iter_elements(&ss_xml, "si") {
            let mut text = String::new();
            for (_, t_body) in iter_elements(body, "t") {
                text.push_str(&xml_unescape(t_body));
            }
            shared_strings.push(text);
        }
    }

    // Parse optional styles.xml (numFmts, fills, cellXfs).
    let mut custom_num_fmts: BTreeMap<u32, String> = BTreeMap::new();
    let mut fill_colors: Vec<Option<u32>> = Vec::new();
    let mut xfs: Vec<(u32, usize)> = Vec::new();
    if let Some(styles_xml) = read_xml("xl/styles.xml")? {
        for (attrs, _) in iter_elements(&styles_xml, "numFmt") {
            if let (Some(id_s), Some(code)) = (xml_attr(attrs, "numFmtId"), xml_attr(attrs, "formatCode")) {
                if let Ok(id) = id_s.parse::<u32>() {
                    custom_num_fmts.insert(id, xml_unescape(code));
                }
            }
        }
        for (_, fill_body) in iter_elements(&styles_xml, "fill") {
            let color = iter_elements(fill_body, "fgColor")
                .into_iter()
                .find_map(|(attrs, _)| xml_attr(attrs, "rgb").and_then(parse_argb_or_rgb));
            fill_colors.push(color);
        }
        if let Some(cell_xfs_body) = extract_tag_content(&styles_xml, "cellXfs") {
            for (attrs, _) in iter_elements(cell_xfs_body, "xf") {
                let nf_id = xml_attr(attrs, "numFmtId")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let fl_id = xml_attr(attrs, "fillId")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                xfs.push((nf_id, fl_id));
            }
        }
    }

    let wb_xml = read_xml("xl/workbook.xml")?
        .ok_or_else(|| OoxmlError::InvalidFormat("missing xl/workbook.xml".into()))?;
    // The number in the file name says nothing about the order: only this list knows which file a sheet is in.
    let rels_xml = read_xml("xl/_rels/workbook.xml.rels")?.unwrap_or_default();
    let targets: BTreeMap<&str, &str> = iter_elements(&rels_xml, "Relationship")
        .into_iter()
        .filter_map(|(attrs, _)| Some((xml_attr(attrs, "Id")?, xml_attr(attrs, "Target")?)))
        .collect();
    let mut sheet_files = Vec::new();
    for (attrs, _) in iter_elements(&wb_xml, "sheet") {
        let number = sheet_files.len() + 1;
        let name = xml_attr(attrs, "name").map(xml_unescape).unwrap_or_else(|| format!("Sheet{number}"));
        let path = match xml_attr(attrs, "r:id").and_then(|id| targets.get(id)) {
            Some(target) => target.strip_prefix('/').map_or_else(|| format!("xl/{target}"), str::to_string),
            None => format!("xl/worksheets/sheet{number}.xml"),
        };
        sheet_files.push((name, path));
    }
    let names = iter_elements(&wb_xml, "definedName")
        .into_iter()
        .filter_map(|(attrs, cells)| Some((xml_unescape(xml_attr(attrs, "name")?), xml_unescape(cells))))
        // Excel keeps print areas and filters as names, too.
        .filter(|(name, _)| !name.starts_with("_xlnm."))
        .collect();

    let mut sheets = Vec::new();
    for (name, path) in sheet_files {
        let Some(sheet_xml) = read_xml(&path)? else {
            continue;
        };
        let mut sheet = XlsxSheet::new(name);
        for (c_attrs, c_body) in iter_elements(&sheet_xml, "c") {
            let Some(ref_a1) = xml_attr(c_attrs, "r") else {
                continue;
            };
            let Some((row, col)) = a1_to_col_row(ref_a1) else {
                continue;
            };
            let t = xml_attr(c_attrs, "t").unwrap_or("n");
            let s_idx = xml_attr(c_attrs, "s").and_then(|s| s.parse::<usize>().ok());
            let (num_fmt, fill_rgb) = if let Some(si) = s_idx.and_then(|i| xfs.get(i)) {
                let nf = custom_num_fmts
                    .get(&si.0)
                    .cloned()
                    .or_else(|| (si.0 != 0).then(|| builtin_num_fmt(si.0).map(str::to_string)).flatten());
                let fl = fill_colors.get(si.1).copied().flatten();
                (nf, fl)
            } else {
                (None, None)
            };

            let formula = extract_tag_content(c_body, "f").map(|f| {
                let un = xml_unescape(f);
                if un.starts_with('=') {
                    un
                } else {
                    format!("={un}")
                }
            });
            let v_raw = extract_tag_content(c_body, "v").map(xml_unescape);

            let value = match t {
                "inlineStr" => {
                    let text = extract_tag_content(c_body, "is")
                        .map(|is_body| {
                            iter_elements(is_body, "t")
                                .into_iter()
                                .map(|(_, tb)| xml_unescape(tb))
                                .collect::<String>()
                        })
                        .unwrap_or_default();
                    XlsxValue::String(text)
                }
                "s" => {
                    let idx_s = v_raw.as_deref().and_then(|s| s.parse::<usize>().ok());
                    let text = idx_s
                        .and_then(|i| shared_strings.get(i).cloned())
                        .unwrap_or_default();
                    XlsxValue::String(text)
                }
                "str" => XlsxValue::String(v_raw.unwrap_or_default()),
                "b" => XlsxValue::Bool(v_raw.as_deref() == Some("1")),
                "e" => XlsxValue::Error(v_raw.unwrap_or_else(|| "#ERR!".into())),
                _ => {
                    if let Some(num) = v_raw.as_deref().and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite()) {
                        if num_fmt.as_deref().is_some_and(is_date_num_fmt) {
                            XlsxValue::DateSerial(num)
                        } else {
                            XlsxValue::Number(num)
                        }
                    } else {
                        XlsxValue::Empty
                    }
                }
            };

            sheet.set(
                row,
                col,
                XlsxCell {
                    value,
                    formula,
                    num_fmt,
                    fill_rgb,
                },
            );
        }
        sheets.push(sheet);
    }

    Ok(XlsxWorkbook { sheets, names })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a1_coordinates_round_trip() {
        assert_eq!(col_row_to_a1(0, 0), "A1");
        assert_eq!(col_row_to_a1(3, 25), "Z4");
        assert_eq!(col_row_to_a1(1, 26), "AA2");
        assert_eq!(a1_to_col_row("A1"), Some((0, 0)));
        assert_eq!(a1_to_col_row("$Z$4"), Some((3, 25)));
        assert_eq!(a1_to_col_row("AA2"), Some((1, 26)));
        assert_eq!(a1_to_col_row("bad"), None);
        assert_eq!(a1_to_col_row("XFD1048576"), Some((1_048_575, 16_383)), "the last cell of Excel");
        assert_eq!(a1_to_col_row("A1048577"), None);
        assert_eq!(a1_to_col_row("XFE1"), None);
    }

    #[test]
    fn a_text_full_of_ampersands_is_read_quickly() {
        let text = "&".repeat(800_000);
        let start = std::time::Instant::now();
        assert_eq!(xml_unescape(&text).len(), 800_000);
        assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
        assert_eq!(xml_unescape("a &amp; b &#x1F600; &unknown; &"), "a & b \u{1F600} &unknown; &");
    }

    #[test]
    fn xlsx_round_trips_strings_numbers_dates_formulas_formats_and_fills() {
        let mut sheet = XlsxSheet::new("Data");
        let mut hdr = XlsxCell::string("Category");
        hdr.fill_rgb = Some(0x1B365D);
        sheet.set(0, 0, hdr);
        sheet.set(0, 1, XlsxCell::string("Q1"));
        sheet.set(0, 2, XlsxCell::string("Date"));

        let mut num = XlsxCell::number(42.5);
        num.num_fmt = Some("$#,##0.0".into());
        num.fill_rgb = Some(0xE2E8F0);
        sheet.set(1, 0, XlsxCell::string("North & South <EU>"));
        sheet.set(1, 1, num);
        sheet.set(1, 2, XlsxCell::date_serial(45658.0));

        let mut f_cell = XlsxCell::formula("=SUM(B2:B2)", XlsxValue::Number(42.5));
        f_cell.num_fmt = Some("0.0".into());
        sheet.set(2, 1, f_cell);
        sheet.set(2, 0, XlsxCell { value: XlsxValue::Bool(true), formula: None, num_fmt: None, fill_rgb: None });

        let wb = XlsxWorkbook::single_sheet(sheet);
        let bytes = write_xlsx(&wb).unwrap();
        let decoded = read_xlsx(&bytes).unwrap();
        assert_eq!(decoded, wb);
    }

    #[test]
    fn multi_sheet_xlsx_round_trips_formulas_and_numbers() {
        let mut s1 = XlsxSheet::new("chart_1");
        s1.set(0, 0, XlsxCell::string("Region"));
        s1.set(0, 1, XlsxCell::string("FY26"));
        s1.set(1, 0, XlsxCell::string("US"));
        s1.set(1, 1, XlsxCell::number(45.2));
        s1.set(2, 0, XlsxCell::string("Total"));
        s1.set(2, 1, XlsxCell::formula("=SUM(B2:B2)", XlsxValue::Number(45.2)));

        let mut s2 = XlsxSheet::new("chart_2");
        s2.set(0, 0, XlsxCell::string("Share"));
        s2.set(0, 1, XlsxCell::string("Q1"));
        s2.set(1, 0, XlsxCell::string("A"));
        s2.set(1, 1, XlsxCell::number(33.3));
        s2.set(2, 0, XlsxCell::string("B"));
        s2.set(2, 1, XlsxCell::number(33.3));
        s2.set(3, 0, XlsxCell::string("C"));
        s2.set(3, 1, XlsxCell::number(33.3));

        let mut wb = XlsxWorkbook::single_sheet(s1);
        wb.upsert_sheet(s2.clone());
        let bytes = write_xlsx(&wb).unwrap();
        let decoded = read_xlsx(&bytes).unwrap();
        assert_eq!(decoded.sheets.len(), 2);
        assert_eq!(decoded.sheet_by_name("chart_2"), Some(&s2));
        assert_eq!(decoded, wb);
    }

    /// The workbook with one of its parts written anew.
    fn with_part(bytes: &[u8], name: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (part, data) in safe_read_zip_entries(bytes).unwrap() {
            zip.start_file(&part, SimpleFileOptions::default()).unwrap();
            let data = if part == name { edit(std::str::from_utf8(&data).unwrap()).into_bytes() } else { data };
            zip.write_all(&data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn sheets_are_found_after_they_were_reordered_in_excel() {
        let mut wb = XlsxWorkbook { sheets: ["first", "second"].map(XlsxSheet::new).into(), names: Vec::new() };
        wb.sheets[0].set(0, 0, XlsxCell::number(1.0));
        wb.sheets[1].set(0, 0, XlsxCell::number(2.0));
        let bytes = with_part(&write_xlsx(&wb).unwrap(), "xl/_rels/workbook.xml.rels", |xml| {
            xml.replace("sheet1.xml", "sheet9.xml").replace("sheet2.xml", "sheet1.xml").replace("worksheets/sheet9.xml", "/xl/worksheets/sheet2.xml")
        });
        let read = read_xlsx(&bytes).unwrap();
        let first = |name| read.sheet_by_name(name).and_then(|s| s.get(0, 0)).map(|c| c.value.clone());
        assert_eq!([first("first"), first("second")], [Some(XlsxValue::Number(2.0)), Some(XlsxValue::Number(1.0))]);
    }

    #[test]
    fn named_ranges_and_the_date_formats_excel_picks_itself_are_read() {
        let mut wb = XlsxWorkbook { sheets: vec![XlsxSheet::new("A & B")], names: Vec::new() };
        wb.sheets[0].set(0, 0, XlsxCell { num_fmt: Some("x".into()), ..XlsxCell::number(46113.0) });
        let names = "<definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">'A &amp; B'!$A$1</definedName>\
            <definedName name=\"Sales\">'A &amp; B'!$A$1:$C$4</definedName></definedNames></workbook>";
        let bytes = with_part(&write_xlsx(&wb).unwrap(), "xl/workbook.xml", |xml| xml.replace("</workbook>", names));
        // 17 is what Excel gives to a cell in which Apr-26 was typed. The file has no text for it.
        let bytes = with_part(&bytes, "xl/styles.xml", |xml| xml.replace("numFmtId=\"164\" fontId", "numFmtId=\"17\" fontId"));
        let read = read_xlsx(&bytes).unwrap();
        assert_eq!(read.names, [("Sales".to_string(), "'A & B'!$A$1:$C$4".to_string())]);
        let cell = read.sheets[0].get(0, 0).unwrap();
        assert_eq!((&cell.value, cell.num_fmt.as_deref()), (&XlsxValue::DateSerial(46113.0), Some("mmm-yy")));
    }

    #[test]
    fn xxe_payload_is_rejected() {
        let evil = r#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><workbook/>"#;
        assert!(matches!(guard_xml_no_xxe(evil), Err(OoxmlError::SecurityGuard(_))));
    }

    #[test]
    fn zip_bomb_ratio_guard_rejects_highly_compressible_entry() {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut out);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("bomb.xml", opts).unwrap();
            let zeros = vec![0u8; 256 * 1024];
            zip.write_all(&zeros).unwrap();
            zip.finish().unwrap();
        }
        let err = safe_read_zip_entries(&out.into_inner()).unwrap_err();
        assert!(matches!(err, OoxmlError::SecurityGuard(_)));
    }

    #[test]
    fn non_finite_numbers_write_as_excel_error_and_ignore_on_read() {
        let mut sheet = XlsxSheet::new("Sheet1");
        sheet.set(0, 0, XlsxCell::number(f64::INFINITY));
        sheet.set(0, 1, XlsxCell::number(f64::NAN));
        sheet.set(0, 2, XlsxCell::number(42.0));
        let bytes = write_xlsx(&XlsxWorkbook::single_sheet(sheet)).unwrap();
        let entries = safe_read_zip_entries(&bytes).unwrap();
        let xml = std::str::from_utf8(&entries["xl/worksheets/sheet1.xml"]).unwrap();
        assert!(!xml.contains("<v>inf</v>") && !xml.contains("<v>NaN</v>"), "{xml}");
        let read = read_xlsx(&bytes).unwrap();
        assert_eq!(read.sheets[0].get(0, 0).map(|c| &c.value), Some(&XlsxValue::Error("#NUM!".into())));
        assert_eq!(read.sheets[0].get(0, 1).map(|c| &c.value), Some(&XlsxValue::Error("#NUM!".into())));
        assert_eq!(read.sheets[0].get(0, 2).map(|c| &c.value), Some(&XlsxValue::Number(42.0)));

        let poisoned = with_part(&bytes, "xl/worksheets/sheet1.xml", |xml| xml.replace("<v>42</v>", "<v>inf</v>"));
        let read_poisoned = read_xlsx(&poisoned).unwrap();
        assert_eq!(read_poisoned.sheets[0].get(0, 2).map(|c| &c.value), Some(&XlsxValue::Empty));
    }
}
