//! Between Excel and PowerPoint: a folder in what the Office apps share. Excel posts what a button
//! asks for, PowerPoint takes it. Whatever lies there is checked like a file from outside.

use crate::write_log_line;
use cc_ooxml::xlsx::{XlsxCell, XlsxSheet, XlsxValue, XlsxWorkbook};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_CELLS: usize = 20_000;
/// Letters in a cell, a name or the address of cells.
pub(crate) const MAX_TEXT: usize = 1_000;
/// Excel waits a few seconds. What still lies there after this was left behind.
const STALE: Duration = Duration::from_secs(60);

/// Which button was clicked in Excel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Create,
    Update,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    version: u32,
    pub kind: Kind,
    /// The selected cells, or the name that stands for exactly them.
    pub cells: String,
    pub book: Book,
}

/// What Excel has of a workbook, saved or not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    /// As Excel names the file.
    pub path: String,
    pub sheets: Vec<Sheet>,
    /// The named ranges, each with its cells.
    pub names: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sheet {
    pub name: String,
    /// The block that was sent of a sheet that did not fit, as `'My sheet'!B3:E7`.
    pub part: Option<String>,
    /// Row and column counted from 0, the value and the number format.
    pub cells: Vec<(u32, u32, XlsxValue, Option<String>)>,
}

/// A workbook that Excel has open.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Live {
    version: u32,
    pid: u32,
    book: Book,
}

impl Request {
    pub fn new(kind: Kind, cells: String, book: Book) -> Self {
        Self { version: VERSION, kind, cells, book }
    }

    fn check(&self) -> Result<(), &'static str> {
        if self.version != VERSION {
            return Err("another version");
        }
        if !is_short(&self.cells) {
            return Err("too long");
        }
        self.book.check()
    }
}

fn is_short(text: &str) -> bool {
    text.chars().count() <= MAX_TEXT
}

impl Book {
    pub fn check(&self) -> Result<(), &'static str> {
        let extension = Path::new(&self.path).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let is_path = self.path.starts_with('/') || self.path.starts_with("https://");
        if !is_path || self.path.len() > 4096 || !["xlsx", "xlsm", "ods"].contains(&extension.as_str()) {
            return Err("not a workbook");
        }
        if self.sheets.iter().map(|sheet| sheet.cells.len()).sum::<usize>() > MAX_CELLS || self.sheets.len() > 64 || self.names.len() > MAX_TEXT {
            return Err("too many cells");
        }
        let is_cell = |(row, col, value, num_fmt): &(u32, u32, XlsxValue, Option<String>)| {
            let text = match value {
                XlsxValue::String(text) | XlsxValue::Error(text) => text,
                _ => "",
            };
            // A sheet of Excel ends at XFD1048576.
            *row < 1_048_576 && *col < 16_384 && is_short(text) && num_fmt.as_deref().is_none_or(is_short)
        };
        let are_cells = self.sheets.iter().all(|sheet| is_short(&sheet.name) && sheet.part.as_deref().is_none_or(is_short) && sheet.cells.iter().all(is_cell));
        if !are_cells || !self.names.iter().all(|(name, cells)| is_short(name) && is_short(cells)) {
            return Err("not cells");
        }
        Ok(())
    }

    /// The workbook of the file, with the sheets and names as Excel has them.
    pub fn overlay(&self, file: Option<XlsxWorkbook>) -> XlsxWorkbook {
        let mut book = self.workbook();
        let is_open = |name: &str| self.sheets.iter().any(|sheet| sheet.name.to_lowercase() == name.to_lowercase());
        book.sheets.extend(file.into_iter().flat_map(|file| file.sheets).filter(|sheet| !is_open(&sheet.name)));
        book
    }

    pub fn workbook(&self) -> XlsxWorkbook {
        let sheet = |sheet: &Sheet| {
            let mut out = XlsxSheet::new(&sheet.name);
            for (row, col, value, num_fmt) in &sheet.cells {
                out.set(*row as usize, *col as usize, XlsxCell { value: value.clone(), num_fmt: num_fmt.clone(), ..XlsxCell::empty() });
            }
            out
        };
        XlsxWorkbook { sheets: self.sheets.iter().map(sheet).collect(), names: self.names.clone() }
    }
}

