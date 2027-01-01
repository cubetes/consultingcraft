//! Files from strangers (M19): thousands of damaged copies of our test files go through every reader. None may crash
//! it, run without end or take a lot of memory. The seed is fixed: a failure names its case, and that case comes back.
//!
//! What it cannot see: PowerPoint itself, which reads a deck before we do, and what the overlay draws.

use crate::chart_host::{is_too_big, sheet_in};
use crate::own_themes::{deck_themes, read_theme};
use crate::sources::chart_sheet;
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, SequenceChartKind, SequenceChartModel};
use cc_charts::style::Look;
use cc_core::agenda::{self, Chapter};
use cc_core::ooxml::{sanitize_pptx_bytes, subset_pptx_bytes, SanitizeOptions};
use cc_core::smartgrid::{self, Cell, Live};
use cc_datasheet::link::{look, pick, ExcelLink};
use cc_datasheet::{parse_csv, Datasheet};
use cc_ooxml::cfb::{build_cfb_v3, read_cfb_streams, CfbNode};
use cc_ooxml::persistence::{
    decode_payload_chunks, encode_payload_chunks, PresentationSettings, RectPtBaseline, SlideContainerMeta, SlideContainerPackage,
    SlideModel, TrackedObject, FORMAT_VERSION,
};
use cc_ooxml::reconcile::reconcile_slide;
use cc_ooxml::xlsx::{read_xlsx, safe_read_zip_entries, XlsxCell, XlsxValue};
use serde_json::{json, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell as Held;
use std::io::{Cursor, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::LazyLock;
use std::time::Duration;

/// Per reader; the long run takes fifty times as many.
const CASES: usize = 1500;
const SEED: u64 = 0x2026_1219;
const MOST_MEMORY: isize = 256 << 20;
/// A case takes milliseconds. Far more, so a busy Mac does not fail it.
const MOST_TIME: Duration = Duration::from_secs(30);

// Counts what the thread of a case holds, to see a reader that takes much memory and gives it back.
thread_local!(static MEMORY: Held<(isize, isize)> = const { Held::new((0, 0)) });

struct Counting;

fn count(bytes: isize) {
    // Not there while a thread ends.
    let _ = MEMORY.try_with(|memory| {
        let (held, most) = memory.get();
        memory.set((held + bytes, most.max(held + bytes)));
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size as isize - layout.size() as isize);
        System.realloc(ptr, layout, size)
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

enum Heard {
    Starts(usize),
    Failed(String),
}

/// Runs the cases one after another on a thread with a stack as large as that of PowerPoint.
fn survive(reader: &'static str, cases: usize, case: impl Fn(&mut Rng) + Send + 'static) {
    let (send, receive) = channel();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            for i in 0..cases {
                let _ = send.send(Heard::Starts(i));
                let mut rng = Rng(SEED ^ (i as u64).wrapping_mul(0x1000_0001) ^ reader.len() as u64);
                MEMORY.set((0, 0));
                let done = catch_unwind(AssertUnwindSafe(|| case(&mut rng)));
                let most = MEMORY.get().1;
                if let Err(why) = done {
                    let why = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(ToString::to_string));
                    let _ = send.send(Heard::Failed(format!("case {i}: {}", why.unwrap_or_default())));
                } else if most > MOST_MEMORY {
                    let _ = send.send(Heard::Failed(format!("case {i}: {} MB held", most >> 20)));
                }
            }
        })
        .unwrap();
    let (mut at, mut failed) = (0, Vec::new());
    loop {
        match receive.recv_timeout(MOST_TIME) {
            Ok(Heard::Starts(i)) => at = i,
            Ok(Heard::Failed(why)) => failed.push(why),
            Err(RecvTimeoutError::Timeout) => panic!("{reader}: case {at} does not end. Before it: {failed:#?}"),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(failed.is_empty(), "{reader}: {} of {cases} cases failed, the first of them: {:#?}", failed.len(), &failed[..failed.len().min(8)]);
}

/// Pieces that readers trip over.
const TOKENS: &[&str] = &[
    "<", ">", "\"", "/>", "</c>", "<c r=\"XFD1048576\"><v>1</v></c>", "<f>SUM(A1:XFD1048576)</f>", "<!DOCTYPE x>", "&#", "&#x110000;",
    "&amp;", "é€😀", "\u{feff}", "\0", "=", ",", ";", "\t", "\r\n", "{", "}", "[", "]", "\\", "<p:sp>", "</p:sp>", "<p:tag name=\"CC_SOURCE\" val=\"",
    "<Relationship Id=\"", "Target=\"../../../x\"", "9999-12-31", "0000-00-00", "<table><tr><td>", "A1:XFD1048576", "'", "!",
];

const NUMBERS: &[&str] = &[
    "0", "-1", "1", "255", "65536", "1048576", "16384", "2147483647", "2147483648", "4294967295", "4294967296", "9223372036854775807",
    "18446744073709551615", "99999999999999999999999999", "1e308", "-1e308", "1e-320", "0.0000001", "NaN", "inf",
];

/// A copy with a few things wrong: bits, cuts, repeats, strange pieces and huge numbers.
fn damage(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for _ in 0..1 + rng.below(4) {
        if out.is_empty() {
            out = rng.pick(TOKENS).as_bytes().to_vec();
            continue;
        }
        let at = rng.below(out.len());
        match rng.below(8) {
            0 => out[at] ^= 1 << rng.below(8),
            1 => out.truncate(at),
            2 => {
                let end = (at + 1 + rng.below(64)).min(out.len());
                out.drain(at..end);
            }
            3 => {
                let end = (at + 1 + rng.below(200)).min(out.len());
                // Now and then very often.
                let most = if rng.below(10) == 0 { 2000 } else { 8 };
                let piece = out[at..end].repeat(1 + rng.below(most));
                let to = rng.below(out.len());
                out.splice(to..to, piece);
            }
            4 => {
                out.splice(at..at, rng.pick(TOKENS).bytes());
            }
            5 => {
                let value: u32 = *rng.pick(&[0, 1, 0x7FFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFE, 1 << 20, 1 << 31, 1 << 16]);
                let end = (at + 4).min(out.len());
                out.splice(at..end, value.to_le_bytes());
            }
            // The next number in the text becomes a huge one.
            _ => {
                if let Some(start) = (at..out.len()).find(|i| out[*i].is_ascii_digit()) {
                    let end = (start..out.len()).find(|i| !out[*i].is_ascii_digit()).unwrap_or(out.len());
                    out.splice(start..end, rng.pick(NUMBERS).bytes());
                }
            }
        }
    }
    out
}

fn zip_of(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        // A name that stands twice is refused by the writer.
        if writer.start_file(name.as_str(), stored).is_ok() {
            writer.write_all(data).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

/// A zip with one of its files damaged, so the damage reaches the reader behind the zip. Sometimes the zip itself.
fn in_zip(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = safe_read_zip_entries(bytes).unwrap().into_iter().collect();
    let at = rng.below(parts.len());
    parts[at].1 = damage(rng, &parts[at].1);
    let zipped = zip_of(&parts);
    if rng.below(5) == 0 { damage(rng, &zipped) } else { zipped }
}

/// The same for JSON: values change, lists grow and lose things. Byte damage would mostly stop at the JSON reader.
fn damage_json(rng: &mut Rng, value: &mut Value) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            let key = map.keys().nth(rng.below(map.len())).unwrap().clone();
            if rng.below(12) == 0 {
                map.remove(&key);
            } else {
                damage_json(rng, &mut map[&key]);
            }
        }
        Value::Array(items) if !items.is_empty() && rng.below(4) > 0 => {
            let at = rng.below(items.len());
            damage_json(rng, &mut items[at]);
        }
        Value::Array(items) => {
            let copy = items.first().cloned().unwrap_or_else(|| json!(1));
            let many = *rng.pick(&[0, 2, 50, 3000]);
            // Long lists of long lists would fill the memory with the test itself, not with what a reader holds.
            *items = vec![copy.clone(); if copy.to_string().len() > 1000 { many.min(50) } else { many }];
        }
        _ => {
            *value = match rng.below(4) {
                0 => serde_json::from_str(rng.pick(NUMBERS)).unwrap_or(Value::Null),
                1 => Value::from(rng.pick(TOKENS).repeat(*rng.pick(&[1, 1, 1, 500]))),
                2 => rng.pick(&[json!(null), json!(true), json!([]), json!({}), json!(-7), json!(1e15), json!(""), json!("9999-12-31")]).clone(),
                _ => json!(rng.below(100_000)),
            };
        }
    }
}

fn damaged_json(rng: &mut Rng, value: &Value) -> Value {
    let mut value = value.clone();
    for _ in 0..1 + rng.below(3) {
        damage_json(rng, &mut value);
    }
    value
}

const WORKBOOKS: [&[u8]; 4] = [
    include_bytes!("../../cc-datasheet/tests/fixtures/start.xlsx"),
    include_bytes!("../../cc-datasheet/tests/fixtures/above.xlsx"),
    include_bytes!("../../cc-datasheet/tests/fixtures/inside.xlsx"),
    include_bytes!("../../cc-datasheet/tests/fixtures/deleted.xlsx"),
];

fn original_link() -> (ExcelLink, Datasheet) {
    let found = pick(&read_xlsx(WORKBOOKS[0]).unwrap(), "start.xlsx", "Revenue", false).unwrap();
    (found.link.clone(), Datasheet::from_rows("c", &found.rows))
}

/// A workbook somebody chose, read and shown in a chart the way the plugin does it.
fn workbooks(rng: &mut Rng) {
    let original = rng.pick(&WORKBOOKS);
    let bytes = if rng.below(4) == 0 { damage(rng, original) } else { in_zip(rng, original) };
    let Ok(book) = read_xlsx(&bytes) else { return };
    let (link, chart) = original_link();
    let text = *rng.pick(&["", "Revenue", "Notes", "Q1 '26 P&L", "A1:XFD1048576", "Data!B3", "'Q1 ''26 P&L'!B3:E7"]);
    let found = [pick(&book, "x.xlsx", text, rng.below(2) == 0), look(&book, &link, &chart)];
    for found in found.into_iter().flatten() {
        if let Ok(sheet) = chart_sheet("c", SequenceChartKind::StackedColumn, &found.rows) {
            extract_series_from_datasheet(&sheet);
        }
    }
}

const TABLES: &[&str] = &[
    "Segment,FY24,FY25,FY26E\r\nDirect,10,12,14\r\n\"Direct, online\",\"1,234\",(5.5%),$10M\r\nShop,7,8,=SUM(B2:B3)\r\n",
    "Segment;FY25;FY26\nDirect;1.234;1,234\nShop;1.234.567,8;-12,5 %\n\"A; B\";2;0,5\n",
    "Activity\tType\tStart\tEnd\nDesign\tBar\t2026-04-01\t2026-05-01\n\tDiamond\t2026-05-01\t\n",
    "<html><table><tr><th>Name</th><th>FY25</th></tr><tr><td>Direct &amp; online</td><td>1&#44;234</td></tr></table></html>",
    "\u{feff}a,b\n1,2\n",
];

fn tables(rng: &mut Rng) {
    let mut bytes = rng.pick(TABLES).as_bytes().to_vec();
    if rng.below(5) == 0 {
        // As a UTF-16 file of an older Excel.
        bytes = [0xFF, 0xFE].into_iter().chain(rng.pick(TABLES).encode_utf16().flat_map(u16::to_le_bytes)).collect();
    }
    let bytes = damage(rng, &bytes);
    if let Ok(rows) = parse_csv(&bytes) {
        if let Ok(mut sheet) = chart_sheet("c", SequenceChartKind::StackedColumn, &rows) {
            extract_series_from_datasheet(&sheet);
            sheet.to_xlsx_sheet();
        }
    }
    let mut sheet = Datasheet::new("c", 6, 4);
    let _ = sheet.paste_clipboard(rng.below(3), rng.below(3), &String::from_utf8_lossy(&bytes));
}

fn bounds() -> RectPtBaseline {
    RectPtBaseline { left: 40.0, top: 90.0, width: 640.0, height: 360.0 }
}

fn model_of(kind: SequenceChartKind) -> Value {
    let mut model = serde_json::to_value(SequenceChartModel::new("cc_chart_1", kind, bounds())).unwrap();
    model["decorations"] = json!([
        {"id": 1, "kind": "cagr", "from": 0, "to": 2, "series": null},
        {"id": 2, "kind": "difference", "from": 0, "to": 1, "series": 0, "unit": "pct", "curved": false},
        {"id": 3, "kind": "value_line", "value": 12.5, "label": "Target"},
        {"id": 4, "kind": "bracket", "from": 0, "to": 2, "text": ""},
        {"id": 5, "kind": "series_bracket", "from": 0, "to": 1, "text": "Both"},
        {"id": 6, "kind": "axis_break", "lo": 2.0, "hi": 8.0, "keep": 0.1, "style": "wavy"},
    ]);
    model["series_order"] = json!([1, 0]);
    model["series_colors"] = json!([1234, 5678]);
    model["manual_label_offsets"] = json!({"cc_chart_1_cat_0": [3.0, -4.0]});
    model["typed_labels"] = json!({"1": "Typed"});
    model["gantt"]["range"] = json!(["2026-01-01", "2026-12-31"]);
    model["scatter"]["split"] = json!([1.0, 2.0]);
    model["pie"]["pulled_out"] = json!({"0": 0.2});
    model["label_pt"] = json!(11.0);
    model["highlight"] = json!({"series": 0});
    model
}

/// Every chart of a slide that was read, drawn as after a click on it.
fn open_charts(package: &SlideContainerPackage) {
    for object in &package.model.objects {
        let config = object.chart_config.clone();
        let Some(model) = config.and_then(|config| serde_json::from_value::<SequenceChartModel>(config).ok()) else { continue };
        let Ok(sheet) = sheet_in(package, object) else { continue };
        compile_sequence_chart(&model, &extract_series_from_datasheet(&sheet), None);
    }
}

const KINDS: [SequenceChartKind; 16] = [
    SequenceChartKind::StackedColumn,
    SequenceChartKind::StackedBar,
    SequenceChartKind::Stacked100Column,
    SequenceChartKind::Stacked100Bar,
    SequenceChartKind::ClusteredColumn,
    SequenceChartKind::ClusteredBar,
    SequenceChartKind::Line,
    SequenceChartKind::Combo,
    SequenceChartKind::Area,
    SequenceChartKind::Waterfall,
    SequenceChartKind::Mekko,
    SequenceChartKind::Pie,
    SequenceChartKind::Doughnut,
    SequenceChartKind::Scatter,
    SequenceChartKind::Bubble,
    SequenceChartKind::Map,
];

/// The data of a chart as a deck keeps it: its settings and its sheet, both damaged.
fn charts(rng: &mut Rng) {
    let kind = if rng.below(6) == 0 { SequenceChartKind::Gantt } else { *rng.pick(&KINDS) };
    let config = if rng.below(3) == 0 { model_of(kind) } else { damaged_json(rng, &model_of(kind)) };
    let Ok(model) = serde_json::from_value::<SequenceChartModel>(config) else { return };
    let mut sheet = starter_datasheet("cc_chart_1", kind).to_xlsx_sheet();
    for _ in 0..rng.below(8) {
        let (rows, cols) = sheet.dimensions();
        let far = rng.below(10) == 0;
        let at = if far { (rng.below(600), rng.below(120)) } else { (rng.below(rows + 2), rng.below(cols + 2)) };
        let cell = match rng.below(5) {
            0 => XlsxCell::number(rng.pick(NUMBERS).parse().unwrap_or(f64::NAN)),
            1 => XlsxCell::string(rng.pick(TOKENS).repeat(*rng.pick(&[1, 1, 300]))),
            2 => XlsxCell::formula(*rng.pick(&["=SUM(A1:XFD1048576)", "=A1", "=1/0", "=TCROUND(B2:B9,99)", "=((((((((", "=2^9999"]), XlsxValue::Empty),
            3 => XlsxCell::string(*rng.pick(&["1900-01-01", "9999-12-31", "0001-01-01", "-0001-01-01", "2958465", "e", "=", "Total"])),
            _ => XlsxCell::empty(),
        };
        sheet.set(at.0, at.1, cell);
    }
    if is_too_big(&sheet) {
        return;
    }
    let data = Datasheet::from_xlsx_sheet(&sheet);
    compile_sequence_chart(&model, &extract_series_from_datasheet(&data), (rng.below(2) == 0).then(bounds));
}

/// A chart container as it stands in a deck.
static STORED: LazyLock<SlideContainerPackage> = LazyLock::new(|| {
    let mut datasheet = read_xlsx(WORKBOOKS[0]).unwrap();
    datasheet.sheets[0].name = "cc_chart_1".into();
    let chart = TrackedObject {
        element_id: "cc_chart_1".into(),
        kind: "sequence_chart".into(),
        title: "Revenue".into(),
        sheet_name: Some("cc_chart_1".into()),
        chart_config: Some(model_of(SequenceChartKind::StackedColumn)),
        linked_shapes: Vec::new(),
        shape_ids: Vec::new(),
    };
    SlideContainerPackage {
        model: SlideModel { format_version: FORMAT_VERSION, container_id: "slide_1".into(), objects: vec![chart] },
        datasheet,
        meta: SlideContainerMeta::default(),
    }
});

fn read_stored(bytes: &[u8]) {
    let _ = read_cfb_streams(bytes);
    let Ok(package) = SlideContainerPackage::decode_auto(bytes) else { return };
    open_charts(&package);
    reconcile_slide(&package.model, &[]);
    // The plugin writes it again after a change.
    let _ = package.encode_cfb();
}

fn containers(rng: &mut Rng) {
    static CFB: LazyLock<Vec<u8>> = LazyLock::new(|| STORED.encode_cfb().unwrap());
    static ZIP: LazyLock<Vec<u8>> = LazyLock::new(|| STORED.encode_zip().unwrap());
    let bytes = match rng.below(3) {
        0 => damage(rng, &CFB),
        // The damage reaches one file in the compound file.
        1 => {
            let mut streams = read_cfb_streams(&CFB).unwrap();
            let name = streams.keys().nth(rng.below(streams.len())).unwrap().clone();
            let new = match name.as_str() {
                "model.json" => {
                    let model = serde_json::from_slice(&streams[&name]).unwrap();
                    damaged_json(rng, &model).to_string().into_bytes()
                }
                "datasheet.xlsx" => in_zip(rng, &streams[&name]),
                _ => damage(rng, &streams[&name]),
            };
            streams.insert(name, new);
            if rng.below(2) == 0 {
                streams.remove("model.json");
            }
            build_cfb_v3(streams.into_iter().map(|(name, data)| CfbNode::stream(name, data)).collect()).unwrap()
        }
        _ => in_zip(rng, &ZIP),
    };
    read_stored(&bytes);
}

/// The same when it is kept in tags, in pieces.
fn tags(rng: &mut Rng) {
    static CHUNKS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| encode_payload_chunks(&STORED.encode_cfb().unwrap(), 600));
    let mut tags = CHUNKS.clone();
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(tags.len());
        match rng.below(4) {
            0 => tags[0].1 = rng.pick(NUMBERS).to_string(),
            1 => {
                tags.remove(at);
                if tags.is_empty() {
                    return;
                }
            }
            2 => tags.push(tags[at].clone()),
            _ => tags[at].1 = String::from_utf8_lossy(&damage(rng, tags[at].1.as_bytes())).into_owned(),
        }
    }
    if let Ok(Some(bytes)) = decode_payload_chunks(&tags) {
        read_stored(&bytes);
    }
}

