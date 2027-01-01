//! Themes the user made: a file each in a folder of ours, and a copy in every deck that uses them, so that it looks the
//! same on another Mac.

use crate::com::ComDispatch;
use crate::dialog::{Answer, ColorRow, Dialog, DialogField};
use crate::host::MacPowerPointHost;
use crate::parts::TAG_PART;
use crate::smart::TAG_CELL;
use crate::{overlay_bridge, write_log_line};
use cc_charts::style::{Look, Rgb, Theme};
use cc_office_com::{HostError, OfficeHost};
use cc_ooxml::TAG_PRES_SETTINGS;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

/// The themes a deck carries: what stands in their files, by the name its slides know them under.
const TAG_THEMES: &str = "CC_THEMES";
/// On the slide that opens a chapter: the name of its theme.
const TAG_SECTION: &str = "CC_SECTION";
/// `ccLookOwn_1` to `ccLookOwn_12` in the Theme menu. No more than that are taken from a deck.
pub(crate) const PLACES: usize = 12;
const MOST_COLORS: usize = 12;
const MOST_LETTERS: usize = 40;
pub(crate) const ABOUT: &str = "Starts with the values of the theme in use. All other colors follow from these.";
/// Far more than the longest theme needs, and as much as all of a deck.
pub(crate) const MOST_BYTES: usize = 1 << 16;
/// Between two looks at the folder.
const PAUSE: Duration = Duration::from_secs(2);

/// Path, time of the last change, size: the same as before when all three are.
type ThemeFile = (PathBuf, Option<SystemTime>, u64);

/// In the one place where the sandbox of PowerPoint lets us write.
static FOLDER: LazyLock<PathBuf> =
    LazyLock::new(|| crate::real_home_dir().unwrap_or_default().join("Library/Group Containers/UBF8T346G9.Office/ConsultingCraft/Themes"));

fn key(look: Look) -> String {
    look.theme().map(Theme::key).unwrap_or_default()
}

/// What is wrong with a theme, for the person who wrote it.
fn in_words(err: &serde_json::Error) -> String {
    let text = err.to_string();
    let what = text.rsplit_once(" at line ").map_or(text.as_str(), |(what, _)| what);
    let word = what.split('`').nth(1);
    let why = match word {
        _ if err.is_syntax() || err.is_eof() => "A comma, a bracket or a straight quote (\") is missing or one too many.".into(),
        Some(word) if what.starts_with("unknown field") => format!("“{word}” is not a word for themes. Check how it is written."),
        // Its line would be the last one.
        Some(word) if what.starts_with("missing field") => return format!("“{word}” is missing. Every theme needs name, ground, ink, accent and series."),
        _ if what.starts_with('“') => what.into(),
        Some(word) => format!("“{word}” does not fit there."),
        None => "Something does not fit there.".into(),
    };
    if err.line() > 0 { format!("{why} Look at line {}.", err.line()) } else { why }
}

/// Also for themes of strangers, so everything in it has a limit.
fn checked(read: serde_json::Result<Theme>) -> Result<Theme, String> {
    let theme = read.map_err(|err| in_words(&err))?;
    let is_text = |text: &str, most: usize| (1..=most).contains(&text.chars().count()) && !text.contains(char::is_control);
    let fonts = [&theme.font, &theme.font_strong, &theme.font_numbers, &theme.font_title];
    let why = if theme.key().is_empty() {
        "The name needs a letter or a number.".into()
    } else if !is_text(&theme.name, MOST_LETTERS) {
        format!("The name can have up to {MOST_LETTERS} letters and no line breaks.")
    } else if !fonts.into_iter().flatten().all(|font| is_text(font, 60)) {
        "The name of a font is missing or too long.".into()
    } else if !(1..=MOST_COLORS).contains(&theme.series.len()) {
        format!("The series need 1 to {MOST_COLORS} colors.")
    } else if theme.pattern_colors.as_ref().is_some_and(|colors| colors.len() > MOST_COLORS) {
        format!("The pattern can have up to {MOST_COLORS} colors.")
    } else {
        return Ok(theme);
    };
    Err(why)
}

/// Only for a theme that is written here: in a deck, one of ours may have come later under the same name.
fn with_own_name(theme: Theme) -> Result<Theme, String> {
    if Look::ALL.iter().any(|look| look.id() == theme.key()) {
        return Err(format!("“{}” is the name of a theme that is built in. Choose another name.", theme.name));
    }
    Ok(theme)
}

pub(crate) fn read_theme(json: &str) -> Result<Theme, String> {
    // Some editors start a file with this mark.
    checked(serde_json::from_str(json.trim_start_matches('\u{feff}'))).and_then(with_own_name)
}

/// What stands in the tag. `None` when a newer version writes it in another form: then it is not to be written over.
pub(crate) fn carried(tag: &str) -> Option<BTreeMap<String, Value>> {
    match tag.len() {
        0 => Some(BTreeMap::new()),
        length if length > MOST_BYTES => None,
        _ => serde_json::from_str(tag).ok(),
    }
}

/// A theme from a deck. Words that only a newer version knows are left out: the rest still comes close to it.
fn understood(mut theme: Value) -> Option<Theme> {
    // lean: 20 new words at most, as the theme is read once more for each; raise it when a version brings more of them.
    for _ in 0..20 {
        let read = serde_json::from_value(theme.clone());
        let new_word = read.as_ref().err().map(ToString::to_string).filter(|text| text.starts_with("unknown field"));
        let Some(text) = new_word else { return checked(read).ok() };
        theme.as_object_mut()?.remove(text.split('`').nth(1)?);
    }
    None
}

/// The themes of a deck that can be used. The rest of it stays out: it can come from anybody.
pub(crate) fn deck_themes(tag: &str) -> Vec<Look> {
    let all = carried(tag).unwrap_or_default().into_iter().filter(|(id, _)| own_look(id).is_some());
    all.filter_map(|(id, theme)| Some(understood(theme)?.add_as(&id))).take(PLACES).collect()
}

