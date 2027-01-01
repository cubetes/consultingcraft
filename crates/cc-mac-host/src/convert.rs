//! Converting think-cell charts: what the panel is told and answered. The panel's side is `Convert.swift`.

use crate::chart_host::parse_model_from_obj;
use crate::com::{ComDispatch, ComVariant};
use crate::dialog::Dialog;
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::overlay_bridge::{self, Sign};
use crate::{arrange, export, hint, write_log_line};
use cc_charts::sequence::SequenceChartKind;
use cc_charts::thinkcell_read::{self, Converted, Found, TAG_ORIGINALS};
use cc_core::ooxml::THINKCELL_TAG;
use cc_office_com::{HostError, OfficeHost, SelectionSnapshot};
use cc_ooxml::persistence::SlideContainerPackage;
use cc_ooxml::{base64_encode, TAG_ELEMENT_ID};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::LazyLock;

static RUN_SEQ: AtomicU64 = AtomicU64::new(1);

/// A safe filename stem for temp copies: strips path separators, control chars, and traversal dots.
fn safe_file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() { "Deck".into() } else { trimmed.into() }
}

fn next_run_token() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().map_or(0, |since| since.as_millis()),
        RUN_SEQ.fetch_add(1, Ordering::Relaxed),
    )
}

/// Which decks were asked about.
pub(crate) static ASKED: LazyLock<PathBuf> = LazyLock::new(|| crate::our_folder().unwrap_or_default().join("Convert/asked.json"));

/// The tag of a deck that we made by converting, with a number of its own: it is never asked about by itself.
const TAG_CONVERTED: &str = "CC_CONVERTED";
/// How wide the pictures of the old slides are, in pixels.
const ORIGINAL_WIDTH: f64 = 1920.0;

enum Reading {
    /// A deck without a file here is only read when somebody asks.
    Unread,
    Running(Receiver<Option<Vec<Found>>>),
    Read(Vec<Found>),
}

struct Open {
    number: u32,
    path: String,
    reading: Reading,
    is_left_alone: bool,
    /// The question stands: `true` when somebody asked for it.
    ask: Option<bool>,
    /// It was settled whether the question comes by itself.
    is_settled: bool,
    /// The result of converting into it, until somebody has heard it.
    made: Option<Value>,
    originals: Vec<Original>,
    /// The number in its tag, to know it again when it is saved under a name of its own.
    token: Option<String>,
    /// The charts that were converted on their slide: the slide, and the old shape with the numbers.
    done_here: Vec<(u32, u32)>,
}

/// How a converted chart looked: the picture of its old slide, and where on it the chart was.
struct Original {
    slide_id: u32,
    element_id: String,
    png: PathBuf,
    rect: [f64; 4],
    size: [f64; 2],
}

/// A converted chart on the slide in view, with the cells that are still marked.
pub(crate) struct OnSlide {
    slide_id: u32,
    shape_id: u32,
    element_id: String,
    guessed: usize,
}

#[derive(Default)]
struct Decks {
    open: Vec<Open>,
    last_number: u32,
    front: String,
    /// What the question about one chart or one slide is about: the slide, the charts, and how many stay there.
    here: Option<(u32, Vec<String>, usize)>,
}

thread_local! {
    static DECKS: RefCell<Decks> = RefCell::default();
}

/// Beside the work: a large deck takes a moment.
// lean: a deck in the cloud has no file to read, so it is not asked about by itself; `Whole Deck…` will read it.
fn read_beside(path: &str) -> Reading {
    if !path.starts_with('/') {
        return Reading::Unread;
    }
    let (send, receive) = channel();
    let path = path.to_string();
    std::thread::spawn(move || send.send(std::fs::read(path).ok().and_then(|bytes| thinkcell_read::charts(&bytes).ok())));
    Reading::Running(receive)
}

impl Open {
    fn arrive(&mut self) {
        let Reading::Running(running) = &self.reading else { return };
        match running.try_recv() {
            Ok(Some(charts)) => self.reading = Reading::Read(charts),
            Ok(None) | Err(TryRecvError::Disconnected) => self.reading = Reading::Unread,
            Err(TryRecvError::Empty) => {}
        }
    }
}

/// The deck with this path, which gets a number and is read when it is new.
fn with_deck<T>(path: &str, is_left_alone: impl FnOnce() -> bool, f: impl FnOnce(&mut Open) -> T) -> T {
    DECKS.with_borrow_mut(|decks| {
        let at = decks.open.iter().position(|deck| deck.path == path).unwrap_or_else(|| {
            decks.last_number += 1;
            let deck = Open {
                number: decks.last_number,
                path: path.into(),
                reading: read_beside(path),
                is_left_alone: is_left_alone(),
                ask: None,
                is_settled: false,
                made: None,
                originals: Vec::new(),
                token: None,
                done_here: Vec::new(),
            };
            decks.open.push(deck);
            decks.open.len() - 1
        });
        f(&mut decks.open[at])
    })
}

fn hashed(path: &str) -> String {
    // lean: a newer Rust may hash another way, and then people are asked once more.
    let mut hash = DefaultHasher::new();
    path.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// No file, or a broken one: nothing was asked.
fn asked_list(file: &Path) -> Vec<String> {
    let kept = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    kept.and_then(|kept| serde_json::from_value(kept["asked"].clone()).ok()).unwrap_or_default()
}

fn was_asked(file: &Path, path: &str) -> bool {
    asked_list(file).contains(&hashed(path))
}

fn keep_asked(file: &Path, path: &str) {
    if was_asked(file, path) {
        return;
    }
    let mut asked = asked_list(file);
    asked.push(hashed(path));
    let kept = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, json!({ "asked": asked }).to_string()));
    if let Err(err) = kept {
        crate::write_log_line(&format!("event=keep_asked_err err=\"{err}\""));
    }
}

fn kind_name(kind: SequenceChartKind) -> &'static str {
    use SequenceChartKind as Kind;
    match kind {
        Kind::StackedColumn => "Stacked column",
        Kind::StackedBar => "Stacked bar",
        Kind::Stacked100Column => "100% column",
        Kind::Stacked100Bar => "100% bar",
        Kind::ClusteredColumn => "Clustered column",
        Kind::ClusteredBar => "Clustered bar",
        Kind::Line => "Line",
        kind => kind.display_name(),
    }
}