/// A small deck with the parts Clean Up and Send Slides work on. The first slide is one PowerPoint saved.
static DECK: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let rels = |list: &[(&str, &str, &str)]| {
        let one = |(id, kind, target): &(&str, &str, &str)| {
            format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{target}\"/>")
        };
        format!("<Relationships>{}</Relationships>", list.iter().map(one).collect::<String>())
    };
    let slide = SLIDE.to_string();
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", "<Types><Override PartName=\"/ppt/slides/slide2.xml\" ContentType=\"x\"/></Types>".into()),
        ("_rels/.rels", rels(&[("rId1", "officeDocument", "ppt/presentation.xml"), ("rId2", "metadata/thumbnail", "docProps/thumbnail.jpeg")])),
        ("docProps/app.xml", "<Properties><Company>Co</Company><HLinks><vt:vector/></HLinks></Properties>".into()),
        ("docProps/core.xml", "<cp:coreProperties><dc:creator>Ana</dc:creator><cp:keywords/></cp:coreProperties>".into()),
        ("docProps/custom.xml", "<Properties><property name=\"x\"><v>1</v></property></Properties>".into()),
        ("docProps/thumbnail.jpeg", "picture".into()),
        ("customXml/item1.xml", "<p:properties><UserInfo><DisplayName>Ana</DisplayName></UserInfo></p:properties>".into()),
        (
            "ppt/presentation.xml",
            "<p:presentation><p:sldMasterIdLst/><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldId id=\"257\" r:id=\"rId2\"/></p:sldIdLst>\
             <p:extLst><p:ext uri=\"a\"><p15:sldGuideLst><p15:guide id=\"1\"/></p15:sldGuideLst></p:ext>\
             <p:ext uri=\"b\"><p14:sectionLst><p14:section name=\"One\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>"
                .into(),
        ),
        ("ppt/_rels/presentation.xml.rels", rels(&[("rId1", "slide", "slides/slide1.xml"), ("rId2", "slide", "slides/slide2.xml")])),
        ("ppt/viewProps.xml", "<p:viewPr><p:guideLst><p:guide pos=\"1\"/></p:guideLst></p:viewPr>".into()),
        ("ppt/slides/slide1.xml", slide),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            rels(&[("rId1", "notesSlide", "../notesSlides/notesSlide1.xml"), ("rId2", "comments", "../comments/comment1.xml"), ("rId3", "tags", "../tags/tag1.xml"), ("rId4", "chart", "../charts/chart1.xml")]),
        ),
        (
            "ppt/slides/slide2.xml",
            "<p:sld show=\"0\"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"CC_STICKY_1\"/></p:nvSpPr><p:txBody><a:t>note</a:t></p:txBody></p:sp>\
             <p:graphicFrame><a:graphicData><p:oleObj r:id=\"rId9\"><p:embed/><p:pic><p:blipFill/></p:pic></p:oleObj></a:graphicData></p:graphicFrame></p:spTree></p:cSld>\
             <p:transition><p:fade/></p:transition><p:timing><p:tnLst/></p:timing></p:sld>"
                .into(),
        ),
        ("ppt/slides/_rels/slide2.xml.rels", rels(&[("rId9", "oleObject", "file:///x/c.xlsx")])),
        (
            "ppt/tags/tag1.xml",
            "<p:tagLst><p:tag name=\"CC_SOURCE\" val=\"{&quot;path&quot;:&quot;/x/a.xlsx&quot;}\"/>\
             <p:tag name=\"CC_PRES_SETTINGS\" val=\"{&quot;case_name&quot;:&quot;X&quot;,&quot;active_theme_id&quot;:&quot;deck_00000001&quot;}\"/>\
             <p:tag name=\"CC_THEMES\" val=\"{&quot;deck_00000001&quot;:{}}\"/><p:tag name=\"CC_SLIDE_CONTAINER\" val=\"x\"/></p:tagLst>"
                .into(),
        ),
        ("ppt/charts/chart1.xml", "<c:chartSpace><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>".into()),
        ("ppt/charts/_rels/chart1.xml.rels", rels(&[("rId1", "package", "../embeddings/data.xlsx")])),
        ("ppt/embeddings/data.xlsx", "PK".into()),
        ("ppt/notesSlides/notesSlide1.xml", "<p:notes><a:t>secret</a:t></p:notes>".into()),
        ("ppt/comments/comment1.xml", "<p:cmLst><p:cm idx=\"1\"/></p:cmLst>".into()),
    ];
    zip_of(&parts.into_iter().map(|(name, text)| (name.to_string(), text.into_bytes())).collect::<Vec<_>>())
});