pub(crate) fn folder() -> Option<PathBuf> {
    // A test must not take what a running Excel posts.
    if cfg!(test) {
        return None;
    }
    Some(crate::our_folder()?.join("mailbox"))
}

/// Under its name only when it is whole.
fn write_whole(file: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    let draft = file.with_extension("draft");
    let folder = file.parent().unwrap_or(file);
    let written = fs::create_dir_all(folder).and_then(|_| fs::write(&draft, bytes)).and_then(|_| fs::rename(&draft, file));
    written.map_err(|_| "cannot be written")
}

fn to_bytes(message: &impl Serialize) -> Result<Vec<u8>, &'static str> {
    let bytes = serde_json::to_vec(message).map_err(|_| "not cells")?;
    if bytes.len() as u64 > MAX_BYTES { Err("too big") } else { Ok(bytes) }
}

/// The content of a plain file of a sensible size, and when it was written.
fn bytes_of(file: &Path) -> Result<(Vec<u8>, SystemTime), &'static str> {
    let about = fs::symlink_metadata(file).map_err(|_| "gone")?;
    if !about.is_file() {
        return Err("not a file");
    }
    if about.len() > MAX_BYTES {
        return Err("too big");
    }
    let mut bytes = Vec::new();
    fs::File::open(file).and_then(|open| open.take(MAX_BYTES).read_to_end(&mut bytes)).map_err(|_| "cannot be read")?;
    Ok((bytes, about.modified().map_err(|_| "cannot be read")?))
}

pub(crate) fn post(folder: &Path, request: &Request) -> Result<PathBuf, &'static str> {
    request.check()?;
    let bytes = to_bytes(request)?;
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let file = folder.join(format!("request-{millis:015}-{}.json", std::process::id()));
    write_whole(&file, &bytes).map(|_| file)
}

fn read(file: &Path) -> Result<Request, &'static str> {
    let (bytes, written) = bytes_of(file)?;
    if written.elapsed().is_ok_and(|age| age > STALE) {
        return Err("too old");
    }
    let request: Request = serde_json::from_slice(&bytes).map_err(|_| "damaged")?;
    request.check().map(|_| request)
}

/// One file, however its name is written: an accent can be one letter or two.
pub(crate) fn is_same_file(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |path| fs::metadata(path).ok().map(|file| (file.dev(), file.ino()));
    // The disk is only asked where there can be two spellings: it may be a network drive.
    a == b || (!(a.is_ascii() && b.is_ascii()) && id(a).is_some_and(|a| id(b) == Some(a)))
}

fn live_file(folder: &Path, path: &str) -> PathBuf {
    let mut hash = DefaultHasher::new();
    path.hash(&mut hash);
    folder.join("live").join(format!("{:016x}.json", hash.finish()))
}

/// Puts what Excel has open where PowerPoint looks. Written only when it differs, so that its time says when it did.
pub(crate) fn publish(folder: &Path, book: &Book) -> Result<(), &'static str> {
    book.check()?;
    let bytes = to_bytes(&Live { version: VERSION, pid: std::process::id(), book: book.clone() })?;
    let file = live_file(folder, &book.path);
    if bytes_of(&file).is_ok_and(|(now, _)| now == bytes) {
        return Ok(());
    }
    write_whole(&file, &bytes)
}

pub(crate) fn unpublish(folder: &Path, path: &str) {
    let _ = fs::remove_file(live_file(folder, path));
}

/// Every open workbook that is there, with its file. What is damaged or left by an Excel that is gone is removed.
fn open_books(folder: &Path) -> impl Iterator<Item = (PathBuf, Live, u64, SystemTime)> {
    let files = fs::read_dir(folder.join("live")).into_iter().flatten().flatten().map(|entry| entry.path());
    files.filter(|file| file.extension().is_some_and(|extension| extension == "json")).filter_map(|file| {
        let read = bytes_of(&file).ok().and_then(|(bytes, written)| {
            let live: Live = serde_json::from_slice(&bytes).ok()?;
            let runs = i32::try_from(live.pid).is_ok_and(|pid| pid > 0 && crate::is_running(pid));
            (live.version == VERSION && runs && live.book.check().is_ok()).then_some((live, bytes.len() as u64, written))
        });
        match read {
            Some((live, size, written)) => Some((file, live, size, written)),
            None => {
                let _ = fs::remove_file(file);
                None
            }
        }
    })
}