fn name_of(title: &str) -> &str {
    if title.is_empty() {
        "Chart Without a Title"
    } else {
        title
    }
}

fn id_of(found: &Found) -> String {
    format!("{}-{}", found.slide_id, found.shape_id)
}

/// The chart that the selected shapes make up, or nothing to say about it while the deck is not read.
fn selected_of(reading: &Reading, slide_id: u32, ids: &[u32]) -> Option<Value> {
    let Reading::Read(charts) = reading else { return Some(json!({})) };
    let holds = |found: &&Found| ids.iter().all(|id| found.shapes.contains(id));
    let mut here = charts.iter().filter(|found| found.slide_id == slide_id).peekable();
    if here.peek().is_none() {
        // A copy of a slide keeps the ids of its shapes: the button, and no kind that could be wrong.
        return charts.iter().find(holds).map(|_| json!({}));
    }
    let found = here.find(holds)?;
    Some(match &found.chart {
        Ok(chart) => json!({ "kind": kind_name(chart.model.kind) }),
        Err(why) => json!({ "why": why }),
    })
}

/// The `convert` key of the scene, and `None` when the panel has nothing to show. `selected` is the slide and its
/// selected shapes, when all of them are think-cell's.
fn scene_of(path: &str, is_left_alone: impl FnOnce() -> bool, selected: Option<(u32, &[u32])>, on_slide: &[OnSlide], asked: &Path) -> Option<Value> {
    with_deck(path, is_left_alone, |deck| {
        deck.arrive();
        let mut shown = Map::new();
        if let Reading::Read(charts) = &deck.reading {
            let left: Vec<&Found> = charts.iter().filter(|found| !found.is_kept).collect();
            let good = left.iter().filter(|found| found.chart.is_ok()).count();
            if !deck.is_settled {
                deck.is_settled = true;
                if good > 0 && !deck.is_left_alone && !was_asked(asked, path) {
                    deck.ask = Some(false);
                    // At once: a deck that is closed without an answer is not asked about again.
                    keep_asked(asked, path);
                }
            }
            if let Some(by_hand) = deck.ask {
                shown.insert("ask".into(), json!({ "total": left.len(), "good": good, "by_hand": by_hand }));
            }
        }
        if let Some(made) = &deck.made {
            shown.insert("made".into(), made.clone());
        }
        if let Some(selected) = selected.and_then(|(slide_id, ids)| selected_of(&deck.reading, slide_id, ids)) {
            shown.insert("selected".into(), selected);
        }
        let badge = |chart: &OnSlide| {
            let has_original = deck.originals.iter().any(|one| one.slide_id == chart.slide_id && one.element_id == chart.element_id);
            (chart.guessed > 0 || has_original).then(|| json!({ "shape_id": chart.shape_id, "element_id": chart.element_id, "guessed": chart.guessed, "has_original": has_original }))
        };
        let badges: Vec<Value> = on_slide.iter().filter_map(badge).collect();
        if !badges.is_empty() {
            shown.insert("badges".into(), badges.into());
        }
        (!shown.is_empty()).then(|| {
            shown.insert("deck".into(), deck.number.into());
            Value::Object(shown)
        })
    })
}

/// A question about a deck that is not in front any more changes nothing.
fn answer_of(path: &str, question: &Value, _asked: &Path) -> Option<Value> {
    let (what, about) = question.as_object()?.iter().next()?;
    let number = about.as_u64().or_else(|| about["deck"].as_u64())?;
    DECKS.with_borrow_mut(|decks| {
        let deck = decks.open.iter_mut().find(|deck| deck.path == path && u64::from(deck.number) == number)?;
        match what.as_str() {
            "heard" => {
                deck.made = None;
                Some(json!({ "ok": true }))
            }
            "original" => {
                let id = about["element_id"].as_str()?;
                let one = deck.originals.iter().find(|one| one.element_id == id)?;
                let png = std::fs::read(&one.png).ok()?;
                Some(json!({ "png": base64_encode(&png), "rect": one.rect, "size": one.size }))
            }
            "no" => {
                if deck.ask.take() == Some(false) {
                    crate::note("They stay as they are, and you will not be asked again for this deck. For later, the command is under Charts in the tab.");
                }
                Some(json!({ "ok": true }))
            }
            _ => None,
        }
    })
}

/// A chart that was picked, and ours that takes its place.
struct Picked {
    slide: usize,
    slide_id: u32,
    name: String,
    /// The shape with its numbers, and all that it is made of on the slide.
    shape_id: u32,
    shapes: Vec<u32>,
    chart: Converted,
}

/// The slides in the order the next chart is looked for: from the one in view on, then those before it. The chart in the card
/// has no guessed names left by then, and a second one on its slide comes before those of the next.
fn slides_from(slides: &[u32], here: Option<u32>) -> Vec<u32> {
    let at = slides.iter().position(|id| Some(*id) == here).unwrap_or(0);
    [&slides[at..], &slides[..at]].concat()
}

/// What stands over a chart on its slide, from back to front, without the chart's own `parts`.
fn over_chart(stack: &[u32], chart: u32, parts: &[u32]) -> Vec<u32> {
    stack.iter().skip_while(|id| **id != chart).copied().filter(|id| !parts.contains(id)).collect()
}

/// Those that can be converted: all but originals that we kept on a copy of their slide, or those with these ids.
fn picked(found: Vec<Found>, ids: Option<&[String]>) -> Vec<Picked> {
    let pick = |found: Found| {
        let is_asked = ids.map_or(!found.is_kept, |ids| ids.contains(&id_of(&found)));
        let chart = found.chart.ok().filter(|_| is_asked)?;
        let name = name_of(&found.title).to_string();
        Some(Picked { slide: found.slide, slide_id: found.slide_id, name, shape_id: found.shape_id, shapes: found.shapes, chart })
    };
    found.into_iter().filter_map(pick).collect()
}

/// What the new deck says about how it was made. `total` is all think-cell charts that there were.
fn made_of(done: &[&Picked], failed: &[(usize, String)], total: usize) -> Value {
    json!({
        "charts": done.len(),
        "names": done.iter().map(|one| one.chart.guessed.len()).sum::<usize>(),
        "stayed": total - done.len() - failed.len(),
        "failed": failed.iter().map(|(slide, name)| json!({ "slide": slide, "name": name })).collect::<Vec<_>>(),
    })
}