const SLIDE: &str = include_str!("../tests/fixtures/connectors-saved-by-powerpoint.xml");

fn decks(rng: &mut Rng) {
    let bytes = if rng.below(8) == 0 { damage(rng, &DECK) } else { in_zip(rng, &DECK) };
    let mut on = || rng.below(4) > 0;
    let options = if on() {
        SanitizeOptions::default()
    } else {
        SanitizeOptions { comments: on(), notes: on(), animations: on(), transitions: on(), metadata_pii: on(), stickies: on(), guides: on(), data_links: on(), file_links: on(), hidden_slides: on(), chart_data: on(), icon_notes: on() }
    };
    let _ = sanitize_pptx_bytes(&bytes, &options);
    let _ = subset_pptx_bytes(&bytes, &[rng.below(3)]);
}

const THEMES: [&str; 3] = [
    include_str!("../../cc-charts/themes/house.json"),
    include_str!("../../cc-charts/themes/garnet.json"),
    include_str!("../../cc-charts/themes/slate.json"),
];

/// A theme file somebody sent, and the themes a deck carries. A theme that is read draws a chart.
fn themes(rng: &mut Rng) {
    let mut theme: Value = serde_json::from_str(rng.pick(&THEMES)).unwrap();
    theme["name"] = json!(format!("Own {}", rng.below(50)));
    let file = if rng.below(3) == 0 {
        String::from_utf8_lossy(&damage(rng, theme.to_string().as_bytes())).into_owned()
    } else {
        damaged_json(rng, &theme).to_string()
    };
    let mut looks: Vec<Look> = read_theme(&file).into_iter().map(|theme| theme.add()).collect();
    let carried = json!({"deck_00000001": theme});
    looks.extend(deck_themes(&damaged_json(rng, &carried).to_string()));
    for look in looks {
        let kind = *rng.pick(&KINDS);
        let mut model = SequenceChartModel::new("cc_chart_1", kind, bounds());
        model.look = Some(look);
        model.label_pt = Some(11.0);
        compile_sequence_chart(&model, &extract_series_from_datasheet(&starter_datasheet("cc_chart_1", kind)), None);
    }
}