/// What the Excel that runs has open of the workbook at `path`, with its size and when it last changed.
pub(crate) fn live(folder: &Path, path: &str) -> Option<((u64, SystemTime), Book)> {
    open_books(folder).find(|(_, live, ..)| is_same_file(&live.book.path, path)).map(|(_, live, size, written)| ((size, written), live.book))
}

pub(crate) fn open_in_excel(path: &str) -> Option<((u64, SystemTime), Book)> {
    live(&folder()?, path)
}

/// Excel closes: what this one published goes with it.
pub(crate) fn unpublish_all(folder: &Path) {
    for (file, ..) in open_books(folder).filter(|(_, live, ..)| live.pid == std::process::id()) {
        let _ = fs::remove_file(file);
    }
}

/// The oldest waiting request. What is damaged, old or not a plain file is removed on the way.
pub(crate) fn take(folder: &Path) -> Option<Request> {
    let is_ours = |entry: &fs::DirEntry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with("request-") && name.ends_with(".json") && entry.file_type().is_ok_and(|kind| !kind.is_dir())
    };
    let mut waiting: Vec<PathBuf> = fs::read_dir(folder).ok()?.flatten().filter(is_ours).map(|entry| entry.path()).collect();
    waiting.sort();
    waiting.into_iter().find_map(|file| {
        let request = read(&file);
        // Gone first, so that nothing is ever done twice. Excel takes back what takes too long.
        fs::remove_file(&file).ok()?;
        request.map_err(|why| write_log_line(&format!("event=excel_request ok=false reason=\"{why}\""))).ok()
    })
}

