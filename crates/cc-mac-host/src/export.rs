//! A cleaned copy of the deck, and some of its slides as a new file or in a mail draft. The open deck stays as it is.

use crate::com::{ComDispatch, ComVariant};
use crate::chart_host::example_charts;
use crate::dialog::{Answer, Dialog, DialogField};
use crate::host::{Asked, MacPowerPointHost};
use crate::overlay_bridge;
use crate::texts::ticked;
use crate::{hint, note_with, window};
use cc_core::ooxml::{sanitize_pptx_bytes, subset_pptx_bytes, thinkcell_shapes, SanitizeOptions, SanitizeReport};
use cc_office_com::HostError;
use cc_ooxml::base64_encode;
use serde::Serialize;
use std::cell::RefCell;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PPTX_MIME: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

const CHART_DATA: &str = "Data behind charts and objects (no longer editable)";
const CHART_DATA_THEIRS: &str = "Data behind charts and objects, think-cell's too (no longer editable)";
const PRIVATE: &str = "Take out notes, comments, author names and the data behind charts and objects";
const PRIVATE_THEIRS: &str = "Take out notes, comments, author names and the data behind charts and objects, think-cell's too (no longer editable)";

/// What a clean-up can take out: the row in the dialog, how much was found, and the switch.
type Part = (&'static str, fn(&SanitizeReport) -> usize, fn(&mut SanitizeOptions) -> &mut bool);
const PARTS: [Part; 11] = [
    ("Comments", |r| r.comments_removed, |o| &mut o.comments),
    ("Slides with speaker notes", |r| r.notes_removed, |o| &mut o.notes),
    ("Hidden slides", |r| r.hidden_slides_removed, |o| &mut o.hidden_slides),
    ("Sticky notes", |r| r.stickies_removed, |o| &mut o.stickies),
    ("Guides", |r| r.guides_removed, |o| &mut o.guides),
    ("Slides with animations", |r| r.animations_removed, |o| &mut o.animations),
    ("Slides with transitions", |r| r.transitions_removed, |o| &mut o.transitions),
    ("Personal details, such as author and company", |r| r.metadata_scrubbed, |o| &mut o.metadata_pii),
    ("Links to files and web pages", |r| r.data_links_removed, |o| &mut o.data_links),
    ("Notes on where icons come from", |r| r.icon_notes_removed, |o| &mut o.icon_notes),
    (CHART_DATA, |r| r.chart_data_removed, |o| &mut o.chart_data),
];

/// The rows of Clean Up, each with how much there is of it.
fn rows(report: &SanitizeReport, has_theirs: bool) -> Vec<String> {
    let row = |(label, found, _): &Part| {
        let label = if has_theirs && *label == CHART_DATA { CHART_DATA_THEIRS } else { label };
        match found(report) {
            0 => format!("{label}: none"),
            count => format!("{label}: {count}"),
        }
    };
    PARTS.iter().map(row).collect()
}

/// Only the switches of these rows are on.
fn options(rows: &[usize]) -> SanitizeOptions {
    let mut options = SanitizeOptions::default();
    for (i, (.., switch)) in PARTS.iter().enumerate() {
        *switch(&mut options) = rows.contains(&i);
    }
    options
}

/// What nobody sees on the slides, but everybody finds in the file. Sticky notes are for colleagues, so they go too.
/// Links to web pages and effects stay.
fn private_parts() -> SanitizeOptions {
    SanitizeOptions { hidden_slides: false, animations: false, transitions: false, guides: false, data_links: false, file_links: true, icon_notes: false, ..Default::default() }
}

fn private_field(is_on: bool) -> DialogField {
    DialogField { key: "is_private", kind: "check", label: PRIVATE, value: is_on.to_string(), ..Default::default() }
}

/// "2–5" and "8" for these slides, which are in order.
fn runs(slides: &[usize]) -> Vec<String> {
    let runs = slides.chunk_by(|a, b| a + 1 == *b).flat_map(|run| match run {
        [first, .., last] if run.len() > 2 => vec![format!("{first}–{last}")],
        _ => run.iter().map(usize::to_string).collect(),
    });
    runs.collect()
}

fn numbers(slides: &[usize]) -> String {
    runs(slides).join(", ")
}

/// "2–5 and 8"
fn listed(slides: &[usize]) -> String {
    let mut runs = runs(slides);
    let last = runs.pop().unwrap_or_default();
    if runs.is_empty() { last } else { format!("{} and {last}", runs.join(", ")) }
}

/// "Slides 2–5 and 8", to begin a sentence with.
pub(crate) fn named(slides: &[usize]) -> String {
    format!("{} {}", if slides.len() == 1 { "Slide" } else { "Slides" }, listed(slides))
}

fn examples_named(slides: &[usize]) -> String {
    match slides {
        [] => String::new(),
        [_] => format!(" {} still has example numbers.", named(slides)),
        _ => format!(" {} still have example numbers.", named(slides)),
    }
}

/// The hints say what is missing in a PDF, and what is not ready to be sent.
pub(crate) fn send_question(slides: &[usize], hints: &str) -> Dialog {
    let types = vec!["PowerPoint".to_string(), "PDF".to_string()];
    let [ask, busy] = if slides.len() == 1 {
        ["Send slide **{slides}** as {type} {is_private}", "Making a draft with slide **{slides}**. This takes a few seconds."]
    } else {
        ["Send slides **{slides}** as {type} {is_private}", "Making a draft with slides **{slides}**. This takes a few seconds."]
    };
    Dialog {
        id: "send_slides",
        title: "Send Selected Slides".into(),
        text: hints.trim().into(),
        ok: "Create Draft",
        fields: vec![DialogField { key: "type", kind: "choice", label: "Attach as", value: types[0].clone(), options: types, ..Default::default() }, private_field(true)],
        ask,
        words: [("slides", listed(slides))].into(),
        busy,
        ..Default::default()
    }
}

/// The pages these slides have in a PDF. PowerPoint leaves hidden slides out of it.
fn pdf_pages(slides: &[usize], hidden: &[usize]) -> Vec<usize> {
    let shown = slides.iter().filter(|s| !hidden.contains(s));
    shown.map(|s| s - hidden.iter().filter(|h| *h < s).count()).collect()
}

/// Builds a sanitized `.pptx` containing only the selected visible slides so a private PDF never renders stickies,
/// speaker notes, file paths, or author metadata.
fn clean_pdf_source(deck: &[u8], slides: &[usize], hidden: &[usize]) -> Result<(Vec<u8>, Vec<usize>), HostError> {
    let shown: Vec<usize> = slides.iter().copied().filter(|s| !hidden.contains(s)).collect();
    let subset = subset_pptx_bytes(deck, &shown).map_err(HostError::Io)?;
    let (clean, _) = sanitize_pptx_bytes(&subset, &private_parts()).map_err(HostError::Io)?;
    Ok((clean, (1..=shown.len()).collect()))
}

fn io(err: impl ToString) -> HostError {
    HostError::Io(err.to_string())
}

thread_local! {
    /// The copy that was written last. A message can show it in the Finder.
    static SAVED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn last_saved() -> Result<PathBuf, HostError> {
    SAVED.with_borrow(Clone::clone).filter(|path| path.exists()).ok_or_else(|| hint("The file is not there any more. It was moved, renamed or deleted."))
}

pub(crate) fn show_saved() -> Result<(), HostError> {
    window::show_in_finder(&last_saved()?);
    Ok(())
}

pub(crate) fn write_copy(path: &str, bytes: &[u8], done: &str) -> Result<(), HostError> {
    std::fs::write(path, bytes).map_err(|err| match err.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => HostError::Unsupported("You cannot save in this folder. Choose another one.".into()),
        ErrorKind::StorageFull => HostError::Unsupported("The disk is full. Make room, or choose another disk.".into()),
        _ => io(err),
    })?;
    SAVED.set(Some(path.into()));
    note_with(done, "Show in Finder", "show_file");
    Ok(())
}

/// How large the pictures of slides in a list are, in pixels.
const SMALL_PICTURE: (f64, f64) = (128.0, 72.0);

/// The folder of the files that a PowerPoint with this number makes when it converts.
pub(crate) fn convert_folder(pid: i32) -> String {
    format!("cc-{pid}-convert")
}

/// The files with slides that the PowerPoint with this number makes in the temporary folder.
fn deck_copies(pid: i32) -> [String; 2] {
    [format!("cc-{pid}-copy.pptx"), format!("cc-{pid}-slides.pdf")]
}

/// Takes away the copies that a PowerPoint left behind when it crashed. One that still runs needs its own.
// lean: the number of a PowerPoint that is gone can belong to another app by now, and then its copy stays until a later
// start. Ask for the name of that app if this turns out to happen.
pub(crate) fn clear_deck_copies(dir: &Path) {
    let is_left = |name: &str, is_dir: bool| {
        let pid = name.strip_prefix("cc-").and_then(|rest| rest.split_once('-')).and_then(|(pid, _)| pid.parse().ok());
        // Another program with our own number is gone, too.
        pid.is_some_and(|pid: i32| {
            let is_ours = if is_dir { name == convert_folder(pid) } else { deck_copies(pid).iter().any(|copy| copy == name) };
            is_ours && (pid == std::process::id() as i32 || !crate::is_running(pid))
        })
    };
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = file.file_type() else { continue };
        if (kind.is_file() || kind.is_dir()) && file.file_name().to_str().is_some_and(|name| is_left(name, kind.is_dir())) {
            let _ = if kind.is_dir() { std::fs::remove_dir_all(file.path()) } else { std::fs::remove_file(file.path()) };
        }
    }
}