/// What came of drawing: each picked chart that is done with its new id and frame, and those that failed.
#[derive(Default)]
struct Drawn<'a> {
    done: Vec<(&'a Picked, String, u32)>,
    failed: Vec<(usize, String)>,
    originals: Vec<Original>,
}

fn not_made(name: &str) -> HostError {
    hint(&format!("The new file could not be made. “{name}” is not touched."))
}

/// The charts of the slide that can be converted, or the one that holds all of `selected`: their ids, and how many stay.
fn about_here(found: &[Found], slide_id: u32, selected: Option<&[u32]>) -> Result<(Vec<String>, usize), HostError> {
    let is_asked = |found: &&Found| found.slide_id == slide_id && selected.is_none_or(|ids| !ids.is_empty() && ids.iter().all(|id| found.shapes.contains(id)));
    let asked: Vec<&Found> = found.iter().filter(is_asked).collect();
    let ids: Vec<String> = asked.iter().filter(|found| found.chart.is_ok()).map(|found| id_of(found)).collect();
    if ids.is_empty() {
        let why = asked.first().and_then(|found| found.chart.as_ref().err());
        let none = if selected.is_some() { "Select one think-cell chart first." } else { "There is no think-cell chart on this slide." };
        return Err(hint(why.map_or(none, String::as_str)));
    }
    let stay = asked.len() - ids.len();
    Ok((ids, stay))
}

pub(crate) fn here_dialog(count: usize) -> Dialog {
    let is_one = count == 1;
    Dialog {
        id: "convert_chart",
        title: "Convert to ConsultingCraft".into(),
        ok: "Convert",
        no: "Don’t Convert",
        ask: if is_one { "Convert **1 think-cell chart**?" } else { "Convert **{count} think-cell charts**?" },
        words: (!is_one).then(|| ("count", count.to_string())).into_iter().collect(),
        busy: "Converting",
        ..Dialog::default()
    }
}

/// `slide` is the number of the copy with the originals.
fn converted_note(done: usize, stayed: usize, slide: i32) -> String {
    if done == 1 && stayed == 0 {
        return format!("This chart is converted. The original is on slide {slide}.");
    }
    let are = if done == 1 { "chart is" } else { "charts are" };
    let stay = match stayed {
        0 => String::new(),
        1 => ", 1 stays as it was".into(),
        more => format!(", {more} stay as they were"),
    };
    format!("{done} {are} converted{stay}. The originals are on slide {slide}.")
}

fn ask_by_hand(path: &str, found: Vec<Found>, asked: &Path) {
    with_deck(path, || false, |deck| (deck.reading, deck.ask, deck.is_settled, deck.made) = (Reading::Read(found), Some(true), true, None));
    keep_asked(asked, path);
}

/// A closed deck, opened again, is another one.
/// Whether a chart that was converted on this slide is there again, after Undo. Said once.
fn is_back(path: &str, slide_id: u32, is_there: impl Fn(u32) -> bool) -> bool {
    DECKS.with_borrow_mut(|decks| {
        let Some(deck) = decks.open.iter_mut().find(|deck| deck.path == path) else { return false };
        let before = deck.done_here.len();
        deck.done_here.retain(|(slide, shape)| *slide != slide_id || !is_there(*shape));
        deck.done_here.len() < before
    })
}

fn forget() {
    DECKS.with_borrow_mut(|decks| (decks.open.clear(), decks.front.clear()));
}

impl MacPowerPointHost {
    pub(crate) fn convert_scene(&self, snap: &SelectionSnapshot, on_slide: &[OnSlide]) -> Option<Value> {
        let path = self.deck_path().ok()?;
        self.forget_closed_decks(&path);
        let is_there = |id: u32| snap.shapes.iter().any(|shape| shape.shape_id == id && arrange::tag(shape, THINKCELL_TAG).is_some());
        // lean: ⇧⌘Z after it is not noticed, and the count is one too high until the next converting.
        if is_back(&path, snap.active_slide_id, is_there) {
            let _ = self.charts_now().map(|found| self.remember_reading(found));
        }
        let selected = arrange::only_thinkcell(snap).then_some((snap.active_slide_id, &snap.selected_shape_ids[..]));
        // Neither a deck that we made, nor any deck while think-cell itself runs here.
        let is_left_alone = || self.read_presentation_tag(TAG_CONVERTED).ok().flatten().is_some() || self.has_thinkcell();
        scene_of(&path, is_left_alone, selected, on_slide, &ASKED)
    }

    /// Whether think-cell is loaded into this PowerPoint.
    // lean: found by its name among the add-ins, as its manual names them; never tried with it installed.
    fn has_thinkcell(&self) -> bool {
        let is_it = |addin: &ComDispatch| {
            let name = addin.get_string("Name").unwrap_or_default().to_lowercase();
            (name.contains("think") && name.contains("cell") || name.contains("tcaddin")) && addin.get_i32("Loaded").ok() != Some(0)
        };
        self.app.get_dispatch("AddIns").and_then(|all| self.items(&all)).is_ok_and(|all| all.iter().any(is_it))
    }

    /// The converted charts of the slide, out of what it keeps.
    pub(crate) fn converted_on(&self, pkg: &SlideContainerPackage, snap: &SelectionSnapshot) -> Vec<OnSlide> {
        let chart = |object: &cc_ooxml::persistence::TrackedObject| {
            let name = format!("{}_frame", object.element_id);
            let shape_id = snap.shapes.iter().find(|shape| shape.name == name)?.shape_id;
            let guessed = parse_model_from_obj(object)?.guessed.len();
            Some(OnSlide { slide_id: snap.active_slide_id, shape_id, element_id: object.element_id.clone(), guessed })
        };
        pkg.model.objects.iter().filter_map(chart).collect()
    }

