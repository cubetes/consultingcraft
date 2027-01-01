//! Icons from outside (M22): what their page in the Library asks. The plugin never goes online. It says what may go
//! out, the panel starts the small program with that (`CCIconSearch`), and hands back what the program said.

use crate::arrange::tag;
use crate::art::free_shape;
use crate::com::{ComDispatch, ComVariant};
use crate::host::MacPowerPointHost;
use crate::hint;
use crate::review::capitalized;
use cc_charts::figure::IconPicture;
use cc_charts::svg_icon;
use cc_office_com::{HostError, OfficeHost, RectPt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// The sets that ask for no credit on the slide: what Iconify calls them, their name, and the license each must say.
const SETS: [(&str, &str, &str); 5] = [
    ("material-symbols", "Material Symbols", "Apache-2.0"),
    ("fluent", "Fluent", "MIT"),
    ("tabler", "Tabler", "MIT"),
    ("lucide", "Lucide", "ISC"),
    ("ph", "Phosphor", "MIT"),
];
const FIRST_SET: &str = "lucide";
/// Whether icons may be searched at Iconify. It has no terms that anybody could find, so it is off until they agree.
/// Until then the page shows the app's own.
const ICONIFY: bool = false;
/// Of the deck: its set, and the icons that were put into it.
const SET_TAG: &str = "CC_ICON_SET";
const DECK_TAG: &str = "CC_ICON_IN_DECK";
/// Our note on an icon on a slide: what it is and where it comes from.
const ICON_TAG: &str = "CC_ICON";
/// So many are remembered, on this Mac and in the deck.
const MOST_KEPT: usize = 60;
/// For all files of the company's folder: it is read on PowerPoint's own thread.
const FOLDER_TIME: Duration = Duration::from_secs(3);
/// Of an icon on a slide with nothing selected: 1.5 cm.
const ALONE: f64 = 1.5 * 72.0 / 2.54;

fn known_set(set: &str) -> bool {
    SETS.iter().any(|s| s.0 == set)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Icon {
    /// `lucide:lightbulb`.
    pub id: String,
    pub name: String,
    pub set: String,
    pub license: String,
    /// Other words that find it: only our own have them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
    /// As `svg_icon::read` gives it: two handles and the end of every step, from -1 to 1. The first one is the start.
    pub steps: Vec<[f64; 6]>,
}

/// What this Mac keeps.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Whether the person has turned icons on. Nothing goes out before.
    on: bool,
    /// The set used last, for a new deck.
    set: Option<String>,
    /// The icons used last, the newest first.
    last: Vec<Icon>,
}

pub(crate) static FILE: LazyLock<PathBuf> = LazyLock::new(|| crate::our_folder().unwrap_or_default().join("Icons/icons.json"));

impl Kept {
    /// A missing or damaged file is nothing kept: off.
    fn read(file: &Path) -> Kept {
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn write(&self, file: &Path) {
        Self::write_at(self, file);
    }

    fn used(&mut self, icon: Icon) {
        self.last.retain(|other| other.id != icon.id);
        self.last.insert(0, icon);
        self.last.truncate(MOST_KEPT);
    }

    fn write_at(what: &impl Serialize, file: &Path) {
        let write = || {
            std::fs::create_dir_all(file.parent().unwrap_or(file))?;
            // First beside it: on a full disk what was there would be gone.
            let draft = file.with_extension("draft");
            std::fs::write(&draft, serde_json::to_vec(what)?)?;
            std::fs::rename(draft, file)
        };
        if let Err(err) = write() {
            crate::write_log_line(&format!("event=keep_icons ok=false err=\"{err}\""));
        }
    }
}

thread_local! {
    /// What was last shown, so that the panel can name an icon by its id.
    static SHOWN: RefCell<HashMap<String, Icon>> = RefCell::default();
}

fn show(icons: &[Icon]) {
    SHOWN.with_borrow_mut(|shown| shown.extend(icons.iter().map(|i| (i.id.clone(), i.clone()))));
}

// Onto the slide.

/// "2026-12-25": the day, in UTC.
fn day(seconds: u64) -> String {
    // Excel counts its days from the end of 1899.
    let (year, month, day) = cc_datasheet::link::civil_date((seconds / 86_400) as i64 + 25_569);
    format!("{year:04}-{month:02}-{day:02}")
}

#[derive(Serialize)]
struct Note<'a> {
    id: &'a str,
    name: &'a str,
    set: &'a str,
    license: &'a str,
    date: String,
}

/// Where the next icon goes.
struct Place {
    middle: (f64, f64),
    /// Of its longer side.
    side: f64,
    /// The icon that gives way.
    old: Option<u32>,
}

/// Beside the first line of a text without a box, as inside it the icon would lie on the words: before it, else after it.
fn beside(words: RectPt, slide_width: f64) -> Option<Place> {
    const GAP: f64 = 8.0;
    let side = words.height.clamp(18.0, ALONE);
    let (before, after) = (words.left - GAP - side, words.left + words.width + GAP);
    let left = if before >= 0.0 { before } else if after + side <= slide_width { after } else { return None };
    Some(Place { middle: (left + side / 2.0, words.top + side / 2.0), side, old: None })
}

/// The color of the theme by PowerPoint's number: Text 1 for anything else.
fn slot(color: u8) -> u8 {
    if cc_charts::tint::SLOTS.contains(&color) || color == 14 { color } else { 13 }
}

fn bounds(shape: &ComDispatch) -> Option<RectPt> {
    let side = |name| shape.get_f64(name).ok();
    Some(RectPt { left: side("Left")?, top: side("Top")?, width: side("Width")?, height: side("Height")? })
}

/// A color of the theme, so that it follows a change of theme.
fn paint(shape: &ComDispatch, color: u8) -> Result<(), HostError> {
    let ops = shape.ops();
    let fill = shape.get_dispatch("Fill")?;
    fill.put_prop("Visible", ComVariant::from_i32(-1, ops))?;
    fill.call_method("Solid", &[])?;
    fill.get_dispatch("ForeColor")?.put_prop("ObjectThemeColor", ComVariant::from_i32(color.into(), ops))?;
    shape.get_dispatch("Line")?.put_prop("Visible", ComVariant::from_i32(0, ops))
}

/// The drawing as one shape, its longer side as long as the place says.
fn draw(shapes: &ComDispatch, icon: &Icon, place: &Place) -> Result<ComDispatch, HostError> {
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for point in icon.steps.iter().flat_map(|s| [[s[0], s[1]], [s[2], s[3]], [s[4], s[5]]]) {
        for i in 0..2 {
            (low[i], high[i]) = (low[i].min(point[i]), high[i].max(point[i]));
        }
    }
    let k = place.side / (high[0] - low[0]).max(high[1] - low[1]).max(1e-9);
    let at = |x: f64, y: f64| (place.middle.0 + (x - (low[0] + high[0]) / 2.0) * k, place.middle.1 + (y - (low[1] + high[1]) / 2.0) * k);
    let steps: Vec<svg_icon::Step> = icon.steps.iter().map(|s| [at(s[0], s[1]), at(s[2], s[3]), at(s[4], s[5])]).collect();
    free_shape(shapes, &steps, true, 1.0)
}

impl MacPowerPointHost {
    /// A part of a group or diagram that is selected inside it, or the selected cell of a table.
    // lean: the first one only.
    fn selected_part(&self, shape_id: u32) -> Option<RectPt> {
        let selection = self.active_window().ok()?.get_dispatch("Selection").ok()?;
        if selection.get_i32("HasChildShapeRange").ok()? != 0 {
            return bounds(self.items(&selection.get_dispatch("ChildShapeRange").ok()?).ok()?.first()?);
        }
        let shape = self.find_shape_by_id(&self.current_slide().ok()?, shape_id).ok()?;
        if shape.get_i32("HasTable").ok()? == 0 {
            return None;
        }
        let table = shape.get_dispatch("Table").ok()?;
        let count = |of: &str| table.get_dispatch(of).and_then(|all| all.get_i32("Count")).ok();
        let columns = count("Columns")?;
        for row in 1..=count("Rows")? {
            for column in 1..=columns {
                let at = [row, column].map(|n| ComVariant::from_i32(n, self.app.ops()));
                let cell = table.call_get_with_args("Cell", &at).ok()?.into_dispatch()?;
                if cell.get_bool("Selected").ok()? {
                    return bounds(&cell.get_dispatch("Shape").ok()?);
                }
            }
        }
        None
    }

    /// What is selected inside a group that is an icon of ours. Such a part has its note itself.
    fn icons_in_group(&self) -> Vec<ComDispatch> {
        let parts = || {
            let selection = self.active_window().ok()?.get_dispatch("Selection").ok()?;
            (selection.get_i32("HasChildShapeRange").ok()? != 0).then(|| self.items(&selection.get_dispatch("ChildShapeRange").ok()?).ok())?
        };
        parts().unwrap_or_default().into_iter().filter(|part| self.tag_on(part, ICON_TAG).is_some()).collect()
    }

    /// In place of the selected icon, beside a selected text, into the middle of what else is selected, or into the middle of the slide.
    fn icon_place(&self) -> Result<Place, HostError> {
        // Deleting inside a group is delicate, and the new one on top of the old would be two icons.
        if !self.icons_in_group().is_empty() {
            return Err(hint("Ungroup the icon first."));
        }
        let snap = self.selection_snapshot()?;
        let selected: Vec<_> = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id)).collect();
        let middle = |at: &RectPt| (at.left + at.width / 2.0, at.top + at.height / 2.0);
        if let [one] = selected[..] {
            // Beside a flat line or a thin bar there is no room to measure by.
            let into = |at: RectPt| {
                let room = 0.6 * at.width.min(at.height);
                Place { middle: middle(&at), side: if room < 6.0 { ALONE } else { room }, old: None }
            };
            if let Some(part) = self.selected_part(one.shape_id) {
                return Ok(into(part));
            }
            let at = one.bounds_pt;
            return Ok(match tag(one, ICON_TAG) {
                Some(_) => Place { middle: middle(&at), side: at.width.max(at.height), old: Some(one.shape_id) },
                None => {
                    let is_bare = one.has_text && one.fill_rgb.is_none() && one.line_rgb.is_none();
                    let next_to = if is_bare { beside(at, self.slide_size()?.0) } else { None };
                    next_to.unwrap_or_else(|| into(at))
                }
            });
        }
        let (width, height) = self.slide_size()?;
        Ok(Place { middle: (width / 2.0, height / 2.0), side: ALONE, old: None })
    }

    /// One step of Undo. The icon stays selected, so that the next click changes it.
    fn insert_icon(&self, icon: &Icon, color: u8) -> Result<(), HostError> {
        // Before the text is left, which takes the cursor out of a table and with it the cell.
        let place = self.icon_place()?;
        self.leave_text();
        let slide = self.current_slide()?;
        self.with_undo_transaction("Insert Icon", || {
            let ops = self.app.ops();
            let old = place.old.map(|id| self.find_shape_by_id(&slide, id)).transpose()?;
            let shape = draw(&slide.get_dispatch("Shapes")?, icon, &place)?;
            // lean: a new icon gets the old one's place, size and look, not its turn, order or animation.
            match &old {
                // The whole look, so that a color from PowerPoint's own picker stays too.
                Some(old) => {
                    old.call_method("PickUp", &[])?;
                    shape.call_method("Apply", &[])?;
                }
                None => paint(&shape, color)?,
            }
            shape.put_prop("Name", ComVariant::from_str(&format!("Icon: {}", icon.name), ops))?;
            shape.put_prop("AlternativeText", ComVariant::from_str(&icon.name, ops))?;
            let note = Note { id: &icon.id, name: &icon.name, set: &icon.set, license: &icon.license, date: day(crate::timestamp_epoch_ms().0) };
            self.set_tag(&shape, ICON_TAG, &serde_json::to_string(&note).unwrap_or_default())?;
            if let Some(old) = old {
                old.call_method("Delete", &[])?;
            }
            shape.call_method("Select", &[])?;
            let mut there: Vec<String> = self.read_presentation_tag(DECK_TAG)?.and_then(|ids| serde_json::from_str(&ids).ok()).unwrap_or_default();
            there.retain(|id| *id != icon.id);
            there.insert(0, icon.id.clone());
            there.truncate(MOST_KEPT);
            self.write_presentation_tag(DECK_TAG, &serde_json::to_string(&there).unwrap_or_default())
        })
    }

    /// The selected icons of ours in another color of the theme, and how many there were.
    fn recolor_icons(&self, color: u8) -> Result<usize, HostError> {
        let grouped = self.icons_in_group();
        if !grouped.is_empty() {
            self.with_undo_transaction("Color of the Icon", || grouped.iter().try_for_each(|part| paint(part, color)))?;
            return Ok(grouped.len());
        }
        let snap = self.selection_snapshot()?;
        let ids: Vec<u32> = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id) && tag(s, ICON_TAG).is_some()).map(|s| s.shape_id).collect();
        if !ids.is_empty() {
            let slide = self.current_slide()?;
            self.with_undo_transaction("Color of the Icon", || ids.iter().try_for_each(|&id| paint(&self.find_shape_by_id(&slide, id)?, color)))?;
        }
        Ok(ids.len())
    }
}