/// What the boxes and diagrams of a slide carry in their tags, and what is laid out from it.
fn boxes(rng: &mut Rng) {
    let kind = *rng.pick(&["flow", "boxes", "table", "step_list", "cards", "pyramid", "inverted_pyramid", "funnel", "ring", "cycle", "hub"]);
    let cell = |column: usize, row: usize, more: Value| {
        let mut cell = json!({"grid": "g", "kind": kind, "place": [column, row], "want": [100.0, 40.0], "at": [[50.0, 100.0], [200.0, 40.0]],
            "area": [[40.0, 90.0], [640.0, 360.0]], "steps": 3});
        for (key, value) in more.as_object().unwrap() {
            cell[key] = value.clone();
        }
        cell
    };
    let shapes = [
        cell(0, 0, json!({})),
        cell(1, 0, json!({})),
        cell(2, 1, json!({"symbols": 2})),
        cell(0, 0, json!({"slot": 0})),
        cell(1, 0, json!({"slot": 1, "piece": "text"})),
        cell(0, 1, json!({"piece": "center", "slot": 0})),
    ];
    let mut live: Vec<Live> = Vec::new();
    for (id, shape) in shapes.iter().enumerate() {
        let text = damaged_json(rng, shape).to_string();
        if let Some(cell) = Cell::read(&text) {
            let now = [(rng.pick(NUMBERS).parse().unwrap_or(0.0), 100.0), (50.0, rng.pick(NUMBERS).parse().unwrap_or(0.0))];
            live.push(Live { id: id as u32, cell, now });
        }
    }
    let (mut steps, mut others): (Vec<Live>, Vec<Live>) = live.iter().cloned().partition(|b| b.cell.slot.is_none());
    let mut known = smartgrid::Names::default();
    smartgrid::tell_copies_apart(&mut live, &mut known);
    smartgrid::resting(&live, &[live.iter().map(|b| b.cell.clone()).collect()]);
    for b in &live {
        b.cell.margins();
    }
    smartgrid::adopt(&mut steps, "h");
    let homes = smartgrid::homes(&steps, &others);
    smartgrid::place_symbols(&steps, &mut others, &homes);
    smartgrid::sort_rows(&mut steps, rng.below(3), rng.below(2) == 0, |_| smartgrid::SortKey::Empty);
    smartgrid::swap_places(&mut steps, 0, 1);
    smartgrid::open_place(&mut steps, 1, rng.below(2));
    let needs = vec![30.0; steps.len()];
    for axis in 0..2 {
        smartgrid::lay_out(&mut steps, &needs, axis, 960.0);
    }
}