fn theme_files(dir: &Path) -> Vec<ThemeFile> {
    let is_theme = |path: &PathBuf| {
        let is_hidden = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.'));
        !is_hidden && path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("json"))
    };
    let paths = fs::read_dir(dir).into_iter().flatten().flatten().map(|file| file.path()).filter(is_theme);
    let mut files: Vec<ThemeFile> = paths.filter_map(|path| fs::metadata(&path).ok().map(|about| (path, about.modified().ok(), about.len()))).collect();
    files.sort();
    files
}

/// The themes in these files, and what is wrong with the other ones.
fn read_files(files: &[ThemeFile]) -> (Vec<(PathBuf, Look)>, Vec<(&ThemeFile, String)>) {
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (mut themes, mut broken): (Vec<(PathBuf, Look)>, Vec<(&ThemeFile, String)>) = Default::default();
    for file in files {
        let (path, _, size) = file;
        let text = if *size > MOST_BYTES as u64 { None } else { fs::read_to_string(path).ok() };
        let theme = text.ok_or_else(|| "It is too big, or holds no text.".to_string()).and_then(|json| read_theme(&json));
        let theme = theme.and_then(|theme| match themes.iter().find(|(_, look)| key(*look) == theme.key()) {
            Some((other, _)) => Err(format!("“{}” holds a theme of the same name. Give one of them another name.", name(other))),
            None => Ok(theme),
        });
        match theme {
            Ok(theme) => themes.push((path.clone(), theme.add())),
            Err(why) => broken.push((file, format!("“{}” cannot be used as a theme. {why}", name(path)))),
        }
    }
    (themes, broken)
}

/// The own themes in the order of the menu, and those without a place there, which are never those of the deck. Of two
/// with one name, that of the folder counts: its file may have been changed since the deck was drawn.
fn in_menu(files: &[Look], deck: &[Look]) -> (Vec<Look>, Vec<Look>) {
    let mut only_here: Vec<Look> = Vec::new();
    for look in deck {
        if files.iter().chain(&only_here).all(|other| key(*other) != key(*look)) {
            only_here.push(*look);
        }
    }
    let mut menu = files.to_vec();
    menu.sort_by_key(|look| key(*look));
    menu.extend(only_here);
    let mut left_out = Vec::new();
    while menu.len() > PLACES {
        let Some(last) = menu.iter().rposition(|look| deck.iter().all(|other| key(*other) != key(*look))) else { break };
        left_out.insert(0, menu.remove(last));
    }
    (menu, left_out)
}

/// The own theme a tag names: a part, a box or the settings of the deck among other things, a section slide as all there is.
fn own_look(tag: &str) -> Option<Look> {
    let value = serde_json::from_str::<Value>(tag).ok();
    let name = value.as_ref().and_then(|value| value.get("look").or(value.get("active_theme_id"))?.as_str()).unwrap_or(tag);
    let is_own = name.rsplit_once('_').is_some_and(|(_, number)| number.len() == 8 && number.bytes().all(|b| b.is_ascii_hexdigit()));
    is_own.then(|| Look::from_id(name))
}

/// What the deck has to carry: the themes that are used in it, and those that only a newer version understands. All others
/// go, as their names are those of other clients. `None` when it stays as it is.
fn to_carry(there: &BTreeMap<String, Value>, used: &BTreeSet<Look>) -> Option<BTreeMap<String, Value>> {
    let mut themes = there.clone();
    themes.retain(|id, theme| used.iter().any(|look| look.id() == id) || understood(theme.clone()).is_none());
    for (look, theme) in used.iter().filter_map(|look| Some((look, look.theme()?))) {
        // What is there may say more than was understood of it.
        themes.entry(look.id().into()).or_insert_with(|| json!(theme));
    }
    (themes != *there).then_some(themes)
}

/// The fields of the dialog, filled with a theme. One of ours is the start of an own one.
fn entries(look: Look) -> BTreeMap<String, String> {
    let (Some(theme), style) = (look.theme(), look.style()) else { return BTreeMap::new() };
    let name = if Look::ALL.contains(&look) { format!("My {}", theme.name) } else { theme.name.clone() };
    let color = |rgb: &cc_charts::style::Rgb| format!("#{:06X}", rgb.0);
    let series: Vec<String> = theme.series.iter().map(color).collect();
    [
        ("name", name),
        ("ground", color(&theme.ground)),
        ("ink", color(&theme.ink)),
        ("accent", color(&theme.accent)),
        ("series", series.join(", ")),
        ("font", style.font.clone()),
        ("font_title", style.font_title.clone()),
    ]
    .map(|(key, value)| (key.to_string(), value))
    .into()
}

fn each_color(series: &str) -> Vec<&str> {
    series.split(|c: char| ",;".contains(c) || c.is_whitespace()).filter(|color| !color.is_empty()).collect()
}

fn entered(values: &BTreeMap<String, String>) -> Result<Theme, String> {
    let text = |key: &str| values.get(key).map_or("", |value| value.trim());
    let series = each_color(text("series"));
    checked(serde_json::from_value(json!({
        "name": text("name"), "ground": text("ground"), "ink": text("ink"), "accent": text("accent"), "series": series,
        "font": text("font"), "font_title": text("font_title"),
    })))
    .and_then(with_own_name)
}

/// What is wrong with these colors. Empty when nothing is.
fn no_colors(colors: &[&str]) -> String {
    let wrong = colors.iter().filter(|color| serde_json::from_value::<Rgb>(json!(color)).is_err());
    let wrong: String = wrong.map(|color| format!("“{color}” is not a color. ")).collect();
    if wrong.is_empty() { wrong } else { wrong + "Colors look like #1A2B3C." }
}