    /// Looked at only when another deck comes to the front: one of the known ones may be gone then.
    fn forget_closed_decks(&self, front: &str) {
        if DECKS.with_borrow(|decks| decks.front == front) {
            return;
        }
        let Ok(all) = self.app.get_dispatch("Presentations").and_then(|all| self.items(&all)) else { return };
        let open: Vec<String> = all.iter().filter_map(|deck| deck.get_string("FullName").ok()).collect();
        let token = self.read_presentation_tag(TAG_CONVERTED).ok().flatten();
        DECKS.with_borrow_mut(|decks| {
            // Saved under a name of its own, a deck that we made is still that deck.
            let saved = decks.open.iter_mut().find(|deck| token.is_some() && deck.token == token && !open.contains(&deck.path));
            if let Some(deck) = saved {
                deck.path = front.into();
            }
            decks.open.retain(|deck| {
                let is_open = open.contains(&deck.path);
                if !is_open {
                    deck.originals.iter().for_each(|one| {
                        let _ = std::fs::remove_file(&one.png);
                        if let Some(dir) = one.png.parent() {
                            let _ = std::fs::remove_dir(dir);
                        }
                    });
                }
                is_open
            });
            decks.front = front.into();
        });
    }

    /// With no deck open, none of the known ones is left.
    pub(crate) fn forget_decks_if_none_is_open(&self) {
        let count = self.app.get_dispatch("Presentations").ok().and_then(|all| all.get_i32("Count").ok());
        if count == Some(0) {
            forget();
        }
    }

    /// `None` for a question that gets no answer.
    pub(crate) fn convert_answer(&self, question: &[u8], asked: &Path) -> Option<String> {
        let question: Value = serde_json::from_slice(question).ok()?;
        let path = self.deck_path().ok()?;
        let (what, about) = question.as_object()?.iter().next()?;
        let number = about.as_u64().or_else(|| about["deck"].as_u64())?;
        let is_front = DECKS.with_borrow(|decks| decks.open.iter().any(|deck| deck.path == path && u64::from(deck.number) == number));
        let answer = match what.as_str() {
            "convert" | "next" if !is_front => None,
            "convert" => Some(self.convert_deck(&path, asked).unwrap_or_else(|err| {
                write_log_line(&format!("event=convert_err err=\"{err}\""));
                let said = crate::reason(&err);
                overlay_bridge::show_note(&said, Sign::Problem, None);
                json!({ "error": said })
            })),
            "next" => self.next_guessed().map(|(slide_id, shape_id)| json!({ "slide_id": slide_id, "shape_id": shape_id })),
            _ => answer_of(&path, &question, asked),
        };
        Some(answer?.to_string())
    }

    /// The think-cell charts of the deck as it is now, kept for what the panel shows.
    fn charts_now(&self) -> Result<Vec<Found>, HostError> {
        thinkcell_read::charts(&self.deck_bytes()?).map_err(|_| hint("The presentation cannot be read."))
    }

    /// The question about the selected chart or the charts of the slide in view, or why there is none.
    pub(crate) fn convert_dialog(&self, only_selected: bool) -> Result<Dialog, HostError> {
        let slide_id = self.active_slide()?.get_u32("SlideID")?;
        let selected = if only_selected { Some(self.selection_snapshot()?.selected_shape_ids) } else { None };
        let (ids, stay) = about_here(&self.charts_now()?, slide_id, selected.as_deref())?;
        let dialog = here_dialog(ids.len());
        DECKS.with_borrow_mut(|decks| decks.here = Some((slide_id, ids, stay)));
        Ok(dialog)
    }

    /// Converts the charts that were asked about, on their slide. A copy with the originals comes right after it.
    pub(crate) fn convert_here(&self) -> Result<(), HostError> {
        let Some((slide_id, ids, stay)) = DECKS.with_borrow_mut(|decks| decks.here.take()) else { return Ok(()) };
        let picked = picked(self.charts_now()?, Some(&ids));
        if picked.is_empty() {
            return Err(hint("That chart is not there anymore."));
        }
        let slide = self.find_slide_by_id(slide_id)?;
        let drawn = self.with_undo_transaction("ConsultingCraft Convert", || -> Result<Drawn, HostError> {
            let copy = dispatch(slide.call_method("Duplicate", &[])?, "Slide.Duplicate")?;
            let mut drawn = Drawn::default();
            self.replace_charts(&mut picked.iter(), &mut drawn);
            if drawn.done.is_empty() {
                copy.call_method("Delete", &[])?;
            } else {
                self.set_tag(&copy, TAG_ORIGINALS, "1")?;
            }
            Ok(drawn)
        })?;
        // PowerPoint shows the copy after duplicating.
        let _ = self.go_to_slide(slide_id);
        let is_guessed = |done: &&(&Picked, String, u32)| !done.0.chart.guessed.is_empty();
        let Some((one, _, frame_id)) = drawn.done.iter().find(is_guessed).or(drawn.done.first()) else {
            let which = if picked.len() == 1 { "This chart could not be converted. It stays as it was." } else { "None of these charts could be converted. They stay as they were." };
            return Err(hint(which));
        };
        self.offer_undo(&converted_note(drawn.done.len(), stay + drawn.failed.len(), slide.get_i32("SlideIndex")? + 1));
        let _ = self.charts_now().map(|found| self.remember_reading(found));
        if let Ok(path) = self.deck_path() {
            with_deck(&path, || false, |deck| deck.done_here.extend(drawn.done.iter().map(|(one, ..)| (slide_id, one.shape_id))));
        }
        if self.go_to_frame(slide_id, *frame_id).is_ok() && !one.chart.guessed.is_empty() {
            overlay_bridge::open_datasheet(slide_id, *frame_id);
        }
        Ok(())
    }

    /// *Whole Deck…*: the question comes, whatever was said before. The deck is read as it is now.
    pub(crate) fn ask_to_convert(&self) -> Result<(), HostError> {
        let found = self.charts_now()?;
        if found.iter().all(|found| found.is_kept) {
            return Err(hint("There is no think-cell chart in this deck."));
        }
        ask_by_hand(&self.deck_path()?, found, &ASKED);
        Ok(())
    }

    fn remember_reading(&self, found: Vec<Found>) {
        let Ok(path) = self.deck_path() else { return };
        DECKS.with_borrow_mut(|decks| {
            if let Some(deck) = decks.open.iter_mut().find(|deck| deck.path == path) {
                deck.reading = Reading::Read(found);
            }
        });
    }