/// The other things a deck keeps as text: its settings, its links and its sections.
fn words(rng: &mut Rng) {
    let settings = serde_json::to_value(PresentationSettings::default()).unwrap();
    let _ = serde_json::from_value::<PresentationSettings>(damaged_json(rng, &settings));
    let (link, chart) = original_link();
    if let Ok(link) = serde_json::from_value::<ExcelLink>(damaged_json(rng, &serde_json::to_value(&link).unwrap())) {
        let _ = look(&read_xlsx(WORKBOOKS[1]).unwrap(), &link, &chart);
    }
    let slides: Vec<Option<Chapter>> = (0..6)
        .map(|i| {
            let chapter = json!({"name": "Market", "level": i % 2});
            serde_json::from_value(damaged_json(rng, &chapter)).ok().filter(|_| i % 3 != 2)
        })
        .collect();
    let at = rng.below(slides.len());
    agenda::list(&slides, at);
    agenda::number(&slides, at);
    agenda::heading(&slides, at);
    agenda::around(&slides, at);
    agenda::siblings(&slides, at);
    agenda::new_name(&slides, (rng.below(3)) as u8);
    let lines: Vec<usize> = (0..slides.len()).rev().collect();
    agenda::slide_order(&slides, &lines);
    let levels: Vec<u8> = slides.iter().flatten().map(|chapter| chapter.level).collect();
    // Which line is dragged where comes from the mouse, not from the file.
    if !levels.is_empty() {
        agenda::drop_line(&levels, rng.below(levels.len()), rng.below(levels.len()));
    }
}