pub(crate) fn dialog(values: &BTreeMap<String, String>, text: String) -> Dialog {
    let value = |key: &str| values.get(key).cloned().unwrap_or_default();
    // The menu of fonts lacks the ones that only Office has.
    let fonts = vec![value("font"), value("font_title")];
    let field = |key, kind, label, options: &[String]| {
        let why = match kind {
            "color" => no_colors(&[value(key).trim()]),
            "colors" => no_colors(&each_color(&value(key))),
            _ => String::new(),
        };
        DialogField { key, kind, label, value: value(key), options: options.to_vec(), why, ..Default::default() }
    };
    Dialog {
        id: "new_theme",
        title: "New Theme".into(),
        text,
        ok: "Create",
        fields: vec![
            field("name", "", "Name", &[]),
            field("ground", "color", "Background", &[]),
            field("ink", "color", "Text", &[]),
            field("accent", "color", "Accent", &[]),
            field("series", "colors", "Series colors", &[]),
            field("font", "font", "Font for text", &fonts),
            field("font_title", "font", "Font for titles", &fonts),
        ],
        ask: "Name {name}\nBackground {ground} Text {ink} Accent {accent}\nSeries {series}\nTitles {font_title} Text {font}",
        busy: "Drawing the deck in **{name}**. This takes a few seconds.",
        ..Default::default()
    }
}

/// Keep Both comes first, as Undo does not bring back a file.
pub(crate) fn replace_question(old: Look, new: &Theme) -> Dialog {
    let name = old.style().name.clone();
    let row = |label, theme: &Theme| ColorRow { label, colors: [theme.ground, theme.ink, theme.accent].into_iter().chain(theme.series.iter().copied()).collect() };
    Dialog {
        id: "replace_theme",
        title: format!("Replace “{name}”?"),
        text: if has_more(old) { "Replace also loses the values of the old one that are not shown here.".into() } else { String::new() },
        ok: "Keep Both",
        also: "Replace",
        ask: "Replace your theme “{name}”? Undo does not bring the old one back.",
        words: [("name", name)].into(),
        busy: "Drawing the deck in the new theme. This takes a few seconds.",
        colors: old.theme().map(|old| row("Now", old)).into_iter().chain([row("New", new)]).collect(),
        ..Default::default()
    }
}

/// Whether its file holds values that the dialog does not show.
fn has_more(look: Look) -> bool {
    let shown = |theme: &Theme| Theme { font: None, font_title: None, ..theme.clone() };
    entered(&entries(look)).ok().as_ref().map(shown) != look.theme().map(shown)
}

/// `acme.json`, or `acme-2.json` when that file is there: it may be one that somebody is still working on.
fn free_path(dir: &Path, key: &str) -> PathBuf {
    let first = dir.join(format!("{key}.json"));
    let others = (2..).map(|i| dir.join(format!("{key}-{i}.json")));
    std::iter::once(first.clone()).chain(others).find(|path| !path.exists()).unwrap_or(first)
}

fn save(theme: &Theme, file: Option<PathBuf>, dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    // First beside it: on a full disk the theme from before would be gone.
    let draft = dir.join(".draft");
    fs::write(&draft, serde_json::to_string_pretty(theme)?)?;
    fs::rename(draft, file.unwrap_or_else(|| free_path(dir, &theme.key())))
}

#[derive(Default)]
struct Own {
    looked: Option<Instant>,
    seen: Vec<ThemeFile>,
    files: Vec<(PathBuf, Look)>,
    /// What the deck in front carries, as it was read. `None` before the first look.
    tag: Option<String>,
    deck: Vec<Look>,
    menu: Vec<Look>,
    /// What each place showed when PowerPoint last asked for its name.
    shown: BTreeMap<String, Look>,
    /// The themes the user was told about: there is no room for them in the menu.
    left_out: BTreeSet<Look>,
    /// A deck with own themes was in front since the start, or one was picked.
    is_used: bool,
    /// The deck that was last looked through for themes, and the own themes each slide held (`None` if unreadable).
    scanned: (String, BTreeMap<u32, Option<BTreeSet<Look>>>),
    /// The theme the user was asked about, as one of its name is there already, and the file of that one.
    asked: Option<(Theme, Option<PathBuf>)>,
}

thread_local! {
    static OWN: RefCell<Own> = RefCell::default();
}

impl Own {
    /// Takes in what changed in the folder and in the deck in front. Returns what to tell the user, and whether the menu
    /// is another one now.
    fn follow(&mut self, tag: &str, dir: &Path) -> (Vec<HostError>, bool) {
        let is_same_deck = self.tag.as_deref() == Some(tag);
        let is_soon = self.looked.is_some_and(|look| look.elapsed() < PAUSE);
        if is_same_deck && is_soon {
            return Default::default();
        }
        let mut told = Vec::new();
        if !is_soon {
            self.looked = Some(Instant::now());
            let seen = theme_files(dir);
            if seen == self.seen && is_same_deck {
                return Default::default();
            }
            let (files, broken) = read_files(&seen);
            let news: Vec<String> = broken.into_iter().filter(|(file, _)| !self.seen.contains(file)).map(|(_, why)| why).collect();
            if !news.is_empty() {
                told.push(HostError::Hint(news.join(" ")));
            }
            (self.files, self.seen) = (files, seen);
        }
        if !is_same_deck {
            (self.deck, self.tag) = (deck_themes(tag), Some(tag.into()));
            self.is_used |= !tag.is_empty();
        }
        let (menu, left_out) = in_menu(&self.files.iter().map(|(_, look)| *look).collect::<Vec<_>>(), &self.deck);
        if left_out.iter().any(|look| !self.left_out.contains(look)) {
            let names: Vec<String> = left_out.iter().map(|look| format!("“{}”", look.style().name)).collect();
            told.push(HostError::Hint(format!("The menu has room for {PLACES} themes of your own. Not in it: {}.", names.join(", "))));
        }
        self.left_out.extend(left_out);
        let is_new = menu != self.menu;
        self.menu = menu;
        (told, is_new)
    }