    /// Draws ours in place of each, and notes those that could not be drawn.
    fn replace_charts<'a>(&self, charts: &mut dyn Iterator<Item = &'a Picked>, drawn: &mut Drawn<'a>) {
        for one in charts {
            // Ids of charts are only kept apart on one slide, and the panel asks for an original by its id alone.
            let taken: Vec<String> = drawn.done.iter().map(|done| done.1.clone()).collect();
            match self.replace_chart(one, &taken) {
                Ok((element_id, frame_id)) => drawn.done.push((one, element_id, frame_id)),
                Err(err) => {
                    write_log_line(&format!("event=convert_chart_err err=\"{err}\""));
                    drawn.failed.push((one.slide, one.name.clone()));
                }
            }
        }
    }

    /// Converts the picked charts in a copy of the deck, which has no place yet. The open deck is only read.
    fn convert_deck(&self, old_path: &str, asked: &Path) -> Result<Value, HostError> {
        let name = self.deck_name()?;
        let bytes = self.deck_bytes()?;
        let found = thinkcell_read::charts(&bytes).map_err(|_| hint("The presentation cannot be read."))?;
        let total = found.iter().filter(|found| !found.is_kept).count();
        let picked = picked(found, None);
        let token = next_run_token();
        let run_folder = std::env::temp_dir().join(export::convert_folder(std::process::id() as i32)).join(&token);
        let file = run_folder.join(format!("{} – converted.pptx", safe_file_stem(&name)));
        std::fs::create_dir_all(&run_folder).and_then(|()| std::fs::write(&file, &bytes)).map_err(|_| not_made(&name))?;
        let new = match self.open_as_new(&file, old_path) {
            Ok(new) => new,
            Err(_) => {
                let _ = std::fs::remove_dir_all(&run_folder);
                return Err(not_made(&name));
            }
        };
        // Its looks come with it.
        self.follow_themes();
        self.follow_styles();
        let discard = || {
            self.close_unsaved(&new);
            let _ = std::fs::remove_dir_all(&run_folder);
        };
        let drawn = self.with_undo_transaction("ConsultingCraft Convert", || {
            let drawn = self.draw_picked(&picked, &run_folder);
            if matches!(&drawn, Ok(Some(drawn)) if !drawn.done.is_empty()) {
                let _ = self.write_presentation_tag(TAG_CONVERTED, &token);
            }
            drawn
        });
        let drawn = match drawn {
            Ok(Some(drawn)) if !drawn.done.is_empty() => {
                let _ = std::fs::remove_file(&file);
                drawn
            }
            Ok(Some(_)) => {
                discard();
                return Err(hint(&format!("None of these charts could be drawn. “{name}” is not touched.")));
            }
            Ok(None) => {
                discard();
                return Ok(json!({ "stopped": true }));
            }
            Err(_) => {
                discard();
                return Err(not_made(&name));
            }
        };
        let done: Vec<&Picked> = drawn.done.iter().map(|(one, ..)| *one).collect();
        let made = made_of(&done, &drawn.failed, total);
        let new_path = self.deck_path()?;
        DECKS.with_borrow_mut(|decks| decks.open.iter_mut().filter(|deck| deck.path == old_path).for_each(|deck| deck.ask = None));
        keep_asked(asked, old_path);
        keep_asked(asked, &new_path);
        let number = with_deck(&new_path, || true, |deck| {
            (deck.is_settled, deck.made, deck.token) = (true, Some(made), Some(token.clone()));
            deck.originals = drawn.originals;
            deck.number
        });
        let mut answer = json!({ "made": number });
        // The first chart with guessed names is shown.
        if let Some((one, _, frame_id)) = drawn.done.iter().find(|(one, ..)| !one.chart.guessed.is_empty()) {
            if self.go_to_frame(one.slide_id, *frame_id).is_ok() {
                answer["open"] = json!({ "slide_id": one.slide_id, "shape_id": frame_id });
            }
        }
        write_log_line(&format!("event=converted charts={} failed={}", drawn.done.len(), drawn.failed.len()));
        Ok(answer)
    }

    /// Opens the file as a new presentation without a place, so that Save asks for one.
    pub(crate) fn open_as_new(&self, file: &Path, before: &str) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        // Not read only, without a title, with a window.
        let args = [ComVariant::from_str(&file.to_string_lossy(), ops), ComVariant::from_i32(0, ops), ComVariant::from_i32(-1, ops), ComVariant::from_i32(-1, ops)];
        let opened = self.app.get_dispatch("Presentations")?.call_method("Open", &args)?.into_dispatch();
        // What is drawn next goes to the deck in front, so the new one has to be that.
        let is_in_front = self.deck_path().is_ok_and(|path| path != before);
        match opened {
            Some(new) if is_in_front => Ok(new),
            other => {
                other.iter().for_each(|new| self.close_unsaved(new));
                Err(HostError::Internal("the copy did not open in front".into()))
            }
        }
    }

    /// Marked as saved first, so that closing it asks nothing.
    pub(crate) fn close_unsaved(&self, deck: &ComDispatch) {
        let _ = deck.put_prop("Saved", ComVariant::from_i32(-1, self.app.ops()));
        let _ = deck.call_method("Close", &[]);
    }

    /// Draws on every slide that has a picked chart. `None` after Stop.
    fn draw_picked<'a>(&self, picked: &'a [Picked], folder: &Path) -> Result<Option<Drawn<'a>>, HostError> {
        let slides = self.slide_ids()?;
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        let size = [setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?];
        let total = i32::try_from(slides.len()).unwrap_or(i32::MAX);
        let mut drawn = Drawn::default();
        for (slide_id, at) in slides.iter().zip(0..) {
            if !overlay_bridge::job_step(at, total) {
                return Ok(None);
            }
            let mut here = picked.iter().filter(|one| one.slide_id == *slide_id).peekable();
            if here.peek().is_none() {
                continue;
            }
            // Before anything changes: what the slide looked like.
            let png = folder.join(format!("slide-{slide_id}.png"));
            let has_picture = self.picture_of(*slide_id, (ORIGINAL_WIDTH, f64::MAX)).is_ok_and(|bytes| std::fs::write(&png, bytes).is_ok());
            let before = drawn.done.len();
            self.replace_charts(&mut here, &mut drawn);
            for (one, element_id, _) in drawn.done[before..].iter().filter(|_| has_picture) {
                let b = one.chart.model.bounds_pt;
                drawn.originals.push(Original { slide_id: *slide_id, element_id: element_id.clone(), png: png.clone(), rect: [b.left, b.top, b.width, b.height], size });
            }
        }
        overlay_bridge::job_step(total, total);
        Ok(Some(drawn))
    }

    /// Draws ours and, only when all of it is there, takes the old chart away.
    fn replace_chart(&self, one: &Picked, taken: &[String]) -> Result<(String, u32), HostError> {
        let slide = self.find_slide_by_id(one.slide_id)?;
        let stack = self.slide_stack(&slide)?;
        let over = over_chart(&stack.iter().map(|(id, _)| *id).collect::<Vec<_>>(), one.shape_id, &one.shapes);
        let (old, others): (Vec<_>, Vec<_>) = stack.into_iter().partition(|(id, _)| one.shapes.contains(id));
        // lean: a shape inside a group cannot be taken away on its own, so such a chart stays as it is.
        if old.len() != one.shapes.len() {
            return Err(hint("Parts of this chart are in a group."));
        }
        let mut model = one.chart.model.clone();
        model.guessed = one.chart.guessed.clone();
        let drawn = self.draw_converted(one.slide_id, &mut model, &one.chart.sheet, taken)?;
        for (_, shape) in old {
            shape.call_method("Delete", &[])?;
        }
        // Ours is drawn on top of everything. A text that stood on the old chart goes back over it, and a chart in another layer is still converted.
        for (_, shape) in others.iter().filter(|(id, _)| over.contains(id)) {
            let _ = shape.call_method("ZOrder", &[ComVariant::from_i32(arrange::MSO_BRING_TO_FRONT, self.app.ops())]);
        }
        Ok(drawn)
    }

    fn go_to_frame(&self, slide_id: u32, frame_id: u32) -> Result<(), HostError> {
        self.go_to_slide(slide_id)?;
        self.find_shape_by_id(&self.find_slide_by_id(slide_id)?, frame_id)?.call_method("Select", &[])?;
        Ok(())
    }

    /// How many charts of the deck have guessed names, this one left out.
    pub(crate) fn guessed_elsewhere(&self, slide_id: u32, element_id: &str) -> usize {
        let count = |id: u32| {
            let pkg = self.read_slide_package(id).ok().flatten()?;
            let is_other = |object: &&cc_ooxml::persistence::TrackedObject| !(id == slide_id && object.element_id == element_id);
            Some(pkg.model.objects.iter().filter(is_other).filter(|object| parse_model_from_obj(object).is_some_and(|model| !model.guessed.is_empty())).count())
        };
        self.slide_ids().unwrap_or_default().into_iter().filter_map(count).sum()
    }

    /// The next chart with guessed names from the slide in view on, gone to and selected.
    fn next_guessed(&self) -> Option<(u32, u32)> {
        for slide_id in slides_from(&self.slide_ids().ok()?, self.active_slide_id()) {
            let Ok(Some(pkg)) = self.read_slide_package(slide_id) else { continue };
            let is_guessed = |object: &&cc_ooxml::persistence::TrackedObject| parse_model_from_obj(object).is_some_and(|model| !model.guessed.is_empty());
            let Some(object) = pkg.model.objects.iter().find(is_guessed) else { continue };
            let slide = self.find_slide_by_id(slide_id).ok()?;
            let shapes = self.items(&slide.get_dispatch("Shapes").ok()?).ok()?;
            let frame = shapes.iter().find(|shape| self.tag_on(shape, TAG_ELEMENT_ID).as_deref() == Some(&object.element_id) && shape.get_string("Name").is_ok_and(|name| name.ends_with("_frame")));
            let Some(frame_id) = frame.and_then(|shape| shape.get_u32("Id").ok()) else { continue };
            return self.go_to_frame(slide_id, frame_id).ok().map(|()| (slide_id, frame_id));
        }
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use cc_charts::sequence::SequenceChartModel;
    use cc_charts::thinkcell_read::Converted;
    use cc_datasheet::Datasheet;
    use cc_ooxml::persistence::RectPtBaseline;
    use crate::overlay_bridge::tests::NOTES;
    use serde_json::json;

    /// A deck that is already read.
    fn keep(path: &Path, charts: Vec<Found>) {
        with_deck(path.to_str().unwrap(), || false, |deck| deck.reading = Reading::Read(charts));
    }

    fn ours(kind: SequenceChartKind, guessed: usize) -> Converted {
        let model = SequenceChartModel::new("thinkcell", kind, RectPtBaseline { left: 0.0, top: 0.0, width: 1.0, height: 1.0 });
        Converted { model, sheet: Datasheet::new("thinkcell", 1, 1), guessed: (1..=guessed).map(|row| (row, 0)).collect() }
    }

    fn on(slide: usize, shape_id: u32, title: &str, chart: Result<Converted, String>) -> Found {
        Found { slide, slide_id: 255 + slide as u32, shape_id, title: title.into(), shapes: vec![shape_id, shape_id + 1], is_kept: false, chart }
    }

    fn three() -> Vec<Found> {
        vec![
            on(1, 4, "Revenue by region", Ok(ours(SequenceChartKind::StackedColumn, 2))),
            on(2, 6, "", Err("A label says 48, its data says 42.".into())),
            on(3, 8, "Market", Err("Marimekko charts cannot be converted yet.".into())),
        ]
    }

    /// A file of its own for what was asked about, not yet there.
    fn asked_file(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!("cc-asked-{name}-{}/asked.json", std::process::id()));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
        file
    }

    fn scene(path: &str, asked: &Path) -> Option<Value> {
        scene_of(path, || false, None, &[], asked)
    }

    fn ask(question: Value, path: &str, asked: &Path) -> Option<Value> {
        answer_of(path, &question, asked)
    }

    #[test]
    fn the_question_comes_by_itself_once_for_a_deck() {
        let asked = asked_file("once");
        keep(Path::new("/Once.pptx"), three());
        let shown = scene("/Once.pptx", &asked).unwrap();
        assert_eq!(shown["ask"], json!({ "total": 3, "good": 1, "by_hand": false }));
        let number = shown["deck"].as_u64().unwrap();
        // It stays, and is not written down a second time.
        assert_eq!(scene("/Once.pptx", &asked).unwrap(), shown);
        assert!(was_asked(&asked, "/Once.pptx"));

        NOTES.take();
        assert_eq!(ask(json!({ "no": number }), "/Once.pptx", &asked), Some(json!({ "ok": true })));
        assert_eq!(NOTES.take(), ["0 They stay as they are, and you will not be asked again for this deck. For later, the command is under Charts in the tab."]);
        assert_eq!(scene("/Once.pptx", &asked), None);

        // Closed and opened again.
        forget();
        keep(Path::new("/Once.pptx"), three());
        assert_eq!(scene("/Once.pptx", &asked), None);
    }

    #[test]
    fn a_deck_with_nothing_to_convert_or_made_by_us_is_not_asked_about() {
        let asked = asked_file("not");
        keep(Path::new("/None.pptx"), vec![on(1, 4, "", Err("This chart is empty.".into()))]);
        assert_eq!(scene("/None.pptx", &asked), None);
        keep(Path::new("/Ours.pptx"), three());
        with_deck("/Ours.pptx", || false, |deck| deck.is_left_alone = true);
        assert_eq!(scene("/Ours.pptx", &asked), None);
        // A broken list says that nothing was asked about.
        std::fs::create_dir_all(asked.parent().unwrap()).unwrap();
        std::fs::write(&asked, "{").unwrap();
        assert!(!was_asked(&asked, "/None.pptx"));
    }

    #[test]
    fn a_selected_chart_says_what_it_is() {
        let asked = asked_file("selected");
        keep(Path::new("/Selected.pptx"), three());
        with_deck("/Selected.pptx", || false, |deck| deck.is_left_alone = true);
        let selected = |slide_id, ids: &[u32]| scene_of("/Selected.pptx", || true, Some((slide_id, ids)), &[], &asked).and_then(|shown| shown.get("selected").cloned());
        assert_eq!(selected(256, &[4, 5]), Some(json!({ "kind": "Stacked column" })));
        assert_eq!(selected(258, &[9]), Some(json!({ "why": "Marimekko charts cannot be converted yet." })));
        // Of two charts, or of none.
        assert_eq!(selected(256, &[5, 7]), None);
        assert_eq!(selected(256, &[99]), None);
        // Not read yet: the button stands there without a kind.
        let unread = scene_of("Cloud deck", || false, Some((256, &[4])), &[], &asked).unwrap();
        assert_eq!(unread["selected"], json!({}));
    }

    #[test]
    fn a_running_think_cell_is_seen_among_the_add_ins() {
        with_fake(None, &[], |app| {
            let host = fake_host(app);
            for (name, loaded, is_it) in [("thinkcell", -1, true), ("think-cell", -1, true), ("tcaddin", -1, true), ("think-cell", 0, false), ("ConsultingCraft", -1, false)] {
                fake_says(vec![("Count", 1), ("Loaded", loaded)].leak(), vec![("Name", name)].leak());
                assert_eq!(host.has_thinkcell(), is_it, "{name} {loaded}");
            }
        });
    }

    #[test]
    fn the_originals_on_a_copy_are_neither_counted_nor_converted_again() {
        let mut found = three();
        found.push(Found { is_kept: true, ..on(4, 4, "Revenue by region", Ok(ours(SequenceChartKind::StackedColumn, 2))) });
        assert_eq!(picked(found, None).iter().map(|one| one.slide).collect::<Vec<_>>(), [1]);
        let asked = asked_file("kept");
        let mut found = three();
        found.push(Found { is_kept: true, ..on(4, 4, "Revenue by region", Ok(ours(SequenceChartKind::StackedColumn, 2))) });
        // Somebody who goes to the copy can still convert it there.
        assert_eq!(about_here(&found, 259, None).unwrap().0, ["259-4"]);
        keep(Path::new("/Kept.pptx"), found);
        assert_eq!(scene("/Kept.pptx", &asked).unwrap()["ask"], json!({ "total": 3, "good": 1, "by_hand": false }));
    }

    #[test]
    fn a_converted_chart_that_is_back_after_undo_is_noticed_once() {
        keep(Path::new("/Back.pptx"), three());
        with_deck("/Back.pptx", || false, |deck| deck.done_here = vec![(256, 4), (256, 6), (258, 8)]);
        assert!(!is_back("/Back.pptx", 256, |_| false));
        assert!(!is_back("/Back.pptx", 257, |_| true), "another slide");
        assert!(is_back("/Back.pptx", 256, |id| id == 4 || id == 6));
        assert!(!is_back("/Back.pptx", 256, |_| true), "read again already");
        assert!(is_back("/Back.pptx", 258, |id| id == 8));
        assert!(!is_back("/Other.pptx", 256, |_| true));
    }

    #[test]
    fn whole_deck_asks_whatever_was_said_before() {
        let asked = asked_file("by-hand");
        keep_asked(&asked, "/By hand.pptx");
        ask_by_hand("/By hand.pptx", three(), &asked);
        let shown = scene_of("/By hand.pptx", || false, None, &[], &asked).unwrap();
        assert_eq!(shown["ask"], json!({ "total": 3, "good": 1, "by_hand": true }));
        ask_by_hand("/Fresh.pptx", three(), &asked);
        assert!(was_asked(&asked, "/Fresh.pptx"), "so that it does not come by itself later");
    }

    #[test]
    fn one_chart_or_those_of_the_slide_are_asked_about() {
        let mut found = three();
        found.push(on(1, 10, "Cost", Ok(ours(SequenceChartKind::Line, 0))));
        found.push(on(1, 12, "Plan", Err("Gantt charts cannot be converted yet.".into())));
        let asked = |slide_id, selected: Option<&[u32]>| about_here(&found, slide_id, selected).map_err(|err| err.to_string());
        let ids = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(asked(256, None), Ok((ids(&["256-4", "256-10"]), 1)));
        assert_eq!(asked(256, Some(&[10, 11])), Ok((ids(&["256-10"]), 0)));
        assert_eq!(asked(256, Some(&[12])), Err("Gantt charts cannot be converted yet.".into()));
        assert_eq!(asked(257, None), Err("A label says 48, its data says 42.".into()));
        assert_eq!(asked(259, None), Err("There is no think-cell chart on this slide.".into()));
        for none in [&[99][..], &[4, 10], &[]] {
            assert_eq!(asked(256, Some(none)), Err("Select one think-cell chart first.".into()));
        }
    }

    #[test]
    fn the_question_and_the_note_count_the_charts() {
        let one = here_dialog(1);
        assert_eq!((one.id, one.ok, one.also, one.busy, one.words.len()), ("convert_chart", "Convert", "", "Converting", 0));
        assert_eq!((one.ask, one.text.as_str()), ("Convert **1 think-cell chart**?", ""), "how many, and nothing else");
        let two = here_dialog(2);
        assert_eq!((two.words["count"].as_str(), two.ask), ("2", "Convert **{count} think-cell charts**?"));
        assert_eq!(converted_note(1, 0, 5), "This chart is converted. The original is on slide 5.");
        assert_eq!(converted_note(1, 1, 5), "1 chart is converted, 1 stays as it was. The originals are on slide 5.");
        assert_eq!(converted_note(3, 0, 2), "3 charts are converted. The originals are on slide 2.");
        assert_eq!(converted_note(2, 2, 2), "2 charts are converted, 2 stay as they were. The originals are on slide 2.");
    }

    #[test]
    fn the_next_guessed_chart_is_looked_for_on_this_slide_first() {
        let slides = [256, 257, 258];
        assert_eq!(slides_from(&slides, Some(257)), [257, 258, 256]);
        assert_eq!(slides_from(&slides, Some(256)), [256, 257, 258]);
        // A slide of another deck, or none.
        assert_eq!(slides_from(&slides, Some(300)), [256, 257, 258]);
        assert_eq!(slides_from(&slides, None), [256, 257, 258]);
    }

    #[test]
    fn what_stood_over_the_old_chart_stands_over_ours() {
        // From back to front: a ground, the chart with two labels, a text box between them, a remark.
        let stack = [2, 4, 5, 9, 6, 10];
        assert_eq!(over_chart(&stack, 4, &[4, 5, 6]), [9, 10]);
        assert_eq!(over_chart(&stack, 10, &[10]), [0u32; 0]);
        assert_eq!(over_chart(&stack, 77, &[77]), [0u32; 0], "not on this slide");
    }

    #[test]
    fn what_was_picked_is_converted_and_nothing_else() {
        let picks = |ids: Option<&[String]>| picked(three(), ids).iter().map(|one| one.slide).collect::<Vec<_>>();
        assert_eq!(picks(None), [1]);
        assert_eq!(picks(Some(&["256-4".into(), "258-8".into()])), [1]);
        assert_eq!(picks(Some(&["258-8".into()])), [0usize; 0]);
    }

    #[test]
    fn the_result_counts_what_was_done_and_what_stayed() {
        let asked = asked_file("made");
        let done = picked(three(), None);
        let made = made_of(&done.iter().collect::<Vec<_>>(), &[(3, "Market".into())], 3);
        assert_eq!(made, json!({ "charts": 1, "names": 2, "stayed": 1, "failed": [{ "slide": 3, "name": "Market" }] }));
        let png = asked.with_file_name("slide.png");
        std::fs::create_dir_all(png.parent().unwrap()).unwrap();
        std::fs::write(&png, b"png").unwrap();
        with_deck("Plan – converted", || true, |deck| {
            deck.made = Some(made);
            deck.originals.push(Original { slide_id: 256, element_id: "cc_chart_1".into(), png: png.clone(), rect: [1.0, 2.0, 3.0, 4.0], size: [960.0, 540.0] });
        });
        let on_slide = [OnSlide { slide_id: 256, shape_id: 41, element_id: "cc_chart_1".into(), guessed: 2 }, OnSlide { slide_id: 256, shape_id: 42, element_id: "cc_chart_2".into(), guessed: 0 }];
        let shown = scene_of("Plan – converted", || true, None, &on_slide, &asked).unwrap();
        assert_eq!(shown["made"]["charts"], 1);
        // The second has nothing left to say.
        assert_eq!(shown["badges"], json!([{ "shape_id": 41, "element_id": "cc_chart_1", "guessed": 2, "has_original": true }]));
        let number = shown["deck"].clone();
        let original = ask(json!({ "original": { "deck": number, "element_id": "cc_chart_1" } }), "Plan – converted", &asked);
        assert_eq!(original, Some(json!({ "png": "cG5n", "rect": [1.0, 2.0, 3.0, 4.0], "size": [960.0, 540.0] })));
        std::fs::remove_file(&png).unwrap();
        assert_eq!(ask(json!({ "original": { "deck": number, "element_id": "cc_chart_1" } }), "Plan – converted", &asked), None);
        assert_eq!(ask(json!({ "heard": number }), "Plan – converted", &asked), Some(json!({ "ok": true })));
        assert!(scene_of("Plan – converted", || true, None, &[], &asked).is_none());
    }

    #[test]
    fn only_a_question_about_the_deck_in_front_is_answered() {
        let asked = asked_file("front");
        keep(Path::new("/Front.pptx"), three());
        let number = scene("/Front.pptx", &asked).unwrap()["deck"].as_u64().unwrap();
        assert_eq!(ask(json!({ "heard": number }), "/Front.pptx", &asked), Some(json!({ "ok": true })));
        assert_eq!(ask(json!({ "no": number + 1 }), "/Front.pptx", &asked), None);
        assert_eq!(ask(json!({ "heard": number }), "/Other.pptx", &asked), None);
        assert_eq!(ask(json!({ "no": number }), "/Other.pptx", &asked), None);
        assert!(scene("/Front.pptx", &asked).is_some(), "still asked");
    }

    #[test]
    fn conversion_tokens_are_unique_and_deck_names_are_safe_filenames() {
        let a = next_run_token();
        let b = next_run_token();
        assert_ne!(a, b, "consecutive conversions must use separate temp folders");
        assert_eq!(safe_file_stem("Q4 Brand Plan"), "Q4 Brand Plan");
        assert_eq!(safe_file_stem("../../secret/Plan:2027"), "_.._secret_Plan_2027");
        assert_eq!(safe_file_stem("..."), "Deck");
        assert_eq!(safe_file_stem("   "), "Deck");
    }
}