type Reader = fn(&mut Rng);
const READERS: [(&str, Reader); 9] = [
    ("workbooks", workbooks),
    ("tables", tables),
    ("containers", containers),
    ("tags", tags),
    ("charts", charts),
    ("decks", decks),
    ("themes", themes),
    ("boxes", boxes),
    ("words", words),
];

macro_rules! readers {
    ($($test:ident: $at:expr),*) => {
        $(#[test]
        fn $test() {
            let (name, reader) = READERS[$at];
            survive(name, CASES, reader);
        })*
    };
}
readers!(damaged_workbooks: 0, damaged_csv_files_and_pasted_tables: 1, damaged_chart_containers: 2, damaged_tags: 3, damaged_charts: 4,
    damaged_decks: 5, damaged_themes: 6, damaged_boxes: 7, damaged_words_of_a_deck: 8);

/// A deck can hold any frame for a chart, and a user can pull one very small.
#[test]
fn squeezed_charts() {
    let mut failed = Vec::new();
    for kind in KINDS.into_iter().chain([SequenceChartKind::Gantt]) {
        let data = extract_series_from_datasheet(&starter_datasheet("cc_chart_1", kind));
        for (width, height) in [(20.0, 200.0), (400.0, 5.0), (0.0, 0.0), (-50.0, -50.0), (1e300, 1e-300)] {
            let mut model: SequenceChartModel = serde_json::from_value(model_of(kind)).unwrap();
            model.bounds_pt = RectPtBaseline { left: 40.0, top: 90.0, width, height };
            if catch_unwind(AssertUnwindSafe(|| compile_sequence_chart(&model, &data, None))).is_err() {
                failed.push(format!("{kind:?} {width} by {height}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Fifty times as many cases. A release build hides an overflowing sum unless it is told not to:
/// `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release -p cc-mac-host damaged -- --ignored`
#[test]
#[ignore = "takes long"]
fn damaged_files_for_a_long_time() {
    for (name, reader) in &READERS {
        survive(name, CASES * 50, *reader);
    }
}