    /// The theme of this name and its file, if it has one here.
    fn named(&self, name: &str) -> Option<(Option<&Path>, Look)> {
        let file = self.files.iter().find(|(_, look)| key(*look) == name).map(|(path, look)| (Some(path.as_path()), *look));
        file.or_else(|| self.deck.iter().find(|look| key(**look) == name).map(|look| (None, *look)))
    }

    /// What to write, and over which file. Keep Both takes the next free name: "Acme 2".
    fn answered(&self, (theme, file): (Theme, Option<PathBuf>), is_replace: bool) -> (Theme, Option<PathBuf>) {
        if is_replace {
            return (theme, file);
        }
        let named = |i: i32| {
            let end = format!(" {i}");
            Theme { name: theme.name.chars().take(MOST_LETTERS - end.len()).collect::<String>() + &end, ..theme.clone() }
        };
        ((2..).map(named).find(|theme| self.named(&theme.key()).is_none()).unwrap_or(theme), None)
    }
}

/// The own theme that stands at this place of the menu, if any.
pub(crate) fn at_place(id: &str) -> Option<Look> {
    let place: usize = id.strip_prefix("ccLookOwn_")?.parse().ok()?;
    OWN.with_borrow(|own| own.menu.get(place.checked_sub(1)?).copied())
}

/// Its name, for the menu, where one `&` marks a key and two are the sign.
pub(crate) fn label(id: &str) -> Option<String> {
    let look = at_place(id)?;
    OWN.with_borrow_mut(|own| own.shown.insert(id.into(), look));
    Some(look.style().name.replace('&', "&&"))
}

/// The theme the user saw at this place and picked. Another one may stand there by now.
pub(crate) fn shown(id: &str) -> Option<Look> {
    OWN.with_borrow_mut(|own| {
        own.is_used = true;
        own.shown.get(id).copied()
    })
}

/// Another theme may be used on every slide now, and one not any more.
pub(crate) fn look_at_all_slides() {
    OWN.with_borrow_mut(|own| own.scanned = Default::default());
}

/// Clears cached themes and slide scans when the add-in unloads.
pub(crate) fn reset() {
    OWN.with_borrow_mut(|own| *own = Own::default());
}

impl MacPowerPointHost {
    /// Makes the themes of the folder and of the deck in front known. Asked all the time, so it compares before it works.
    pub(crate) fn follow_themes(&self) {
        let Ok(tag) = self.read_presentation_tag(TAG_THEMES) else { return };
        let (told, is_new) = OWN.with_borrow_mut(|own| own.follow(tag.as_deref().unwrap_or_default(), &FOLDER));
        if is_new {
            crate::redraw_ribbon();
        }
        told.iter().for_each(|err| crate::tell("themes", err));
    }

    /// Puts the own themes in use into the deck, and takes out those that are not. The last thing in every edit, so it
    /// belongs to the same undo step.
    pub(crate) fn carry_themes(&self) -> Result<(), HostError> {
        if !OWN.with_borrow(|own| own.is_used) {
            return Ok(());
        }
        let Some(there) = carried(&self.read_presentation_tag(TAG_THEMES)?.unwrap_or_default()) else { return Ok(()) };
        let mut used: BTreeSet<Look> = self.read_presentation_tag(TAG_PRES_SETTINGS)?.and_then(|settings| own_look(&settings)).into_iter().collect();
        if there.is_empty() && used.is_empty() && OWN.with_borrow(|own| own.files.is_empty() && own.deck.is_empty()) {
            return Ok(());
        }
        let (deck, slides) = (self.deck_path()?, self.slides()?);
        let now = self.current_slide().ok().and_then(|slide| slide.get_u32("SlideID").ok());
        let mut cached = OWN.with_borrow(|own| if own.scanned.0 == deck { own.scanned.1.clone() } else { BTreeMap::new() });
        let live: BTreeSet<u32> = slides.iter().map(|(id, _)| *id).collect();
        cached.retain(|id, _| live.contains(id));
        for (id, slide) in &slides {
            if Some(*id) == now || !cached.contains_key(id) {
                cached.insert(*id, self.own_looks_on(*id, slide).ok());
            }
        }
        for looks in cached.values() {
            match looks {
                Some(looks) => used.extend(looks.iter().copied()),
                // Then any of them may be used on it.
                None => used.extend(there.keys().filter_map(|id| own_look(id))),
            }
        }
        if let Some(themes) = to_carry(&there, &used) {
            self.write_presentation_tag(TAG_THEMES, &json!(themes).to_string())?;
        }
        OWN.with_borrow_mut(|own| own.scanned = (deck, cached));
        Ok(())
    }

    fn own_looks_on(&self, slide_id: u32, slide: &ComDispatch) -> Result<BTreeSet<Look>, HostError> {
        let charts = self.read_slide_package(slide_id)?.map(|package| package.model.objects).unwrap_or_default();
        let mut tags: Vec<String> = charts.iter().filter_map(|chart| Some(chart.chart_config.as_ref()?.get("look")?.as_str()?.into())).collect();
        tags.extend(self.tag_on(slide, TAG_SECTION));
        let mut shapes = self.items(&slide.get_dispatch("Shapes")?)?;
        let grouped: Vec<ComDispatch> = shapes.iter().filter_map(|s| self.items(&s.get_dispatch("GroupItems").ok()?).ok()).flatten().collect();
        shapes.extend(grouped);
        let keys = [TAG_PART, TAG_CELL, crate::figures::TAG_FIGURE];
        tags.extend(shapes.iter().flat_map(|shape| keys.map(|key| self.tag_on(shape, key))).flatten());
        Ok(tags.iter().filter_map(|tag| own_look(tag)).collect())
    }

    pub(crate) fn theme_dialog(&self) -> Dialog {
        dialog(&entries(self.deck_look()), ABOUT.into())
    }