pub(crate) fn draft_path() -> PathBuf {
    std::env::temp_dir().join("cc-draft.eml")
}

/// Reads a file of our own in the temporary folder and takes it away.
fn take_file(path: &Path) -> Result<Vec<u8>, HostError> {
    let bytes = std::fs::read(path).map_err(io)?;
    let _ = std::fs::remove_file(path);
    Ok(bytes)
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// More than these would make the line at the bottom too long.
const MOST_PICTURES: usize = 5;
/// The work on the slide stands still while PowerPoint makes a picture.
const SLOW: Duration = Duration::from_millis(150);

#[derive(Debug, Serialize)]
pub(crate) struct SlidePicture {
    /// Where the slide stood when the question opened.
    pub number: usize,
    /// In base64.
    pub png: String,
}

/// The slides that the open question would send, and how many more there are.
#[derive(Debug, Serialize)]
pub(crate) struct SlidePictures {
    pub slides: Vec<SlidePicture>,
    pub more: usize,
}

pub(crate) fn picture_path() -> PathBuf {
    std::env::temp_dir().join("cc-slide.png")
}

fn to_picture(slides: &[usize]) -> Vec<SlidePicture> {
    slides.iter().take(MOST_PICTURES).map(|number| SlidePicture { number: *number, png: String::new() }).collect()
}

impl Asked {
    fn next_picture(&self) -> Option<u32> {
        let next = self.pictures.iter().position(|picture| picture.png.is_empty())?;
        self.slides.get(next).copied()
    }

    /// Gives all of them with the last one. After one that is slow or missing there are none, and the numbers are enough.
    fn add_picture(&mut self, png: Result<Vec<u8>, HostError>, took: Duration) -> Option<SlidePictures> {
        let mut pictures = std::mem::take(&mut self.pictures);
        let png = png.ok().filter(|_| took <= SLOW)?;
        pictures.iter_mut().find(|picture| picture.png.is_empty())?.png = base64_encode(&png);
        if pictures.iter().any(|picture| picture.png.is_empty()) {
            self.pictures = pictures;
            return None;
        }
        Some(SlidePictures { more: self.slides.len() - pictures.len(), slides: pictures })
    }
}

impl MacPowerPointHost {
    /// Makes one picture at each look of the timer, so the question opens at once.
    pub(crate) fn slide_pictures(&self) -> Option<SlidePictures> {
        let id = self.asked.borrow().next_picture()?;
        let start = Instant::now();
        let png = if self.is_in_another_deck() { Err(hint("Another deck is in front.")) } else { self.picture_of(id, SMALL_PICTURE) };
        self.asked.borrow_mut().add_picture(png, start.elapsed())
    }

    /// The question they are for is gone.
    pub(crate) fn no_more_pictures(&self) {
        self.asked.borrow_mut().pictures.clear();
    }

    /// A PNG of the slide, as large as fits into `most` pixels.
    pub(crate) fn picture_of(&self, slide_id: u32, most: (f64, f64)) -> Result<Vec<u8>, HostError> {
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        let (width, height) = (setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?);
        let (path, ops, k) = (picture_path(), self.app.ops(), (most.0 / width).min(most.1 / height));
        let pixels = |points: f64| ComVariant::from_i32((points * k).round() as i32, ops);
        let args = [ComVariant::from_str(&path.to_string_lossy(), ops), ComVariant::from_str("PNG", ops), pixels(width), pixels(height)];
        self.find_slide_by_id(slide_id)?.call_method("Export", &args)?;
        take_file(&path)
    }

    pub(crate) fn deck_name(&self) -> Result<String, HostError> {
        let name = self.active_presentation()?.get_string("Name")?;
        Ok(name.rsplit_once('.').map_or(name.clone(), |(stem, _)| stem.to_string()))
    }

    /// Offers to save next to the deck. One that is new or online has no folder here, and macOS takes the last one.
    pub(crate) fn save_field(&self, name: String, types: &[&str]) -> Result<DialogField, HostError> {
        let deck = self.deck_path()?;
        let value = if deck.starts_with('/') { Path::new(&deck).with_file_name(name).to_string_lossy().into_owned() } else { name };
        Ok(DialogField { key: "path", kind: "save", value, options: types.iter().map(ToString::to_string).collect(), ..Default::default() })
    }

    /// The deck as a file, with the changes that are not saved yet.
    pub(crate) fn deck_bytes(&self) -> Result<Vec<u8>, HostError> {
        let [path, _] = deck_copies(std::process::id() as i32).map(|name| std::env::temp_dir().join(name));
        self.active_presentation()?.call_method("SaveCopyAs", &[ComVariant::from_str(&path.to_string_lossy(), self.app.ops())])?;
        take_file(&path)
    }

    /// A copy must not take the place of a deck that is open: the rest of it would be lost.
    fn is_no_open_deck(&self, path: &str) -> Result<(), HostError> {
        for deck in self.items(&self.app.get_dispatch("Presentations")?)? {
            if is_same_file(Path::new(&deck.get_string("FullName")?), Path::new(path)) {
                return Err(HostError::InvalidArgument("This presentation is open. Choose another name for the copy.".into()));
            }
        }
        Ok(())
    }

    /// The slides selected in the list on the left, or else the one in view.
    fn selected_slides(&self) -> Result<Vec<usize>, HostError> {
        let selected = self.active_window()?.get_dispatch("Selection").and_then(|s| s.get_dispatch("SlideRange")).and_then(|r| self.items(&r));
        let slides = selected.ok().filter(|s| !s.is_empty()).map_or_else(|| Ok(vec![self.active_slide()?]), Ok)?;
        let mut numbers = slides.iter().map(|s| Ok(s.get_u32("SlideIndex")? as usize)).collect::<Result<Vec<_>, HostError>>()?;
        numbers.sort_unstable();
        Ok(numbers)
    }

    fn hidden_slides(&self) -> Result<Vec<usize>, HostError> {
        let is_hidden = |slide: &ComDispatch| slide.get_dispatch("SlideShowTransition").and_then(|t| t.get_i32("Hidden")).is_ok_and(|v| v != 0);
        Ok(self.slides()?.iter().enumerate().filter(|(_, (_, slide))| is_hidden(slide)).map(|(i, _)| i + 1).collect())
    }

    fn slides_file(&self, slides: &[usize], is_pdf: bool, answer: &Answer) -> Result<Vec<u8>, HostError> {
        let is_private = answer.values.get("is_private").is_some_and(|v| v == "true");
        if !is_pdf {
            let file = subset_pptx_bytes(&self.deck_bytes()?, slides).map_err(HostError::Io)?;
            return if is_private { sanitize_pptx_bytes(&file, &private_parts()).map(|(file, _)| file).map_err(HostError::Io) } else { Ok(file) };
        }
        let hidden = self.hidden_slides()?;
        let pages = pdf_pages(slides, &hidden);
        if pages.is_empty() {
            return Err(HostError::Unsupported("PowerPoint leaves hidden slides out of a PDF. Choose PowerPoint as the type, or show the slides first.".into()));
        }
        let [copy_path, path] = deck_copies(std::process::id() as i32).map(|name| std::env::temp_dir().join(name));
        let ok = if is_private {
            let (clean, clean_pages) = clean_pdf_source(&self.deck_bytes()?, slides, &hidden)?;
            let before = self.deck_path()?;
            std::fs::write(&copy_path, &clean).map_err(io)?;
            let opened = self.open_as_new(&copy_path, &before);
            let clean_deck = match opened {
                Ok(deck) => deck,
                Err(_) => {
                    let _ = std::fs::remove_file(&copy_path);
                    return Err(HostError::Unsupported("PowerPoint could not open a clean copy for the PDF.".into()));
                }
            };
            let ok = overlay_bridge::export_pdf(&path, &clean_pages);
            self.close_unsaved(&clean_deck);
            let _ = std::fs::remove_file(&copy_path);
            ok
        } else {
            overlay_bridge::export_pdf(&path, &pages)
        };
        if !ok {
            // It may hold the whole deck.
            let _ = std::fs::remove_file(&path);
            return Err(HostError::Unsupported("PowerPoint did not write the PDF. Save the presentation once, then try again.".into()));
        }
        take_file(&path)
    }

    /// Tells which of the slides a PDF will not show.
    fn hidden_hint(&self, slides: &[usize]) -> Result<String, HostError> {
        let hidden = self.hidden_slides()?;
        let missing: Vec<usize> = slides.iter().copied().filter(|s| hidden.contains(s)).collect();
        Ok(if missing.is_empty() { String::new() } else { format!(" A PDF leaves out hidden slides: {}.", numbers(&missing)) })
    }

    /// Which of the slides in the question have a chart with the numbers it came with.
    fn example_hint(&self, slides: &[usize]) -> String {
        let ids = self.asked.borrow().slides.clone();
        let has_example = |id: u32| {
            let pkg = self.read_slide_package(id).ok().flatten();
            // A chart that was deleted leaves its numbers behind.
            pkg.is_some_and(|pkg| example_charts(&pkg).any(|chart| self.frame_of(id, &chart.element_id).is_ok()))
        };
        examples_named(&slides.iter().zip(ids).filter(|(_, id)| has_example(*id)).map(|(number, _)| *number).collect::<Vec<_>>())
    }

    /// The selected slides. The question is about them, whatever is selected when it is answered.
    fn slides_to_ask_about(&self) -> Result<Vec<usize>, HostError> {
        let (slides, ids) = (self.selected_slides()?, self.slide_ids()?);
        self.asked.borrow_mut().slides = slides.iter().filter_map(|number| ids.get(number - 1).copied()).collect();
        Ok(slides)
    }

    /// Names think-cell in the tick for private things when its data is among them.
    fn name_theirs(&self, mut dialog: Dialog, slides: &[usize]) -> Result<Dialog, HostError> {
        if self.has_theirs_on(slides)? {
            for field in dialog.fields.iter_mut().filter(|field| field.key == "is_private") {
                field.label = PRIVATE_THEIRS;
            }
        }
        Ok(dialog)
    }

    pub(crate) fn save_slides_dialog(&self) -> Result<Dialog, HostError> {
        let slides = self.slides_to_ask_about()?;
        let dialog = Dialog {
            id: "save_slides",
            title: "Save Selected Slides".into(),
            text: format!("Saves only these slides: {}. The open deck stays as it is.{}", numbers(&slides), self.hidden_hint(&slides)?),
            ok: "Save",
            fields: vec![self.save_field(format!("{} - {}", self.deck_name()?, numbers(&slides)), &["pptx", "pdf"])?, private_field(false)],
            ..Default::default()
        };
        self.name_theirs(dialog, &slides)
    }

    pub(crate) fn save_slides(&self, answer: &Answer) -> Result<(), HostError> {
        let Some(path) = answer.values.get("path") else { return Ok(()) };
        self.is_no_open_deck(path)?;
        let is_pdf = path.to_lowercase().ends_with(".pdf");
        let mut slides = self.asked_slides()?;
        let file = self.slides_file(&slides, is_pdf, answer)?;
        if is_pdf {
            let hidden = self.hidden_slides()?;
            slides.retain(|slide| !hidden.contains(slide));
        }
        write_copy(path, &file, &format!("{} {} saved.", named(&slides), if slides.len() == 1 { "is" } else { "are" }))
    }

    pub(crate) fn send_slides_dialog(&self) -> Result<Dialog, HostError> {
        let slides = self.slides_to_ask_about()?;
        let question = send_question(&slides, &(self.hidden_hint(&slides)? + &self.example_hint(&slides)));
        let question = self.name_theirs(question, &slides)?;
        self.asked.borrow_mut().pictures = to_picture(&slides);
        Ok(question)
    }

    /// The slides the question named, where they stand now.
    fn asked_slides(&self) -> Result<Vec<usize>, HostError> {
        let (ids, asked) = (self.slide_ids()?, self.asked.borrow());
        let places: Vec<usize> = (1..=ids.len()).filter(|number| asked.slides.contains(&ids[number - 1])).collect();
        if places.len() == asked.slides.len() { Ok(places) } else { Err(hint("One of these slides was deleted. Select the slides, then start again.")) }
    }

    pub(crate) fn send_slides(&self, answer: &Answer) -> Result<(), HostError> {
        let slides = self.asked_slides()?;
        let is_pdf = answer.values.get("type").is_some_and(|t| t == "PDF");
        let (ending, mime) = if is_pdf { ("pdf", "application/pdf") } else { ("pptx", PPTX_MIME) };
        let name = format!("{} - {}", self.deck_name()?, numbers(&slides));
        let file = self.slides_file(&slides, is_pdf, answer)?;
        let draft = cc_ooxml::eml::draft(&name, "", &format!("{name}.{ending}"), mime, &file);
        // The mail app reads this file after we are done, so it stays until the next draft or the next start.
        let path = draft_path();
        std::fs::write(&path, draft).map_err(io)?;
        if overlay_bridge::open_file(&path) { Ok(()) } else { Err(HostError::Unsupported("No mail app opened the draft. Choose a mail app in the settings of Apple Mail, then try again.".into())) }
    }

    pub(crate) fn clean_up_dialog(&self) -> Result<Dialog, HostError> {
        let all: Vec<usize> = (0..PARTS.len()).collect();
        let bytes = self.deck_bytes()?;
        let (_, report) = sanitize_pptx_bytes(&bytes, &options(&all)).map_err(HostError::Io)?;
        let has_theirs = !thinkcell_shapes(&bytes).map_err(HostError::Io)?.is_empty();
        Ok(Dialog {
            id: "clean_up",
            title: "Clean Up".into(),
            text: "Saves a copy without what is ticked here. The open deck stays as it is.".into(),
            ok: "Save",
            fields: vec![
                self.save_field(format!("{} - clean", self.deck_name()?), &["pptx"])?,
                DialogField { key: "parts", kind: "list", label: "Take out", options: rows(&report, has_theirs), ..Default::default() },
            ],
            ..Default::default()
        })
    }

    pub(crate) fn clean_up(&self, answer: &Answer) -> Result<(), HostError> {
        let Some(path) = answer.values.get("path") else { return Ok(()) };
        self.is_no_open_deck(path)?;
        let (clean, _) = sanitize_pptx_bytes(&self.deck_bytes()?, &options(&ticked(answer, "parts"))).map_err(HostError::Io)?;
        write_copy(path, &clean, &format!("The clean copy “{}” is saved.", Path::new(path).file_name().unwrap_or_default().to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use crate::overlay_bridge::tests::NOTES;

    #[test]
    fn an_open_file_is_known_by_every_name() {
        let dir = std::env::temp_dir().join(format!("cc-same-file-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let [open, other] = ["deck.pptx", "other.pptx"].map(|name| dir.join(name));
        std::fs::write(&open, "x").unwrap();
        std::fs::write(&other, "x").unwrap();
        assert!(is_same_file(&open, &open));
        assert!(is_same_file(&open, &dir.join("sub/../deck.pptx")));
        assert!(!is_same_file(&open, &other));
        assert!(!is_same_file(&open, &dir.join("new.pptx")));
        assert!(!is_same_file(Path::new("Presentation1"), &dir.join("Presentation1")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_file_that_was_written_last_is_shown() {
        let dir = std::env::temp_dir().join(format!("cc-saved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let [first, second] = ["a.pptx", "b.pptx"].map(|name| dir.join(name));
        assert!(last_saved().is_err(), "nothing was written yet");
        for path in [&first, &second] {
            write_copy(path.to_str().unwrap(), b"x", "Slide 3 is saved.").unwrap();
        }
        assert!(write_copy(dir.join("none/c.pptx").to_str().unwrap(), b"x", "").is_err());
        assert_eq!(last_saved().unwrap(), second);
        assert_eq!(NOTES.take().last().unwrap(), "1 Slide 3 is saved. [Show in Finder: show_file]");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(last_saved().unwrap_err().to_string().contains("moved"), "it is gone");
    }

    #[test]
    fn a_crash_leaves_no_slides_behind() {
        // macOS gives no program a number above 99999.
        let (gone, gone_too) = (100_001, 100_002);
        let dir = std::env::temp_dir().join(format!("cc-left-{}", std::process::id()));
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let (own, other) = (std::process::id() as i32, std::os::unix::process::parent_id() as i32);
        let left: Vec<String> = [gone, own].into_iter().flat_map(deck_copies).collect();
        let near = [format!("cc-+{gone}-copy.pptx"), format!("cc-0{gone}-copy.pptx"), format!("cc-{gone}-copy.pptx.bak"), format!("my cc-{gone}-copy.pptx"), format!("cc-{gone}-slides.pptx")];
        let near = near.into_iter().chain(["cc-x-copy.pptx", "cc--copy.pptx", "cc-copy.pptx", "cc-draft.eml", "Plan.pptx"].map(String::from));
        let kept: Vec<String> = near.chain(deck_copies(other)).collect();
        for name in left.iter().chain(&kept) {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let [folder, link] = deck_copies(gone_too).map(|name| dir.join(name));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(elsewhere.join("Plan.pptx"), "x").unwrap();
        std::os::unix::fs::symlink(elsewhere.join("Plan.pptx"), &link).unwrap();
        // What a conversion made goes with its folder; that of a PowerPoint that runs stays.
        let [made, running] = [gone, other].map(|pid| dir.join(convert_folder(pid)));
        for folder in [&made, &running] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("x.png"), "x").unwrap();
        }

        clear_deck_copies(&dir);
        assert!(!made.exists() && running.is_dir());
        for name in &left {
            assert!(!dir.join(name).exists(), "{name} of a PowerPoint that is gone");
        }
        for name in &kept {
            assert!(dir.join(name).exists(), "{name} is not ours, or still needed");
        }
        assert!(folder.is_dir() && link.is_symlink() && elsewhere.join("Plan.pptx").exists());
        clear_deck_copies(&dir.join("none"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_slides_of_the_question_are_sent_or_saved_and_no_others() {
        const DECK: &[(&str, &str)] = &[("Name", "Plan.pptx"), ("FullName", "/Plan.pptx")];
        let answer = |json: &str| serde_json::from_str::<Answer>(json).unwrap();
        let file = std::env::temp_dir().join(format!("cc-asked-{}.pptx", std::process::id()));
        for (ask, id) in [(MacPowerPointHost::send_slides_dialog as fn(&MacPowerPointHost) -> _, "send_slides"), (MacPowerPointHost::save_slides_dialog, "save_slides")] {
            with_fake(None, &[], |app| {
                fake_says(&[("Count", 1), ("SlideID", 7), ("SlideIndex", 1)], DECK);
                let host = fake_host(app);
                ask(&host).unwrap();
                assert_eq!(host.asked.borrow().slides, [7], "{id}");
                assert_eq!(host.asked_slides().unwrap(), [1]);
                fake_says(&[("Count", 2), ("SlideID", 7), ("SlideIndex", 1)], DECK);
                host.asked.borrow_mut().slides = vec![8];
                let answer = answer(&format!(r#"{{"id": "{id}", "values": {{"path": "{}"}}}}"#, file.display()));
                let done = if id == "send_slides" { host.send_slides(&answer) } else { host.save_slides(&answer) };
                assert!(done.unwrap_err().to_string().contains("deleted"), "{id}: no other slide takes its place");
                assert!(!file.exists());
            });
        }
    }

    #[test]
    fn a_file_is_offered_next_to_the_deck() {
        type Said = &'static [(&'static str, &'static str)];
        const DECKS: [(Said, &str); 3] = [
            (&[("FullName", "/Work/Plan.pptx")], "/Work/Plan - clean"),
            (&[("FullName", "Presentation1")], "Plan - clean"),
            (&[("FullName", "https://example.com/Plan.pptx")], "Plan - clean"),
        ];
        for (deck, offered) in DECKS {
            with_fake(None, &[], |app| {
                fake_says(&[("Count", 1)], deck);
                assert_eq!(fake_host(app).save_field("Plan - clean".into(), &["pptx"]).unwrap().value, offered);
            });
        }
    }

    /// A question about these slides of a deck in which slide 1 has the id 101.
    fn asked_about(slides: &[usize]) -> Asked {
        Asked { slides: slides.iter().map(|number| 100 + *number as u32).collect(), pictures: to_picture(slides), ..Default::default() }
    }

    #[test]
    fn the_question_says_which_slides_have_example_numbers() {
        assert_eq!(examples_named(&[]), "");
        assert_eq!(examples_named(&[3]), " Slide 3 still has example numbers.");
        assert_eq!(examples_named(&[3, 5]), " Slides 3 and 5 still have example numbers.");
        assert_eq!(send_question(&[3], &examples_named(&[3])).text, "Slide 3 still has example numbers.");
        assert_eq!(send_question(&[3], &format!(" A PDF leaves out hidden slides: 3.{}", examples_named(&[3]))).text, "A PDF leaves out hidden slides: 3. Slide 3 still has example numbers.");
    }

    #[test]
    fn five_slides_are_shown_and_the_rest_is_a_number() {
        let png = || Ok(b"png".to_vec());
        let mut asked = asked_about(&[2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 14, 20]);
        let ids: Vec<u32> = std::iter::from_fn(|| {
            let id = asked.next_picture()?;
            let shown = asked.add_picture(png(), SLOW);
            assert_eq!(shown.is_some(), id == 108, "all at once, with the last one");
            if let Some(shown) = shown {
                assert_eq!(shown.slides.iter().map(|slide| (slide.number, slide.png.as_str())).collect::<Vec<_>>(), [2, 3, 4, 5, 8].map(|number| (number, "cG5n")));
                assert_eq!(shown.more, 7);
            }
            Some(id)
        })
        .collect();
        assert_eq!(ids, [102, 103, 104, 105, 108], "one at each look, and then never again");

        let mut one = asked_about(&[1]);
        assert_eq!(one.next_picture(), Some(101));
        let shown = one.add_picture(png(), SLOW).unwrap();
        assert_eq!((shown.slides.len(), shown.more), (1, 0), "a deck with one slide");
        assert_eq!(Asked::default().next_picture(), None, "no other question has pictures");
    }

    #[test]
    fn one_slow_or_missing_picture_means_none() {
        let slow = SLOW + Duration::from_millis(1);
        for (png, took) in [(Ok(b"png".to_vec()), slow), (Err(hint("refused")), SLOW)] {
            let mut asked = asked_about(&[2, 3, 4]);
            assert!(asked.add_picture(Ok(b"png".to_vec()), SLOW).is_none());
            assert_eq!(asked.next_picture(), Some(103));
            assert!(asked.add_picture(png, took).is_none());
            assert_eq!(asked.next_picture(), None, "nothing more is tried");
        }
    }

    #[test]
    fn a_picture_is_made_by_the_timer_and_leaves_no_file() {
        const DECK: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("SlideWidth", 720), ("SlideHeight", 540), ("Type", 2), ("ViewType", 9), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9)];
        const PLAN: &[(&str, &str)] = &[("FullName", "/Plan.pptx")];
        let path = picture_path();
        assert!(!path.to_string_lossy().contains("Plan"));
        let open = |app: &ComDispatch| {
            fake_says(DECK, PLAN);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            crate::show_dialog(MacPowerPointHost::send_slides_dialog);
        };
        let look = || crate::overlay_bridge::tests::look()["slide_pictures"].take();
        let (calls, _) = with_fake(None, DECK, |app| {
            open(app);
            std::fs::write(&path, "png").unwrap();
            assert_eq!(look(), serde_json::json!({ "slides": [{ "number": 1, "png": "cG5n" }], "more": 0 }));
            assert!(!path.exists(), "it is in the scene now");
            assert!(look().is_null(), "once");
            crate::ACTIVE_HOST.take();
        });
        let export = calls.iter().find(|call| call.0 == "Export").unwrap();
        assert_eq!(export.1[2..], [96.0, 72.0], "a deck of 4 : 3 keeps its shape");

        type End = fn();
        let ends: [(&str, End); 3] = [
            ("answered", || crate::answer_dialog(&serde_json::from_str(r#"{"id": "stop_waiting"}"#).unwrap())),
            ("another question", || crate::show_dialog(|host| Ok(host.scale_dialog()))),
            ("another deck", || fake_says(DECK, &[("FullName", "/Other.pptx")])),
        ];
        for (name, end) in ends {
            let (calls, _) = with_fake(None, DECK, |app| {
                open(app);
                end();
                assert!(look().is_null(), "{name}");
                crate::ACTIVE_HOST.take();
            });
            assert!(calls.iter().all(|call| call.0 != "Export"), "{name}");
        }
    }

    #[test]
    fn slides_are_named_in_a_sentence() {
        assert_eq!(named(&[3]), "Slide 3");
        assert_eq!(named(&[2, 3]), "Slides 2 and 3");
        assert_eq!(named(&[3, 4, 6]), "Slides 3, 4 and 6");
        assert_eq!(named(&[1, 2, 3, 8]), "Slides 1–3 and 8");
    }

    #[test]
    fn slide_numbers_are_short() {
        assert_eq!(numbers(&[2]), "2");
        assert_eq!(numbers(&[2, 4]), "2, 4");
        assert_eq!(numbers(&[1, 2, 4, 5, 6, 9]), "1, 2, 4–6, 9");
    }

    #[test]
    fn pdf_pages_skip_hidden_slides() {
        assert_eq!(pdf_pages(&[2, 4], &[]), [2, 4]);
        assert_eq!(pdf_pages(&[2, 4, 5, 6], &[1, 5]), [1, 3, 4]);
        assert!(pdf_pages(&[3], &[3]).is_empty());
    }

    #[test]
    fn slides_for_others_keep_what_shows_and_lose_what_is_private() {
        let options = private_parts();
        assert!(options.comments && options.notes && options.stickies && options.metadata_pii && options.chart_data && options.file_links);
        assert!(!options.hidden_slides && !options.animations && !options.transitions && !options.guides && !options.data_links && !options.icon_notes);
    }

    #[test]
    fn only_ticked_parts_are_taken_out() {
        let all: Vec<usize> = (0..PARTS.len()).collect();
        assert_eq!(options(&all), SanitizeOptions::default(), "every switch has a row");
        let some = options(&[1, 7]);
        assert!(some.notes && some.metadata_pii);
        assert!(!some.comments && !some.hidden_slides && !some.data_links);
    }

    #[test]
    fn the_rows_name_think_cell_when_its_data_goes() {
        let report = SanitizeReport { chart_data_removed: 3, notes_removed: 1, ..Default::default() };
        let last = |has_theirs| rows(&report, has_theirs).pop().unwrap();
        assert_eq!(last(false), "Data behind charts and objects (no longer editable): 3");
        assert_eq!(last(true), "Data behind charts and objects, think-cell's too (no longer editable): 3");
        assert_eq!(rows(&report, true)[1], "Slides with speaker notes: 1", "the other rows stay");

        const SLIDE: &[(&str, i32)] = &[("Count", 1), ("SlideID", 7), ("SlideIndex", 1), ("Type", 17), ("HasTable", 0)];
        const PLAIN: &[(&str, &str)] = &[("Name", "Plan.pptx"), ("FullName", "/Plan.pptx")];
        const THEIRS: &[(&str, &str)] = &[("Name", "Plan.pptx"), ("FullName", "/Plan.pptx"), (cc_core::ooxml::THINKCELL_TAG, "x")];
        for (texts, too) in [(PLAIN, ""), (THEIRS, ", think-cell's too (no longer editable)")] {
            for ask in [MacPowerPointHost::send_slides_dialog as fn(&MacPowerPointHost) -> Result<Dialog, HostError>, MacPowerPointHost::save_slides_dialog] {
                let dialog = with_fake(None, SLIDE, |app| {
                    fake_says(SLIDE, texts);
                    ask(&fake_host(app)).unwrap()
                })
                .1;
                let label = dialog.fields.iter().find(|field| field.key == "is_private").unwrap().label;
                assert_eq!(label, format!("Take out notes, comments, author names and the data behind charts and objects{too}"), "{}", dialog.id);
            }
        }
    }

    #[test]
    fn private_pdf_sanitizes_stickies_links_and_metadata_before_export() {
        use std::io::{Cursor, Read, Write};
        use zip::write::SimpleFileOptions;
        use zip::{ZipArchive, ZipWriter};

        let mut buf = Vec::new();
        {
            let mut z = ZipWriter::new(Cursor::new(&mut buf));
            let add = |z: &mut ZipWriter<Cursor<&mut Vec<u8>>>, name: &str, body: &str| {
                z.start_file(name, SimpleFileOptions::default()).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            };
            add(&mut z, "[Content_Types].xml", "<Types><Override PartName=\"/ppt/presentation.xml\" ContentType=\"x\"/><Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"x\"/><Override PartName=\"/ppt/slides/slide2.xml\" ContentType=\"x\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"x\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"x\"/></Types>");
            add(&mut z, "_rels/.rels", "<Relationships><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>");
            add(&mut z, "docProps/core.xml", "<cp:coreProperties><dc:creator>SECRETAUTHOR</dc:creator></cp:coreProperties>");
            add(&mut z, "docProps/app.xml", "<Properties><Company>SECRETCO</Company><TitlesOfParts>SECRETTITLE</TitlesOfParts></Properties>");
            add(&mut z, "ppt/presentation.xml", "<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/><p:sldId id=\"257\" r:id=\"rId2\"/></p:sldIdLst></p:presentation>");
            add(&mut z, "ppt/_rels/presentation.xml.rels", "<Relationships><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide2.xml\"/></Relationships>");
            add(&mut z, "ppt/slides/slide1.xml", "<p:sld><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/></p:nvSpPr><p:txBody><a:t>Keep me</a:t></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"CC_STICKY_1\"/></p:nvSpPr><p:txBody><a:t>SECRETSTICKY</a:t></p:txBody></p:sp></p:spTree></p:cSld></p:sld>");
            add(&mut z, "ppt/slides/_rels/slide1.xml.rels", "<Relationships><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"file:///Users/ana/SECRET.xlsx\" TargetMode=\"External\"/></Relationships>");
            add(&mut z, "ppt/slides/slide2.xml", "<p:sld show=\"0\"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/></p:nvSpPr><p:txBody><a:t>SECRETHIDDEN</a:t></p:txBody></p:sp></p:spTree></p:cSld></p:sld>");
            add(&mut z, "ppt/slides/_rels/slide2.xml.rels", "<Relationships/>");
            z.finish().unwrap();
        }

        let (clean, pages) = clean_pdf_source(&buf, &[1, 2], &[2]).unwrap();
        assert_eq!(pages, [1]);
        let mut zip = ZipArchive::new(Cursor::new(clean)).unwrap();
        let mut all = String::new();
        for i in 0..zip.len() {
            let mut s = String::new();
            zip.by_index(i).unwrap().read_to_string(&mut s).unwrap();
            all.push_str(&s);
        }
        assert!(all.contains("Keep me"));
        assert!(!all.contains("SECRET"), "private data leaked into PDF source: {all}");

        // Verify slides_file takes the sanitized SaveCopyAs path when is_private=true, and skips it when false.
        let answer_priv: Answer = serde_json::from_str(r#"{"id":"send_slides","values":{"type":"PDF","is_private":"true"}}"#).unwrap();
        let answer_pub: Answer = serde_json::from_str(r#"{"id":"send_slides","values":{"type":"PDF","is_private":"false"}}"#).unwrap();
        const ONE: &[(&str, i32)] = &[("Count", 1), ("SlideID", 7), ("SlideIndex", 1), ("Hidden", 0)];
        let (calls_priv, _) = with_fake(None, ONE, |app| {
            fake_says(ONE, &[("FullName", "/Plan.pptx")]);
            let _ = fake_host(app).slides_file(&[1], true, &answer_priv);
        });
        let (calls_pub, _) = with_fake(None, ONE, |app| {
            fake_says(ONE, &[("FullName", "/Plan.pptx")]);
            let _ = fake_host(app).slides_file(&[1], true, &answer_pub);
        });
        assert!(calls_priv.iter().any(|c| c.0 == "SaveCopyAs"), "private PDF must export from a sanitized copy");
        assert!(calls_pub.iter().all(|c| c.0 != "SaveCopyAs"), "non-private PDF keeps the direct path");
    }
}