/// Waits until PowerPoint has taken the request. When it does not, the request is taken back.
pub(crate) fn wait_taken(file: &Path, patience: Duration) -> bool {
    let start = Instant::now();
    while file.exists() && start.elapsed() < patience {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Taking it back fails when it is gone already.
    fs::remove_file(file).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_datasheet::link::pick;

    /// An empty folder of its own for one test.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("cc-mailbox-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn request() -> Request {
        let text = |row, col, text: &str| (row, col, XlsxValue::String(text.into()), None);
        let cells = vec![text(0, 1, "FY25"), text(1, 0, "Direct"), (1, 1, XlsxValue::Number(0.455), Some("0.0%".into()))];
        let names = vec![("Sales".into(), "Data!$A$1:$B$2".into())];
        let book = Book { path: "/Users/ana/budget.xlsx".into(), sheets: vec![Sheet { name: "Data".into(), part: None, cells }], names };
        Request::new(Kind::Create, "Sales".into(), book)
    }

    #[test]
    fn what_excel_posts_powerpoint_takes_once_and_reads_as_a_workbook() {
        let at = folder("once");
        let file = post(&at, &request()).unwrap();
        assert_eq!(take(&at), Some(request()));
        assert!(!file.exists());
        assert_eq!(take(&at), None);
        let found = pick(&request().book.workbook(), "/Users/ana/budget.xlsx", "Sales", false).unwrap();
        assert_eq!(found.rows, [["", "FY25"], ["Direct", "45.5%"]]);
    }

    #[test]
    fn a_damaged_old_or_odd_message_is_thrown_away() {
        let at = folder("damaged");
        let good = serde_json::to_string(&request()).unwrap();
        let bad = [
            String::new(),
            "{".into(),
            "not json".into(),
            good.replace("\"version\":1", "\"version\":2"),
            good.replace("\"version\":1", "\"version\":1,\"run\":\"rm\""),
            good.replace("/Users/ana/budget.xlsx", "budget.xlsx"),
            good.replace("budget.xlsx", "budget.sh"),
            good.replace("[1,1,", "[1,16384,"),
            good.replace("Direct", &"x".repeat(1_001)),
            good.replace("\"Sales\",\"book\"", &format!("\"{}\",\"book\"", "A".repeat(1_001))),
            " ".repeat(MAX_BYTES as usize) + &good,
        ];
        for (i, text) in bad.iter().enumerate() {
            assert_ne!(*text, good, "{i} is not another message");
            let file = at.join(format!("request-{i:015}-1.json"));
            fs::write(&file, text).unwrap();
            assert_eq!(take(&at), None, "{i}");
            assert!(!file.exists(), "{i}");
        }
        let old = at.join("request-1-1.json");
        fs::write(&old, &good).unwrap();
        fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - 2 * STALE).unwrap();
        assert_eq!(take(&at), None, "nobody waits for it any more");
        assert!(!old.exists());
    }

    #[test]
    fn only_plain_files_of_ours_are_read() {
        let at = folder("plain");
        let elsewhere = at.join("elsewhere.json");
        fs::write(&elsewhere, serde_json::to_vec(&request()).unwrap()).unwrap();
        std::os::unix::fs::symlink(&elsewhere, at.join("request-1-1.json")).unwrap();
        fs::create_dir(at.join("request-2-1.json")).unwrap();
        fs::write(at.join("request-3-1.draft"), "half").unwrap();
        assert_eq!(take(&at), None);
        assert!(elsewhere.exists() && at.join("request-3-1.draft").exists());
    }

    #[test]
    fn excel_learns_whether_powerpoint_came() {
        let at = folder("came");
        let file = post(&at, &request()).unwrap();
        assert!(!wait_taken(&file, Duration::ZERO), "nobody came");
        assert!(!file.exists(), "and then nothing happens later either");
        let file = post(&at, &request()).unwrap();
        take(&at);
        assert!(wait_taken(&file, Duration::ZERO));
    }

    #[test]
    fn powerpoint_reads_what_excel_has_open_until_excel_takes_it_back() {
        let at = folder("live");
        let book = request().book;
        publish(&at, &book).unwrap();
        let (stamp, read) = live(&at, &book.path).unwrap();
        assert_eq!(read, book);
        std::thread::sleep(Duration::from_millis(20));
        publish(&at, &book).unwrap();
        assert_eq!(live(&at, &book.path).unwrap().0, stamp, "the same again is not a change");
        assert_eq!(live(&at, "/Users/ana/other.xlsx"), None);
        unpublish(&at, &book.path);
        assert_eq!(live(&at, &book.path), None);
        publish(&at, &book).unwrap();
        unpublish_all(&at);
        assert_eq!(live(&at, &book.path), None);
    }

    #[test]
    fn what_a_dead_excel_left_behind_is_removed() {
        let at = folder("dead");
        let dir = at.join("live");
        fs::create_dir_all(&dir).unwrap();
        let book = request().book;
        let dead = Live { version: VERSION, pid: 99_999_999, book: book.clone() };
        fs::write(dir.join("1.json"), serde_json::to_vec(&dead).unwrap()).unwrap();
        fs::write(dir.join("2.json"), "{").unwrap();
        assert_eq!(live(&at, &book.path), None);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn excel_has_the_newer_sheets_and_the_file_the_others() {
        let mut saved = request().book.workbook();
        saved.sheets[0].set(5, 5, XlsxCell::number(1.0));
        saved.sheets.push(XlsxSheet::new("Costs"));
        let mut open = request().book;
        open.sheets[0].name = "DATA".into();
        let now = open.overlay(Some(saved));
        let sheets: Vec<(&str, usize)> = now.sheets.iter().map(|sheet| (sheet.name.as_str(), sheet.cells.len())).collect();
        assert_eq!(sheets, [("DATA", 3), ("Costs", 0)]);
        assert_eq!(open.overlay(None), open.workbook());
    }

    #[test]
    fn a_name_with_accents_is_one_file_in_both_spellings() {
        let at = folder("accents");
        let (one, two) = (at.join("Año.xlsx"), at.join("An\u{303}o.xlsx"));
        fs::write(&one, "x").unwrap();
        let [one, two] = [one, two].map(|path| path.to_string_lossy().into_owned());
        assert!(is_same_file(&one, &two) && !is_same_file(&one, "/nowhere/Año.xlsx"));
    }

    #[test]
    fn more_cells_than_a_message_can_carry_are_not_posted() {
        let mut big = request();
        big.book.sheets[0].cells = (0..=MAX_CELLS as u32).map(|row| (row, 0, XlsxValue::Number(1.0), None)).collect();
        assert!(post(&folder("big"), &big).is_err());
    }
}