    /// Writes the theme that was entered and puts the deck in it, or asks again.
    pub(crate) fn make_theme(&self, answer: &Answer) -> Result<(), HostError> {
        let theme = match entered(&answer.values) {
            Ok(theme) => theme,
            Err(why) => {
                overlay_bridge::show_dialog(&dialog(&answer.values, why));
                return Ok(());
            }
        };
        let there = OWN.with_borrow(|own| own.named(&theme.key()).map(|(path, look)| (path.map(Path::to_path_buf), look)));
        let (file, old) = there.map_or((None, None), |(path, look)| (path, Some(look).filter(|old| old.theme() != Some(&theme))));
        if let Some(old) = old {
            overlay_bridge::show_dialog(&replace_question(old, &theme));
            OWN.with_borrow_mut(|own| own.asked = Some((theme, file)));
            return Ok(());
        }
        self.use_theme(&theme, file)
    }

    /// Keep Both, or Replace.
    pub(crate) fn replace_theme(&self, answer: &Answer) -> Result<(), HostError> {
        let answered = OWN.with_borrow_mut(|own| own.asked.take().map(|asked| own.answered(asked, answer.is_other)));
        answered.map_or(Ok(()), |(theme, file)| self.use_theme(&theme, file))
    }

    fn use_theme(&self, theme: &Theme, file: Option<PathBuf>) -> Result<(), HostError> {
        save(theme, file, &FOLDER).map_err(|err| {
            write_log_line(&format!("event=save_theme_err err=\"{err}\""));
            HostError::Unsupported("The theme could not be saved. Check that the disk has room and that you may write in the themes folder.".into())
        })?;
        OWN.with_borrow_mut(|own| (own.looked, own.is_used) = (None, true));
        self.set_look(theme.add(), true)
    }