// What the small program said.

#[derive(Deserialize, Default)]
#[serde(default)]
struct Said {
    problem: Option<String>,
    wait: Option<u32>,
    found: Vec<String>,
    collections: HashMap<String, Collection>,
    drawings: Vec<Drawings>,
    others: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Collection {
    license: Option<License>,
}

#[derive(Deserialize)]
struct License {
    spdx: Option<String>,
}

/// Iconify's way of writing several icons of one set.
#[derive(Deserialize)]
struct Drawings {
    prefix: String,
    #[serde(default)]
    icons: HashMap<String, Drawing>,
    #[serde(default)]
    aliases: HashMap<String, Alias>,
    #[serde(flatten)]
    frame: Frame,
}

#[derive(Deserialize, Default, Clone, Copy)]
struct Frame {
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
}

#[derive(Deserialize)]
struct Drawing {
    body: String,
    #[serde(flatten)]
    frame: Frame,
    #[serde(flatten)]
    change: Change,
}

/// An icon that is another one, maybe turned or mirrored.
#[derive(Deserialize)]
struct Alias {
    parent: String,
    #[serde(flatten)]
    change: Change,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Change {
    rotate: Option<i32>,
    h_flip: bool,
    v_flip: bool,
}

impl Change {
    fn is_none(&self) -> bool {
        self.rotate.unwrap_or(0) % 4 == 0 && !self.h_flip && !self.v_flip
    }
}

/// Company logos are no icons.
fn is_logo(set: &str, name: &str) -> bool {
    (set == "tabler" && name.starts_with("brand-")) || (set == "ph" && name.contains("-logo"))
}

/// Fluent has each drawing in up to six sizes: what it is without the size, and the size.
fn size_of(set: &str, name: &str) -> (String, Option<u32>) {
    let mut parts: Vec<&str> = name.split('-').collect();
    let at = parts.len().checked_sub(2).filter(|&at| set == "fluent" && parts[at].parse::<u32>().is_ok());
    let size = at.and_then(|at| parts.remove(at).parse().ok());
    (format!("{set}:{}", parts.join("-")), size)
}

fn rounded(steps: &[svg_icon::Step]) -> Vec<[f64; 6]> {
    steps.iter().map(|[a, b, end]| [a.0, a.1, b.0, b.1, end.0, end.1].map(|v| (v * 1e4).round() / 1e4)).collect()
}

/// The icons of the company's folder, read once when it is chosen: the plugin keeps the drawings, not the folder. With
/// them, how many files our reader would not take.
// lean: the first 200 files, not the folders inside. A bookmark for the folder when somebody misses new files.
fn company_icons(folder: &Path, time: Duration) -> (Vec<Icon>, usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")))
        .collect();
    files.sort();
    files.truncate(200);
    let since = Instant::now();
    let icons: Vec<Icon> = files
        .iter()
        .filter_map(|path| {
            // A pipe or a device would never end; a link to a real file is fine.
            if since.elapsed() >= time || !path.metadata().ok()?.is_file() {
                return None;
            }
            // Not a byte more than the reader takes is read, and one that tells it that there is more.
            let mut svg = String::new();
            std::fs::File::open(path).ok()?.take(svg_icon::MOST_BYTES as u64 + 1).read_to_string(&mut svg).ok()?;
            let steps = rounded(&svg_icon::read(&svg).ok()?);
            let file = path.file_stem()?.to_string_lossy().into_owned();
            Some(Icon { id: format!("company:{file}"), name: name_of(&file), set: "Company".into(), license: "Company".into(), words: String::new(), steps })
        })
        .collect();
    let left_out = files.len() - icons.len();
    (icons, left_out)
}

fn company_file(file: &Path) -> PathBuf {
    file.with_file_name("company.json")
}

/// The app's own icons, which our diagrams use too.
fn own_icons() -> Vec<Icon> {
    let steps = |icon: &IconPicture| icon.steps.iter().map(|step| step.map(f64::from)).collect();
    let own = |icon: IconPicture| Icon {
        id: format!("app:{}", icon.id),
        steps: steps(&icon),
        name: icon.name.into(),
        set: "Fluent".into(),
        license: "MIT".into(),
        words: icon.words.into(),
    };
    IconPicture::all().into_iter().map(own).collect()
}

/// What the page shows before a word is typed.
fn page(host: &MacPowerPointHost, kept: &Kept, file: &Path) -> Value {
    let company: Vec<Icon> = std::fs::read(company_file(file)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    show(&kept.last);
    show(&company);
    let own = if ICONIFY { Vec::new() } else { own_icons() };
    show(&own);
    let tag = |key: &str| host.read_presentation_tag(key).ok().flatten();
    let set = tag(SET_TAG).into_iter().chain(kept.set.clone()).find(|set| known_set(set)).unwrap_or_else(|| FIRST_SET.into());
    let there: Vec<String> = tag(DECK_TAG).and_then(|ids| serde_json::from_str(&ids).ok()).unwrap_or_default();
    let slide = host.current_slide().ok();
    let theme = slide.as_ref().and_then(|slide| Some((host.deck_theme(slide).ok()?, slide)));
    // By PowerPoint's number of each: Text 1, Background 1, the six accents.
    let colors: Vec<(u8, u32)> = theme.as_ref().map_or_else(Vec::new, |(theme, slide)| {
        let of = |slot: u8| theme.colors.iter().find(|c| c.0 == slot).map(|c| c.1);
        let text = of(13);
        let background = text.and_then(|text| host.background_1(slide, text).ok());
        [(13, text), (14, background)].into_iter().chain((5..=10).map(|slot| (slot, of(slot)))).filter_map(|(slot, rgb)| Some((slot, rgb?))).collect()
    });
    let sets: Vec<Value> = SETS.iter().map(|(id, name, _)| json!({ "id": id, "name": name })).collect();
    json!({
        "on": kept.on,
        "set": set,
        "sets": sets,
        "colors": colors,
        "ground": theme.map(|(theme, _)| theme.ground),
        "last": kept.last,
        "deck": there,
        "company": company,
        "own": own,
    })
}

fn name_of(id: &str) -> String {
    capitalized(&id.replace('-', " "))
}

/// The icons the answer holds, in its order: only our sets, only with the license each must have, and only what our
/// reader takes.
// lean: a turned or mirrored alias is left out.
fn icons_of(said: &Said) -> Vec<Icon> {
    let mut out: Vec<Icon> = Vec::new();
    // Where in `out` a Fluent drawing already stands, and in which size.
    let mut sizes: HashMap<String, (usize, u32)> = HashMap::new();
    for id in &said.found {
        let Some((set, name)) = id.split_once(':') else { continue };
        let Some(&(_, set_name, license)) = SETS.iter().find(|s| s.0 == set) else { continue };
        let says = said.collections.get(set).and_then(|c| c.license.as_ref()?.spdx.as_deref());
        if says != Some(license) || is_logo(set, name) {
            continue;
        }
        let (base, size) = size_of(set, name);
        // 24 is the one to take; else the first that comes.
        let at = sizes.get(&base).copied();
        if at.is_some_and(|(_, there)| there == 24 || size != Some(24)) {
            continue;
        }
        let Some(drawings) = said.drawings.iter().find(|d| d.prefix == set) else { continue };
        let drawing = drawings.icons.get(name).or_else(|| {
            let alias = drawings.aliases.get(name).filter(|a| a.change.is_none())?;
            drawings.icons.get(&alias.parent)
        });
        let Some(drawing) = drawing.filter(|d| d.change.is_none()) else { continue };
        let (own, all) = (drawing.frame, drawings.frame);
        let svg = format!(
            r#"<svg viewBox="{} {} {} {}">{}</svg>"#,
            own.left.or(all.left).unwrap_or(0.0),
            own.top.or(all.top).unwrap_or(0.0),
            own.width.or(all.width).unwrap_or(16.0),
            own.height.or(all.height).unwrap_or(16.0),
            drawing.body
        );
        let Ok(steps) = svg_icon::read(&svg) else { continue };
        let icon = Icon {
            id: id.clone(),
            name: name_of(&base[set.len() + 1..]),
            set: set_name.into(),
            license: license.into(),
            words: String::new(),
            steps: rounded(&steps),
        };
        match at {
            Some((place, _)) => out[place] = icon,
            None => out.push(icon),
        }
        if let Some(size) = size {
            sizes.insert(base, (at.map_or(out.len() - 1, |a| a.0), size));
        }
    }
    out
}

/// What the panel gets for what the small program said.
fn read_said(said: &str) -> Value {
    let said: Said = serde_json::from_str(said).unwrap_or_else(|_| Said { problem: Some("failed".into()), ..Said::default() });
    if let Some(problem) = &said.problem {
        return json!({ "problem": problem, "wait": said.wait });
    }
    let icons = icons_of(&said);
    show(&icons);
    json!({ "icons": icons, "others": said.others })
}

/// What the small program is to be started with for these words, if anything may go out.
fn may_search(iconify: bool, kept: &Kept, words: &str, set: &str) -> Value {
    let words: String = words.trim().chars().take(60).collect();
    if !iconify || !kept.on {
        json!({ "refused": "off" })
    } else if words.is_empty() || !(set == "all" || known_set(set)) {
        json!({})
    } else {
        json!({ "run": ["search", words, set] })
    }
}

/// What the panel asks.
#[derive(Deserialize)]
#[serde(untagged)]
enum Question {
    On { on: bool },
    Search { search: String, set: String },
    Said { said: String },
    UseSet { use_set: String },
    Folder { folder: PathBuf },
    Insert { insert: String, color: u8 },
    Recolor { recolor: u8 },
    Page {
        #[serde(rename = "page")]
        _page: bool,
    },
}

/// The answer to a question of the panel. `None` when the question is not one of ours.
pub(crate) fn answer(host: &MacPowerPointHost, question: &[u8], file: &Path) -> Option<String> {
    let mut kept = Kept::read(file);
    let answer = match serde_json::from_slice(question).ok()? {
        Question::On { on } => {
            kept.on = on;
            kept.write(file);
            json!({ "on": on })
        }
        Question::Search { search, set } => may_search(ICONIFY, &kept, &search, &set),
        Question::Said { said } => read_said(&said),
        Question::UseSet { use_set } => {
            if !known_set(&use_set) {
                return Some("{}".into());
            }
            if let Err(err) = host.write_presentation_tag(SET_TAG, &use_set) {
                crate::write_log_line(&format!("event=keep_icon_set ok=false err=\"{err}\""));
            }
            kept.set = Some(use_set.clone());
            kept.write(file);
            json!({ "set": use_set })
        }
        Question::Folder { folder } => {
            let (icons, left_out) = company_icons(&folder, FOLDER_TIME);
            // A folder with nothing for us leaves what was there.
            if !icons.is_empty() {
                Kept::write_at(&icons, &company_file(file));
            }
            json!({ "read": icons.len(), "left_out": left_out })
        }
        Question::Page { .. } => page(host, &kept, file),
        Question::Insert { insert, color } => {
            let Some(icon) = SHOWN.with_borrow(|shown| shown.get(&insert).cloned()) else {
                return Some(json!({ "error": "Search for the icon again." }).to_string());
            };
            match host.insert_icon(&icon, slot(color)) {
                Ok(()) => {
                    host.offer_undo(&format!("“{}” is on the slide.", icon.name));
                    kept.used(icon);
                    kept.write(file);
                    json!({ "inserted": insert })
                }
                Err(err) => {
                    crate::tell("icon_insert", &err);
                    json!({ "error": crate::reason(&err) })
                }
            }
        }
        Question::Recolor { recolor } => match host.recolor_icons(slot(recolor)) {
            Ok(count) => json!({ "recolored": count }),
            Err(err) => {
                crate::tell("icon_color", &err);
                json!({ "error": crate::reason(&err) })
            }
        },
    };
    Some(answer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};

    fn asked(file: &Path, question: Value) -> Value {
        with_fake(None, &[], |app| serde_json::from_str(&answer(&fake_host(app), question.to_string().as_bytes(), file).unwrap()).unwrap()).1
    }

    fn a_file(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!("cc-icons-{name}-{}/icons.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        file
    }

    #[test]
    fn nothing_goes_out_while_the_switch_is_off() {
        let file = a_file("switch");
        let search = |words: &str| may_search(true, &Kept::read(&file), words, "lucide");
        assert_eq!(search("light"), json!({ "refused": "off" }));
        assert_eq!(asked(&file, json!({ "on": true })), json!({ "on": true }));
        assert_eq!(search("  light bulb "), json!({ "run": ["search", "light bulb", "lucide"] }));
        assert_eq!(search("   "), json!({}));
        asked(&file, json!({ "on": false }));
        assert_eq!(search("light"), json!({ "refused": "off" }));
        // Half a file is off, never on.
        std::fs::write(&file, r#"{"on":tr"#).unwrap();
        assert_eq!(search("light"), json!({ "refused": "off" }));
    }

    /// Iconify has not agreed. When it has, `ICONIFY` goes on, and this test goes.
    #[test]
    fn nothing_goes_to_iconify_even_where_icons_were_turned_on() {
        let file = a_file("iconify");
        asked(&file, json!({ "on": true }));
        assert!(Kept::read(&file).on);
        for set in ["lucide", "all"] {
            assert_eq!(asked(&file, json!({ "search": "light", "set": set })), json!({ "refused": "off" }));
        }
    }

    #[test]
    fn the_page_has_the_icons_of_the_app_and_they_can_be_inserted() {
        let file = a_file("own");
        let page = asked(&file, json!({ "page": true }));
        let own = page["own"].as_array().unwrap();
        assert_eq!(own.len(), IconPicture::all().len());
        assert_eq!((&own[0]["id"], &own[0]["name"], &own[0]["license"]), (&json!("app:target"), &json!("Target"), &json!("MIT")));
        assert!(own[0]["words"].as_str().unwrap().contains("goal"));
        assert_eq!(click(&file, NOTHING, &[], r#"{"insert":"app:target","color":6}"#).1, json!({ "inserted": "app:target" }));
    }

    #[test]
    fn only_a_set_of_ours_is_searched_or_kept() {
        let file = a_file("set");
        let on = Kept { on: true, ..Kept::default() };
        assert_eq!(may_search(true, &on, "x", "all"), json!({ "run": ["search", "x", "all"] }));
        assert_eq!(may_search(true, &on, "x", "mdi"), json!({}));
        assert_eq!(asked(&file, json!({ "use_set": "tabler" })), json!({ "set": "tabler" }));
        assert_eq!(asked(&file, json!({ "use_set": "mdi" })), json!({}));
        // A new deck starts with the set used last.
        assert_eq!(asked(&file, json!({ "page": true }))["set"], "tabler");
    }

    #[test]
    fn the_page_shows_what_the_company_folder_holds() {
        let file = a_file("folder");
        let folder = file.parent().unwrap().join("ours");
        std::fs::create_dir_all(&folder).unwrap();
        let square = r#"<svg viewBox="0 0 24 24"><path d="M4 4h16v16H4z"/></svg>"#;
        std::fs::write(folder.join("harbor-crane.svg"), square).unwrap();
        std::fs::write(folder.join("bad.svg"), r#"<svg viewBox="0 0 24 24"><script/></svg>"#).unwrap();
        std::fs::write(folder.join("huge.SVG"), " ".repeat(svg_icon::MOST_BYTES + 1)).unwrap();
        std::fs::write(folder.join("notes.txt"), square).unwrap();
        assert_eq!(asked(&file, json!({ "folder": folder })), json!({ "read": 1, "left_out": 2 }));
        let page = asked(&file, json!({ "page": true }));
        assert_eq!((&page["on"], &page["set"]), (&json!(false), &json!("lucide")));
        assert_eq!(page["sets"].as_array().unwrap().len(), 5);
        assert_eq!(page["company"].as_array().unwrap().len(), 1);
        assert_eq!((&page["company"][0]["id"], &page["company"][0]["name"]), (&json!("company:harbor-crane"), &json!("Harbor crane")));
    }

    #[test]
    fn what_came_back_is_read_by_our_rules() {
        let square = r#"<path fill=\"currentColor\" d=\"M4 4h16v16H4z\"/>"#;
        let drawing = |name: &str, body: &str| format!(r#""{name}":{{"body":"{body}"}}"#);
        let said = format!(
            r#"{{"found":["lucide:made-up","lucide:bad","lucide:an-alias","lucide:turned","tabler:brand-acme","ph:acme-logo-bold","mdi:other","ph:no-license-said","fluent:lamp-20-filled","fluent:lamp-24-filled","fluent:lamp-32-filled","fluent:lamp-24-regular","nonsense"],
            "collections":{{"lucide":{{"license":{{"spdx":"ISC"}}}},"tabler":{{"license":{{"spdx":"MIT"}}}},"ph":{{"license":{{"spdx":"CC-BY-4.0"}}}},"fluent":{{"license":{{"spdx":"MIT"}}}}}},
            "drawings":[{{"prefix":"lucide","width":24,"height":24,"icons":{{{},{}}},"aliases":{{"an-alias":{{"parent":"made-up"}},"turned":{{"parent":"made-up","rotate":1}}}}}},
              {{"prefix":"tabler","width":24,"height":24,"icons":{{{}}}}},
              {{"prefix":"ph","width":24,"height":24,"icons":{{{},{}}}}},
              {{"prefix":"fluent","width":24,"height":24,"icons":{{{},{},{},{}}}}}],"others":true}}"#,
            drawing("made-up", square),
            drawing("bad", "<script>x</script>"),
            drawing("brand-acme", square),
            drawing("acme-logo-bold", square),
            drawing("no-license-said", square),
            drawing("lamp-20-filled", square),
            drawing("lamp-24-filled", r#"<path d=\"M2 2h20v20H2z\"/>"#),
            drawing("lamp-32-filled", square),
            drawing("lamp-24-regular", square),
        );
        let answer = read_said(&said);
        let ids: Vec<&str> = answer["icons"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["lucide:made-up", "lucide:an-alias", "fluent:lamp-24-filled", "fluent:lamp-24-regular"]);
        let first = &answer["icons"][0];
        assert_eq!((&first["name"], &first["set"], &first["license"]), (&json!("Made up"), &json!("Lucide"), &json!("ISC")));
        assert_eq!((first["steps"].as_array().unwrap().len(), &first["steps"][0][4]), (5, &json!(-0.6667)));
        assert_eq!(answer["icons"][2]["name"], "Lamp filled");
        assert_eq!(answer["others"], true);
    }

    /// A square with straight sides, as if it had been found.
    fn square() -> Icon {
        let corner = |x: f64, y: f64| [x, y, x, y, x, y];
        let steps = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
        let icon = Icon { id: "lucide:square".into(), name: "Square".into(), set: "Lucide".into(), license: "ISC".into(), words: String::new(), steps };
        show(std::slice::from_ref(&icon));
        icon
    }

    type Calls = Vec<(String, Vec<f64>)>;

    fn puts(calls: &Calls, name: &str) -> Vec<f64> {
        calls.iter().filter(|call| call.0.strip_suffix('=') == Some(name)).map(|call| call.1[0]).collect()
    }

    /// Where the drawing began.
    fn start(calls: &Calls) -> (f64, f64) {
        let args = &calls.iter().find(|call| call.0 == "BuildFreeform").expect("nothing was drawn").1;
        ((args[1] * 100.0).round() / 100.0, (args[2] * 100.0).round() / 100.0)
    }

    /// A slide of 960 by 540, and one shape of 40 by 40 at (100, 100) which is selected when `Type` is 2.
    const SLIDE: &[(&str, i32)] = &[
        ("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 2), ("SlideWidth", 960), ("SlideHeight", 540), ("HasChildShapeRange", 0),
        ("HasTable", 0), ("Left", 100), ("Top", 100), ("Width", 40), ("Height", 40), ("HasTextFrame", 0),
    ];
    const NOTHING: &[(&str, i32)] = &[("Count", 0), ("SlideID", 7), ("SlideIndex", 1), ("Type", 0), ("SlideWidth", 960), ("SlideHeight", 540)];
    const OUR_ICON: &[(&str, &str)] = &[("Name#1", "CC_ICON"), ("Value#1", "{}")];

    fn click(file: &Path, numbers: &'static [(&'static str, i32)], texts: &'static [(&'static str, &'static str)], question: &str) -> (Calls, Value) {
        with_fake(None, numbers, |app| {
            fake_says(numbers, texts);
            serde_json::from_str(&answer(&fake_host(app), question.as_bytes(), file).unwrap()).unwrap()
        })
    }

    const INSERT: &str = r#"{"insert":"lucide:square","color":6}"#;

    #[test]
    fn a_click_puts_the_icon_in_the_middle_of_the_slide_and_remembers_it() {
        let file = a_file("insert");
        let icon = square();
        let (calls, answer) = click(&file, NOTHING, &[], INSERT);
        assert_eq!(answer, json!({ "inserted": "lucide:square" }));
        // 1.5 cm, in the middle.
        assert_eq!(start(&calls), (458.74, 248.74));
        assert_eq!(puts(&calls, "ObjectThemeColor"), [6.0]);
        assert_eq!((times(&calls, "ConvertToShape"), times(&calls, "Delete")), (1, 0));
        assert_eq!(Kept::read(&file).last, [icon]);
        assert_eq!(click(&file, NOTHING, &[], r#"{"insert":"lucide:never-found","color":6}"#).1["error"].is_string(), true);
    }

    #[test]
    fn into_a_selected_shape_and_in_place_of_a_selected_icon() {
        let file = a_file("replace");
        square();
        // Into its middle, at 60% of its shorter side.
        let (calls, _) = click(&file, SLIDE, &[], INSERT);
        assert_eq!((start(&calls), times(&calls, "Delete")), ((108.0, 108.0), 0));
        assert_eq!(puts(&calls, "ObjectThemeColor"), [6.0]);
        // An icon of ours gives way: its place, its size and its look, not the color of the page.
        let (calls, _) = click(&file, SLIDE, OUR_ICON, INSERT);
        assert_eq!((start(&calls), times(&calls, "Delete")), ((100.0, 100.0), 1));
        assert_eq!((times(&calls, "PickUp"), times(&calls, "Apply"), puts(&calls, "ObjectThemeColor")), (1, 1, vec![]));
    }

    #[test]
    fn a_color_changes_the_selected_icon_and_no_other_shape() {
        let file = a_file("color");
        let (calls, answer) = click(&file, SLIDE, OUR_ICON, r#"{"recolor":10}"#);
        assert_eq!((puts(&calls, "ObjectThemeColor"), answer), (vec![10.0], json!({ "recolored": 1 })));
        let (calls, answer) = click(&file, SLIDE, &[], r#"{"recolor":10}"#);
        assert_eq!((puts(&calls, "ObjectThemeColor"), answer), (vec![], json!({ "recolored": 0 })));
    }

    #[test]
    fn the_note_has_the_day() {
        assert_eq!([day(0), day(951_782_400), day(1_798_156_800)], ["1970-01-01", "2000-02-29", "2026-12-25"]);
    }

    #[test]
    fn what_went_wrong_is_passed_on() {
        assert_eq!(read_said(r#"{"problem":"busy","wait":40}"#), json!({ "problem": "busy", "wait": 40 }));
        assert_eq!(read_said("half a li"), json!({ "problem": "failed", "wait": null }));
    }

    #[test]
    fn only_real_files_of_the_folder_are_read_and_not_for_ever() {
        let folder = a_file("pipe").parent().unwrap().join("ours");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("square.svg"), r#"<svg viewBox="0 0 24 24"><path d="M4 4h16v16H4z"/></svg>"#).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(folder.join("pipe.svg")).status().unwrap().success());
        // Opening a pipe waits for somebody who writes, so this is given a few seconds.
        let (tell, told) = std::sync::mpsc::channel();
        let there = folder.clone();
        std::thread::spawn(move || tell.send(company_icons(&there, FOLDER_TIME).1));
        assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(1));
        std::fs::remove_file(folder.join("pipe.svg")).unwrap();
        // What no time is left for is counted as left out.
        assert_eq!(company_icons(&folder, Duration::ZERO), (Vec::new(), 1));
    }

    #[test]
    fn an_icon_for_a_text_without_a_box_stands_beside_its_first_line() {
        let place = |left, width, height| beside(RectPt { left, top: 100.0, width, height }, 960.0).map(|p| (p.middle, p.side));
        assert_eq!(place(60.0, 400.0, 30.0), Some(((37.0, 115.0), 30.0)));
        assert_eq!(place(10.0, 400.0, 30.0), Some(((433.0, 115.0), 30.0)), "no room before it");
        assert_eq!(place(200.0, 400.0, 300.0), Some(((192.0 - ALONE / 2.0, 100.0 + ALONE / 2.0), ALONE)));
        assert_eq!(place(10.0, 940.0, 30.0), None, "as wide as the slide");
    }

    #[test]
    fn beside_a_flat_line_an_icon_still_has_a_size() {
        let file = a_file("line");
        square();
        const LINE: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 2), ("HasChildShapeRange", 0), ("HasTable", 0), ("Left", 100), ("Top", 100), ("Width", 100), ("Height", 0), ("HasTextFrame", 0)];
        // 1.5 cm around its middle.
        assert_eq!(start(&click(&file, LINE, &[], INSERT).0), (128.74, 78.74));
    }

    #[test]
    fn an_icon_inside_a_group_is_colored_there_and_not_covered() {
        let file = a_file("group");
        square();
        const PART: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 2), ("HasChildShapeRange", -1), ("Left", 100), ("Top", 100), ("Width", 40), ("Height", 40), ("HasTextFrame", 0)];
        // The part has the note, the group around it has none.
        const NOTE: &[(&str, &str)] = &[("CC_ICON", "{}")];
        let (calls, answer) = click(&file, PART, NOTE, r#"{"recolor":10}"#);
        assert_eq!((puts(&calls, "ObjectThemeColor"), answer), (vec![10.0], json!({ "recolored": 1 })));
        let (calls, answer) = click(&file, PART, NOTE, INSERT);
        assert_eq!((times(&calls, "BuildFreeform"), answer["error"].as_str()), (0, Some("Ungroup the icon first.")));
    }
}