    pub(crate) fn open_themes_folder(&self) -> Result<(), HostError> {
        let _ = fs::create_dir_all(&*FOLDER);
        if overlay_bridge::open_file(&FOLDER) { Ok(()) } else { Err(HostError::Unsupported("The themes folder could not be opened. Open PowerPoint again, then try once more.".into())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn json(name: &str) -> String {
        format!(r##"{{"name":"{name}","ground":"#FFFFFF","ink":"#111111","accent":"#7A3EF0","series":["#7A3EF0","#12263F"]}}"##)
    }

    fn theme(name: &str) -> Theme {
        read_theme(&json(name)).unwrap()
    }

    fn names(looks: &[Look]) -> Vec<&str> {
        looks.iter().map(|look| look.style().name.as_str()).collect()
    }

    /// As it stands in a deck.
    fn tag(themes: &[Theme]) -> String {
        serde_json::to_string(&themes.iter().map(|theme| (theme.id(), theme)).collect::<BTreeMap<_, _>>()).unwrap()
    }

    fn test_folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cc-themes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_theme_that_cannot_be_used_says_why_in_plain_words() {
        let line = |word: &str, value: &str| json("Acme").replace(",\"ink\"", &format!(",\n\"{word}\":{value},\"ink\""));
        let long = "x".repeat(41);
        for (file, why) in [
            (json("Acme").replace("#7A3EF0\",\"series", "red\",\"series"), "“red” is not a color. Colors look like #1A2B3C. Look at line 1."),
            (json("Acme").replace("accent", "acent"), "“acent” is not a word for themes. Check how it is written. Look at line 1."),
            (line("gain", "\"blue\""), "“blue” is not a color. Colors look like #1A2B3C. Look at line 2."),
            (json("Acme").replace("\"name\":\"Acme\",", ""), "“name” is missing. Every theme needs name, ground, ink, accent and series."),
            (json("Acme").replace("\"ink\"", "“ink”"), "A comma, a bracket or a straight quote (\") is missing or one too many. Look at line 1."),
            (String::new(), "A comma, a bracket or a straight quote (\") is missing or one too many. Look at line 1."),
            (line("pattern", "\"stripes\""), "“stripes” does not fit there. Look at line 2."),
            (line("split", "[\"#7A3EF0\"]"), "Something does not fit there. Look at line 2."),
            (json("house!"), "“house!” is the name of a theme that is built in. Choose another name."),
            (json("!?"), "The name needs a letter or a number."),
            (json(&long), "The name can have up to 40 letters and no line breaks."),
            (line("font", "\"\""), "The name of a font is missing or too long."),
            (json("Acme").replace("\"#7A3EF0\",\"#12263F\"", ""), "The series need 1 to 12 colors."),
        ] {
            assert_eq!(read_theme(&file).unwrap_err(), why, "{file}");
        }
        assert_eq!(theme("Acme").key(), "acme");
        assert!(read_theme(&format!("\u{feff}{}", json("Acme"))).is_ok(), "some editors start a file with a mark");
    }

    #[test]
    fn a_broken_file_is_named_once_and_stops_no_other() {
        let dir = test_folder("broken");
        let mut own = Own::default();
        assert!(own.follow("", &dir.join("not there")).0.is_empty());
        own.looked = None;
        for (file, text) in [("a.json", json("Zeta")), ("b.json", json("Acme").replace("accent", "acent")), ("c.json", json("ZETA")), ("d.json", json("Beta")), ("notes.txt", "x".into()), (".d.json", "x".into())] {
            fs::write(dir.join(file), text).unwrap();
        }
        let (told, is_new) = own.follow("", &dir);
        assert_eq!((names(&own.menu), is_new), (vec!["Beta", "Zeta"], true));
        let [HostError::Hint(text)] = &told[..] else { panic!("goes away by itself: {told:?}") };
        assert_eq!(
            text,
            "“b.json” cannot be used as a theme. “acent” is not a word for themes. Check how it is written. Look at line 1. \
             “c.json” cannot be used as a theme. “a.json” holds a theme of the same name. Give one of them another name."
        );
        fs::write(dir.join("e.json"), json("Gamma")).unwrap();
        let (told, is_new) = own.follow("", &dir);
        assert!(told.is_empty() && !is_new, "not looked at all the time");
        own.looked = None;
        let (told, is_new) = own.follow("", &dir);
        assert!(told.is_empty() && is_new, "said once is enough: {told:?}");
        assert_eq!(names(&own.menu), ["Beta", "Gamma", "Zeta"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_deck_brings_its_themes_and_takes_them_along() {
        let dir = test_folder("decks");
        fs::write(dir.join("mine.json"), json("Mine")).unwrap();
        let (first, second) = (tag(&[theme("Client One")]), tag(&[theme("Client Two")]));
        let look = theme("Client One").id();
        assert!(!Look::from_id(&look).is_known());
        let mut own = Own::default();
        own.follow(&first, &dir);
        assert_eq!(names(&own.menu), ["Mine", "Client One"]);
        assert!(Look::from_id(&look).is_known(), "before anything is drawn");
        assert!(own.follow(&second, &dir).1);
        assert_eq!(names(&own.menu), ["Mine", "Client Two"]);
        assert!(!own.follow(&second, &dir).1);
        assert!(own.follow("", &dir).1);
        assert_eq!(names(&own.menu), ["Mine"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_stranger_put_into_a_deck_is_held_to_limits() {
        let many: Vec<Theme> = (0..40).map(|i| theme(&format!("Theme {i}"))).collect();
        assert_eq!(deck_themes(&tag(&many)).len(), PLACES);
        let good = json("Good");
        let bad = [json(&"x".repeat(41)), json("A\\u0007"), json("Font").replace("\"ink\"", &format!("\"font\":\"{}\",\"ink\"", "x".repeat(61))), "7".into()];
        let colors = json("Colors").replace("[\"", &format!("[{}\"", "\"#111111\",".repeat(12)));
        let entries: Vec<String> = bad.iter().chain([&colors]).enumerate().map(|(i, theme)| format!("\"bad_0000000{i}\":{theme}")).collect();
        let whole = format!("{{{},\"no id\":{good},\"good_12345678\":{good}}}", entries.join(","));
        assert_eq!(names(&deck_themes(&whole)), ["Good"]);
        assert!(deck_themes("rubbish").is_empty() && deck_themes("").is_empty());
        assert!(deck_themes(&format!("{whole}{}", " ".repeat(1 << 16))).is_empty(), "far too long");
    }

    #[test]
    fn what_a_newer_version_wrote_is_used_as_far_as_it_is_understood_and_never_lost() {
        let newer = json("Newer").replace("\"ink\"", "\"glow\":[1,{\"far\":2}],\"ink\"");
        let strange = json("Strange").replace("\"ink\"", "\"pattern\":\"waves\",\"ink\"");
        let slate = json("Slate");
        let tag = format!(r#"{{"newer_0000000a":{newer},"strange_0000000b":{strange},"slate_0000000c":{slate}}}"#);
        let known = deck_themes(&tag);
        assert_eq!(names(&known), ["Newer", "Slate"], "a theme of ours may have come later under the same name");
        assert_eq!(known[0].id(), "newer_0000000a", "what is drawn in it finds it");
        let there = carried(&tag).unwrap();
        let used = known.iter().copied().chain([theme("Another").add()]).collect();
        let written = to_carry(&there, &used).unwrap();
        assert!(there.iter().all(|(id, theme)| written.get(id) == Some(theme)) && written.len() == 4, "{written:?}");
        let left: Vec<String> = to_carry(&there, &BTreeSet::new()).unwrap().into_keys().collect();
        assert_eq!(left, ["strange_0000000b"], "nobody here can tell whether it is used");
        assert_eq!((carried("[1]"), carried("").map(|all| all.len())), (None, Some(0)), "another form is not written over");
    }

    #[test]
    fn the_menu_has_one_place_for_each_name_and_always_those_of_the_deck() {
        let look = |name: &str| theme(name).add();
        let older = Theme { ink: cc_charts::style::Rgb(0), ..theme("Acme") }.add();
        let (menu, left_out) = in_menu(&[look("Zeta"), look("Acme")], &[older, look("Client"), look("client")]);
        assert_eq!((names(&menu), left_out.len()), (vec!["Acme", "Zeta", "Client"], 0));
        assert_eq!(menu[0], look("Acme"), "the file may have been changed since");
        let files: Vec<Look> = (10..23).map(|i| look(&format!("Theme {i}"))).collect();
        let (menu, left_out) = in_menu(&files, &[look("Client")]);
        assert_eq!((menu.len(), names(&menu)[11], names(&left_out)), (PLACES, "Client", vec!["Theme 21", "Theme 22"]));
        let (menu, left_out) = in_menu(&files, &[files[12]]);
        assert_eq!((names(&menu)[11], names(&left_out)), ("Theme 22", vec!["Theme 21"]), "the deck is in it");
    }

    #[test]
    fn too_many_themes_are_told_once() {
        let dir = test_folder("many");
        (10..23).for_each(|i| fs::write(dir.join(format!("{i}.json")), json(&format!("Theme {i}"))).unwrap());
        let mut own = Own::default();
        assert_eq!(own.follow("", &dir).0, [HostError::Hint("The menu has room for 12 themes of your own. Not in it: “Theme 22”.".into())]);
        own.looked = None;
        assert!(own.follow("", &dir).0.is_empty());
        let client = tag(&[theme("Client Three")]);
        assert_eq!(own.follow(&client, &dir).0.len(), 1, "one more has to go");
        assert!([client.as_str(), "", &client, ""].iter().all(|deck| own.follow(deck, &dir).0.is_empty()), "back and forth between two decks");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_deck_carries_the_own_themes_that_are_used_in_it_and_no_others() {
        let [acme, beta] = ["Acme", "Beta"].map(|name| theme(name).add());
        assert_eq!(own_look(&format!(r#"{{"part":"source","look":"{}"}}"#, acme.id())), Some(acme), "a part or a box");
        assert_eq!(own_look(&format!(r#"{{"active_theme_id":"{}"}}"#, acme.id())), Some(acme), "the deck");
        assert_eq!(own_look(acme.id()), Some(acme), "a section slide or a chart");
        for other in [r#"{"part":"source","look":"forest"}"#, r#"{"active_theme_id":"consulting-navy"}"#, "deep_blue", r#"{"grid":"g1"}"#, "UEsDBBQ", "7"] {
            assert_eq!(own_look(other), None, "{other}");
        }
        let used = |looks: &[Look]| looks.iter().copied().collect::<BTreeSet<_>>();
        let there = carried(&tag(&[theme("Acme")])).unwrap();
        let ids = |looks: &[Look]| to_carry(&there, &used(looks)).map(|themes| themes.into_keys().collect::<Vec<_>>());
        assert_eq!(ids(&[acme]), None, "nothing to write");
        assert_eq!(ids(&[acme, beta]), Some(vec![acme.id().into(), beta.id().into()]));
        assert_eq!(ids(&[beta]), Some(vec![beta.id().into()]), "the name of another client does not travel along");
        assert_eq!(ids(&[]), Some(Vec::new()));
        assert_eq!(ids(&[acme, Look::from_id("lost_12345678")]), None, "nobody knows its values");
        let written = to_carry(&BTreeMap::new(), &used(&[acme])).unwrap();
        assert_eq!(serde_json::to_string(&written).unwrap().len(), tag(&[theme("Acme")]).len());
        assert_eq!(deck_themes(&serde_json::to_string(&written).unwrap()), [acme]);
    }

    #[test]
    fn a_click_means_the_theme_that_was_shown_even_if_another_deck_came_to_the_front() {
        let dir = test_folder("click");
        let id = c"ccLookOwn_1";
        let follow = |tag: &str| OWN.with_borrow_mut(|own| own.follow(tag, &dir));
        let label = |room: i32| {
            let mut units = [0; 80];
            let count = crate::cc_ppt_ribbon_label(id.as_ptr(), units.as_mut_ptr(), room);
            (count, String::from_utf16_lossy(&units))
        };
        assert_eq!(shown("ccLookOwn_1"), None);
        let first = Theme { name: "Größe & Ω 🚀".into(), ..theme("First") };
        follow(&tag(&[first.clone()]));
        assert_eq!(crate::cc_ppt_ribbon_visible(id.as_ptr()), 1);
        assert_eq!(label(80), (13, format!("Größe && Ω 🚀{}", "\0".repeat(67))));
        follow(&tag(&[theme("Second")]));
        assert_eq!((at_place("ccLookOwn_1"), shown("ccLookOwn_1")), (Some(theme("Second").add()), Some(first.add())));
        assert_eq!((label(3).0, label(0).0, shown("ccLookOwn_1")), (3, 0, Some(theme("Second").add())), "never more than there is room for");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_dialog_starts_with_the_theme_in_use_and_checks_what_is_entered() {
        let house = entries(Look::HOUSE);
        let theme = entered(&house).unwrap();
        let written = Look::HOUSE.theme().unwrap();
        assert_eq!((theme.name.as_str(), theme.ground, &theme.series), ("My House", written.ground, &written.series));
        assert_eq!((theme.font.as_deref(), theme.font_title.as_deref()), (Some("Aptos"), written.font_title.as_deref()));
        assert_eq!(house["series"].split(", ").count(), written.series.len());
        assert_eq!(entries(theme.add())["name"], "My House", "an own theme keeps its name, to be changed");
        let with = |key: &str, value: &str| {
            let mut values = house.clone();
            values.insert(key.into(), value.into());
            entered(&values)
        };
        assert_eq!(with("series", "#0B7F70 , 12263F,").unwrap().series.len(), 2, "written a bit loosely");
        assert_eq!(with("ink", "black").unwrap_err(), "“black” is not a color. Colors look like #1A2B3C.");
        assert_eq!(with("name", "Forest").unwrap_err(), "“Forest” is the name of a theme that is built in. Choose another name.");
        assert_eq!(with("series", " ").unwrap_err(), "The series need 1 to 12 colors.");
        assert!(!has_more(theme.add()) && !has_more(self::theme("Acme").add()));
        assert!(has_more(Theme { gain: Some(theme.ink), ..theme }.add()), "what only stands in the file would be lost");
    }

    #[test]
    fn a_value_that_is_no_color_says_why_at_its_field() {
        let house = entries(Look::HOUSE);
        let fields = |changes: &[(&str, &str)]| {
            let mut values = house.clone();
            values.extend(changes.iter().map(|(key, value)| (key.to_string(), value.to_string())));
            dialog(&values, String::new()).fields
        };
        let good = fields(&[("ground", " f6f8fb"), ("series", "#0B7F70 , 12263F,")]);
        assert_eq!(good.iter().map(|field| field.kind).collect::<Vec<_>>(), ["", "color", "color", "color", "colors", "font", "font"]);
        assert!(good.iter().all(|field| field.why.is_empty()), "written a bit loosely");
        let wrong = fields(&[("name", "red"), ("ink", "black"), ("accent", ""), ("series", "#0B7F70, red, #12, 12263F")]);
        assert_eq!(
            wrong.iter().map(|field| field.why.as_str()).collect::<Vec<_>>(),
            ["", "", "“black” is not a color. Colors look like #1A2B3C.", "“” is not a color. Colors look like #1A2B3C.", "“red” is not a color. “#12” is not a color. Colors look like #1A2B3C.", "", ""]
        );
        assert_eq!(wrong[4].value, "#0B7F70, red, #12, 12263F", "what was typed stays");
    }

    #[test]
    fn keep_both_never_writes_over_a_file() {
        let dir = test_folder("both");
        for (file, text) in [("acme.json", json("Acme")), ("mine.json", json("ACME 2")), ("acme_3.json", "half written by hand".into())] {
            fs::write(dir.join(file), text).unwrap();
        }
        let mut own = Own::default();
        own.follow(&tag(&[theme("Acme 4")]), &dir);
        let there = || theme_files(&dir).into_iter().map(|(path, ..)| (path.clone(), fs::read_to_string(path).unwrap())).collect::<BTreeMap<_, _>>();
        let before = there();
        let new = || (Theme { ink: cc_charts::style::Rgb(0), ..theme("Acme") }, Some(dir.join("acme.json")));

        let (kept, file) = own.answered(new(), false);
        assert_eq!((kept.name.as_str(), kept.ink, &file), ("Acme 3", new().0.ink, &None), "one theme is called “ACME 2”");
        save(&kept, file, &dir).unwrap();
        let after = there();
        assert!(before.iter().all(|(path, text)| after.get(path) == Some(text)) && after.len() == 4, "{after:?}");
        assert_eq!(read_theme(&after[&dir.join("acme_3-2.json")]), Ok(kept), "that name was free, its file was not");
        own.looked = None;
        own.follow(&tag(&[theme("Acme 4")]), &dir);
        assert_eq!(own.answered(new(), false).0.name, "Acme 5", "the deck in front brings one of its own");
        assert_eq!(own.answered(new(), true), new(), "Replace takes the place of the one that was asked about");
        let long = Theme { name: "x".repeat(40), ..theme("Acme") };
        assert_eq!(own.answered((long, None), false).0.name, format!("{} 2", "x".repeat(38)), "or its file could not be read again");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_name_that_is_there_is_a_question_of_its_own() {
        let old = Theme { gain: Some(cc_charts::style::Rgb(0x00AA00)), ..theme("Acme") };
        let question = replace_question(old.add(), &Theme { ink: cc_charts::style::Rgb(0x2A1420), ..theme("ACME") });
        assert_eq!((question.id, question.ok, question.also, question.fields.len()), ("replace_theme", "Keep Both", "Replace", 0), "Return does what can be taken back");
        assert_eq!((question.ask, question.words["name"].as_str()), ("Replace your theme “{name}”? Undo does not bring the old one back.", "Acme"));
        assert_eq!(question.text, "Replace also loses the values of the old one that are not shown here.");
        assert_eq!(
            json!(question.colors),
            json!([
                { "label": "Now", "colors": ["#FFFFFF", "#111111", "#7A3EF0", "#7A3EF0", "#12263F"] },
                { "label": "New", "colors": ["#FFFFFF", "#2A1420", "#7A3EF0", "#7A3EF0", "#12263F"] },
            ])
        );
        assert_eq!(replace_question(theme("Acme").add(), &theme("Acme")).text, "");
    }

    #[test]
    fn a_new_theme_never_writes_over_a_file_that_is_not_its_own() {
        let dir = test_folder("names");
        assert_eq!(free_path(&dir, "acme"), dir.join("acme.json"));
        fs::write(dir.join("acme.json"), "half written by hand").unwrap();
        assert_eq!(free_path(&dir, "acme"), dir.join("acme-2.json"));
        fs::write(dir.join("mine.json"), json("Acme")).unwrap();
        let mut own = Own::default();
        own.follow("", &dir);
        assert_eq!(own.named("acme"), Some((Some(dir.join("mine.json").as_path()), theme("Acme").add())), "replaced where it is");
        save(&theme("Acme"), None, &dir).unwrap();
        assert_eq!(read_theme(&fs::read_to_string(dir.join("acme-2.json")).unwrap()), Ok(theme("Acme")));
        assert_eq!(fs::read_to_string(dir.join("acme.json")).unwrap(), "half written by hand");
        save(&Theme { series: vec![theme("Acme").ink], ..theme("Acme") }, Some(dir.join("mine.json")), &dir).unwrap();
        assert_eq!(read_theme(&fs::read_to_string(dir.join("mine.json")).unwrap()).unwrap().series.len(), 1);
        assert_eq!(theme_files(&dir).len(), 3, "nothing else is left behind");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn deleted_client_theme_is_removed_from_multi_slide_deck() {
        use crate::host::spare::tests::{host, Deck, Shape, Slide, DECK};

        let acme = theme("Acme").add();
        let beta = theme("Beta").add();
        let mut s1 = Slide { id: 256, ..Default::default() };
        s1.shapes.push(Shape {
            key: 10,
            tags: vec![(TAG_PART.into(), format!(r#"{{"part":"source","look":"{}"}}"#, acme.id()))],
            ..Default::default()
        });
        let mut s2 = Slide { id: 257, ..Default::default() };
        s2.shapes.push(Shape {
            key: 20,
            tags: vec![(TAG_PART.into(), format!(r#"{{"part":"source","look":"{}"}}"#, beta.id()))],
            ..Default::default()
        });
        let tags = vec![(TAG_THEMES.into(), tag(&[theme("Acme"), theme("Beta")]))];
        DECK.set(Deck { path: "/Multi.pptx".into(), slides: vec![s1, s2], tags, ..Default::default() });
        OWN.with_borrow_mut(|own| {
            own.is_used = true;
            own.scanned = Default::default();
        });

        let h = host();
        // First scan caches both slides and keeps both client themes.
        h.carry_themes().unwrap();
        let carried_now = || DECK.with_borrow(|d| d.tags.iter().find(|(k, _)| k == TAG_THEMES).map(|(_, v)| v.clone()).unwrap_or_default());
        assert!(carried_now().contains("Acme") && carried_now().contains("Beta"));

        // Removing the shape using Acme on slide 1 (while slide 2 remains) must drop Acme from CC_THEMES.
        DECK.with_borrow_mut(|d| d.slides[0].shapes.clear());
        h.carry_themes().unwrap();
        assert!(!carried_now().contains("Acme"), "deleted client theme leaked: {}", carried_now());
        assert!(carried_now().contains("Beta"), "used client theme must remain: {}", carried_now());

        // Deleting slide 2 (which held Beta) must drop Beta as well.
        DECK.with_borrow_mut(|d| d.slides.remove(1));
        h.carry_themes().unwrap();
        assert!(!carried_now().contains("Beta"), "deleted slide's client theme leaked: {}", carried_now());
    }
}
