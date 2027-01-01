//! What the plugin keeps right across the whole deck: agenda lists and text fields.
//!
//! The tag on a text box says what it shows, and the tags on a divider slide which chapter starts there and in which theme
//! it was painted. The title of the presentation is the text on the title slide. That is all there is, so a slide that
//! PowerPoint moves, copies or deletes needs no record brought up to date.

use crate::arrange::tag;
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::dialog::{Answer, Dialog, DialogField};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::layouts::{boxed, is_strong, paragraph};
use crate::parts::{is_near, repaint, Paint, Part, PartTag, PARTS, TAG_PART};
use crate::take_over::forget_looks as forget_all_looks;
use crate::{hint, note, today_in};
use cc_charts::figure::{Frame, Gradient, Line as Stroke, Outline, Spot as Drawn};
use cc_charts::pattern::{self, Page};
use cc_charts::style::{Look, Style};
use cc_core::agenda::{around, drop_line, heading, list, new_name, number, siblings, slide_order, Chapter, Line, Tone};
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::persistence::PresentationSettings;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

#[path = "agenda.rs"]
mod agenda;
#[path = "sections.rs"]
mod sections;
#[path = "show.rs"]
mod show;

pub(crate) const TAG_FIELD: &str = "CC_FIELD";
const TAG_CHAPTER: &str = "CC_CHAPTER";
/// What that tag says on the agenda slide.
const AGENDA_SLIDE: &str = "agenda";
/// And on the title slide.
const TITLE_SLIDE: &str = "title";
/// On a title or section slide, and in its layout: see [`Dress`].
const TAG_SECTION: &str = "CC_SECTION";
/// On a new title slide, until somebody types a title.
const NEW_TITLE: &str = "Title of the presentation";
/// Fits in the line of a tracker on every slide size.
const TRACKER_LETTERS: usize = 90;
/// No title gets smaller than this by itself.
const LEAST_TITLE_PT: f64 = 20.0;
const PP_LAYOUT_TITLE: i32 = 1;
const PP_PLACEHOLDER_SUBTITLE: i32 = 4;
const MSO_SHAPE_RECTANGLE: i32 = 1;
const MSO_PLACEHOLDER: i32 = 14;
const MSO_TEXT_BOX: i32 = 17;
/// Slide number, header, footer and date.
const PP_PLACEHOLDERS_OF_THE_PAGE: std::ops::RangeInclusive<i32> = 13..=16;
const NOT_A_SECTION: &str = "The agenda and the title slide cannot be a section. New Section adds a slide for one.";
const MSO_SEND_TO_BACK: i32 = 1;
const MSO_ANCHOR_TOP: i32 = 1;
const MSO_ANCHOR_MIDDLE: i32 = 3;
const MSO_ANCHOR_BOTTOM: i32 = 4;
/// Between two looks at the deck.
const PAUSE: Duration = Duration::from_millis(500);
/// Looks at the slide without a change until PowerPoint counts as done.
const PATIENCE: usize = 4;
const GREY_RGB: u32 = 0x6B7280;
/// Height of a line in a new field.
const FIELD_PT: f64 = 22.0;
const PP_AUTO_SIZE_SHAPE_TO_FIT_TEXT: i32 = 1;
const PP_DATE_TIME_SHORT: i32 = 1;
const PP_PLACEHOLDER_BODY: i32 = 2;
const MSO_AUTO_SIZE_TEXT_TO_FIT_SHAPE: i32 = 2;
const MSO_THEME_COLOR_TEXT_1: i32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Agenda,
    CaseCode,
    CaseName,
    FilePath,
    /// PowerPoint keeps this one up to date itself.
    Date,
    Section,
    /// The name of its chapter, large on a section slide.
    Chapter,
    Number,
    /// The title of the presentation, wherever it is repeated.
    Title,
    /// The same on the title slide, the only place that keeps it.
    Cover,
    /// The title and the section, at the top of a slide.
    Tracker,
    /// On the slide of a sub-section: the name of its section, and the list of all sub-sections in that.
    Around,
    Siblings,
    /// The list on the agenda slide. Its look in the tag: the levels, the size of the sections, the theme and where the
    /// lines lead to.
    Contents,
}

/// How the tag says it, and how the dialog does.
const FIELDS: [(Field, &str, &str); 14] = [
    (Field::CaseCode, "case_code", "Case code"),
    (Field::CaseName, "case_name", "Case name"),
    (Field::FilePath, "file_path", "File path"),
    (Field::Date, "date", "Date"),
    (Field::Title, "title", "Presentation title"),
    (Field::Section, "section", "Section"),
    (Field::Agenda, "agenda", "Agenda"),
    (Field::Chapter, "chapter_name", "Section title"),
    (Field::Number, "chapter_number", "Section number"),
    (Field::Around, "around", "Section name"),
    (Field::Siblings, "sub_agenda", "Sub-sections"),
    (Field::Contents, "agenda_slide", "Agenda list"),
    (Field::Cover, "cover_title", "Title"),
    (Field::Tracker, "tracker", "Tracker"),
];

/// The fields the dialog can insert; the others only come with a slide of their own.
fn offered() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map_while(|(field, _, label)| (*field != Field::Chapter).then_some(*label))
}

/// A name as it is kept, from a title that may be broken into lines.
pub(crate) fn one_line(typed: &str) -> String {
    typed.split(['\r', '\n', '\u{b}']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The chapter that starts on a slide with this tag, if any. `None` for a slide that cannot start one.
fn starting(tag: Option<&str>) -> Option<Option<Chapter>> {
    tag.map_or(Some(None), |json| serde_json::from_str(json).ok().map(Some))
}

/// The name of a section made from a slide with this title.
fn name_from(title: Option<&str>) -> Option<String> {
    title.map(one_line).filter(|name| !name.is_empty())
}

/// Whether a shape shows something. `placeholder` is its kind of placeholder, when it is one.
fn is_content(kind: i32, text: Option<&str>, placeholder: Option<i32>) -> bool {
    if placeholder.is_some_and(|kind| PP_PLACEHOLDERS_OF_THE_PAGE.contains(&kind)) {
        return false;
    }
    // An empty placeholder or text box shows nothing, unlike an empty rectangle.
    text.filter(|_| matches!(kind, MSO_PLACEHOLDER | MSO_TEXT_BOX)).is_none_or(|text| !text.trim().is_empty())
}

/// Where the list of chapters stands on a section slide of 960 x 540 pt: its top, the size of its text and the room
/// behind each line. A long list starts higher, and then gets smaller.
fn list_place(lines: usize) -> (f64, f64, f64) {
    let gaps = lines.saturating_sub(1) as f64;
    let step = (146.0 / gaps.max(1.0)).min(24.0);
    let size = (step * 0.6).min(14.0);
    // The first baseline, a little under the top of the text.
    let first = (516.0 - step * gaps).min(440.0);
    (first - 0.94 * size, size, step - 1.22 * size)
}

/// How a slide of ours is painted. Its tag says "slate cover", "slate section" or "slate sub", and just "slate" for a
/// section or sub-section from before there were three kinds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dress {
    look: Look,
    page: Page,
}

/// How the tag ends, and how the layout is called.
const PAGES: [(Page, &str, &str); 3] = [(Page::Title, " cover", "Title Slide"), (Page::Chapter, " section", "Section Slide"), (Page::SubChapter, " sub", "Sub-section Slide")];

impl Dress {
    fn names(self) -> (&'static str, &'static str) {
        PAGES.iter().find(|(page, ..)| *page == self.page).map_or(("", ""), |(_, end, name)| (end, name))
    }

    fn tag(self) -> String {
        format!("{}{}", self.look.id(), self.names().0)
    }

    fn from_tag(tag: &str) -> Dress {
        let page = PAGES.iter().find_map(|(page, end, _)| Some((tag.strip_suffix(end)?, *page)));
        let (id, page) = page.unwrap_or((tag, Page::Chapter));
        Dress { look: Look::from_id(id), page }
    }

    fn title(self) -> Field {
        if self.page == Page::Title { Field::Cover } else { Field::Chapter }
    }
}

fn page_at(level: u8) -> Page {
    if level == 0 { Page::Chapter } else { Page::SubChapter }
}

/// The texts of a slide of ours besides its title, and what a new one says. An empty text has no font to set.
fn fields_on(page: Page) -> &'static [(Field, &'static str)] {
    match page {
        // The places of its layout: [`cover_places`].
        Page::Title => &[],
        Page::Chapter => &[(Field::Number, " "), (Field::Agenda, " ")],
        Page::SubChapter => &[(Field::Number, " "), (Field::Around, " "), (Field::Siblings, " ")],
    }
}

/// How a theme paints a text of these slides at 960 x 540 pt. The lists have [`list_place`].
fn page_paint(field: Field, dress: Dress) -> Paint {
    let s = dress.look.style();
    let at = |left, top, width, height| RectPt { left, top, width, height };
    let is_sub = dress.page == Page::SubChapter;
    let [text, quiet] = if is_sub { [s.ink, s.soft] } else { [s.section[1], s.section[2]] };
    // The title font of some themes runs small.
    let title = |usual, larger| if s.title_pt > 32.0 { larger } else { usual };
    let (place, font, size_pt, text_rgb) = match field {
        Field::Cover => (at(44.0, 96.0, 544.0, 250.0), &s.font_title, title(72.0, 76.0), text),
        Field::Chapter if is_sub => (at(44.0, 214.0, 480.0, 176.0), &s.font_title, title(48.0, 56.0), text),
        Field::Chapter => (at(44.0, 133.0, 480.0, 240.0), &s.font_title, title(62.0, 72.0), text),
        // Two lines high and set to the bottom, so that a long name does not run into the title.
        Field::Around => (at(44.0, 164.5, 480.0, 40.0), &s.font, 16.0, quiet),
        _ => (at(44.0, 41.0, 160.0, 26.0), &s.font_numbers, 20.0, if is_sub { s.accent } else { text }),
    };
    Paint {
        at: place,
        fill: None,
        line: None,
        font: font.clone(),
        size_pt,
        text_rgb,
        // A theme without a strong cut of its font gets bold.
        is_bold: Some(matches!(field, Field::Cover | Field::Chapter) && *font == s.font),
        is_underlined: Some(false),
        is_centered: Some(false),
    }
}

/// The places of a title slide besides its title, with what each asks for. They stand where the drawing of no theme
/// does. An empty one is only seen while the slide is edited.
fn cover_places(look: Look) -> [(&'static str, Paint); 6] {
    let dress = Dress { look, page: Page::Title };
    let s = look.style();
    // The first one takes the second line of a slide that is made into a title slide.
    [
        ("Subtitle", (44.0, 384.0, 460.0), 24.0, s.section[1]),
        ("Client name", (44.0, 60.0, 270.0), 14.0, s.section[2]),
        ("Kind of document", (324.0, 60.0, 270.0), 14.0, s.section[2]),
        ("Date", (44.0, 80.0, 270.0), 14.0, s.section[2]),
        ("Presenter or team", (324.0, 80.0, 270.0), 14.0, s.section[2]),
        ("Confidentiality note", (44.0, 502.0, 190.0), 14.0, s.section[2]),
    ]
    .map(|(prompt, (left, baseline, width), size_pt, text_rgb)| {
        let height = if size_pt > 14.0 { 60.0 } else { 18.0 };
        let at = RectPt { left, top: baseline - 0.94 * size_pt, width, height };
        (prompt, Paint { at, font: s.font.clone(), size_pt, text_rgb, is_bold: Some(false), ..page_paint(Field::Cover, dress) })
    })
}

fn anchor_of(field: Field, page: Page) -> i32 {
    match field {
        Field::Cover | Field::Around => MSO_ANCHOR_BOTTOM,
        // So that one and three lines sit well too.
        Field::Chapter if page == Page::Chapter => MSO_ANCHOR_MIDDLE,
        _ => MSO_ANCHOR_TOP,
    }
}

/// The font and color of a line in the list of a section slide.
fn line_look(dress: Dress, is_current: bool) -> (&'static str, u32) {
    let s = dress.look.style();
    let [strong, quiet] = if dress.page == Page::SubChapter { [s.ink, s.soft] } else { [s.section[1], s.section[2]] };
    if is_current { (&s.font_strong, strong) } else { (&s.font, quiet) }
}

/// A layout we made that no slide has any more. Its name would tell what the deck looked like for somebody else.
fn is_spare(layout: Option<&str>, used: &[Option<String>]) -> bool {
    layout.is_some_and(|tag| used.iter().all(|used| used.as_deref() != Some(tag)))
}

/// Whether a title has to get smaller: more than three lines, or a word that is cut in two.
fn needs_less(lines: &[String]) -> bool {
    // Where somebody broke the lines by hand, a smaller size does not make them fewer.
    let wanted = lines.iter().filter(|line| line.ends_with(['\r', '\u{b}'])).count() + 1;
    // Chinese and Japanese lines may end anywhere.
    let is_letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && c < '\u{2E80}');
    lines.len() > wanted.max(3) || lines.windows(2).any(|pair| is_letter(pair[0].chars().last()) && is_letter(pair[1].chars().next()))
}

/// Tells whether a text is still the one it was made for. FNV-1a.
fn stamp(text: &str) -> String {
    format!("{:08x}", text.bytes().fold(0x811C_9DC5_u32, |number, byte| (number ^ u32::from(byte)).wrapping_mul(0x0100_0193)))
}

/// The size we gave a title, from the look in its tag: "58 1a2b3c4d", the size and the stamp of the text it fits.
fn size_in(look: &str) -> Option<f64> {
    look.split(' ').next()?.parse().ok()
}

fn sample_tracker() -> &'static str {
    PARTS.iter().find(|part| part.0 == Part::Tracker).map_or("", |part| part.3)
}

/// Ends with "…" where it is longer than this.
fn cut(text: &str, letters: usize) -> String {
    if text.chars().count() <= letters {
        return text.into();
    }
    format!("{}…", text.chars().take(letters - 1).collect::<String>().trim_end())
}

/// What a text box shows, from its tags. A tracker from before it showed the title follows the section, or nothing yet.
fn read_spot(tag: Option<&str>, part: Option<&str>, text: &str) -> Option<(Field, String)> {
    let is_tracker = part.and_then(|json| serde_json::from_str::<PartTag>(json).ok()).is_some_and(|tag| tag.part == Part::Tracker);
    match tag {
        None if is_tracker => Some((Field::Tracker, String::new())),
        Some("section") if is_tracker => Some((Field::Tracker, stamp(text))),
        tag => read_tag(tag?),
    }
}

/// The tag of an agenda list also tells the level of each line, with a star behind the current one: "01*0". The text
/// alone does not.
pub(crate) fn read_tag(tag: &str) -> Option<(Field, String)> {
    let (name, look) = tag.split_once(' ').unwrap_or((tag, ""));
    let (field, ..) = FIELDS.iter().find(|(_, known, _)| *known == name)?;
    Some((*field, look.to_string()))
}

fn write_tag(field: Field, look: &str) -> String {
    let name = FIELDS.iter().find(|(f, ..)| *f == field).map_or("", |(_, name, _)| name);
    format!("{name} {look}").trim_end().to_string()
}

/// What the text boxes of the plugin depend on.
#[derive(Debug, Clone, Default, PartialEq)]
struct Deck {
    path: String,
    case_code: String,
    case_name: String,
    slides: Vec<(u32, Option<Chapter>)>,
    agendas: Vec<u32>,
    title_slide: Option<u32>,
    /// What stands on the title slide, once somebody typed it.
    title: Option<String>,
    /// The page of the first slide.
    first_page: i32,
    /// PowerPoint's own sections.
    sections: Vec<sections::Section>,
    /// The section slides without the right heading there, with the id of the one they had.
    homes: sections::Homes,
}

impl Deck {
    fn chapters(&self) -> Vec<Option<Chapter>> {
        self.slides.iter().map(|(_, chapter)| chapter.clone()).collect()
    }

    fn ids(&self) -> Vec<u32> {
        self.slides.iter().map(|(id, _)| *id).collect()
    }

    /// The text of a field on a slide, and the look of its lines for the tag. `None` when it is not up to us.
    fn text(&self, field: Field, slide: u32) -> Option<(String, String)> {
        let at = self.slides.iter().position(|(id, _)| *id == slide)?;
        // An empty box could not be seen.
        let or_label = |text: &str| {
            let label = FIELDS.iter().find(|(f, ..)| *f == field).map_or("", |(.., label)| label);
            if text.is_empty() { format!("[{label}]") } else { text.to_string() }
        };
        let section = || {
            let around = || self.sections.iter().rfind(|s| s.first.is_some_and(|first| first <= at));
            let own = || around().filter(|s| !s.is_ours).map(|s| s.name.clone());
            heading(&self.chapters(), at).or_else(own)
        };
        let text = match field {
            Field::Agenda => {
                let lines = list(&self.chapters(), at);
                let look = lines.iter().map(|l| format!("{}{}", l.level, if l.tone == Tone::Current { "*" } else { "" })).collect();
                let names: Vec<&str> = lines.iter().map(|l| l.name.as_str()).collect();
                return Some((or_label(&names.join("\r")), look));
            }
            Field::Contents => {
                let lines = list(&self.chapters(), at);
                if lines.is_empty() {
                    return Some((agenda::SAMPLE.into(), agenda::TOPICS.into()));
                }
                let pages = (self.first_page..).zip(&self.slides).filter(|(_, (_, chapter))| chapter.is_some());
                let text: Vec<String> = lines.iter().zip(pages).map(|(line, (page, _))| format!("{}\t{page}", line.name)).collect();
                return Some((text.join("\r"), lines.iter().map(|line| line.level.to_string()).collect()));
            }
            Field::Siblings => {
                // Only up to us where a chapter starts.
                self.slides[at].1.as_ref()?;
                let there = siblings(&self.chapters(), at);
                let names: Vec<&str> = there.iter().filter_map(|i| Some(self.slides[*i].1.as_ref()?.name.as_str())).collect();
                return Some((names.join("\r"), there.iter().map(|i| if *i == at { "0*" } else { "0" }).collect()));
            }
            Field::Tracker => {
                let section = section().map(|name| cut(&name, TRACKER_LETTERS * 3 / 5));
                let line = match (&self.title, section) {
                    (None, None) => return Some((sample_tracker().into(), String::new())),
                    (None, Some(section)) => section,
                    (Some(title), section) => {
                        let end = section.map_or(String::new(), |section| format!("  |  {section}"));
                        cut(title, TRACKER_LETTERS - end.chars().count()) + &end
                    }
                };
                let look = stamp(&line);
                return Some((line, look));
            }
            Field::Date | Field::Cover => return None,
            // The slide of its section may be gone. A space, as an empty text has no font to keep.
            Field::Around => around(&self.chapters(), at).and_then(|i| self.slides[i].1.as_ref()).map_or(" ".into(), |c| c.name.clone()),
            Field::Chapter => self.slides[at].1.as_ref()?.name.clone(),
            // The look is the agenda it leads back to.
            Field::Number => return Some((number(&self.chapters(), at)?, self.agendas.first().map(u32::to_string).unwrap_or_default())),
            Field::CaseCode => or_label(&self.case_code),
            Field::CaseName => or_label(&self.case_name),
            Field::FilePath => or_label(&self.path),
            Field::Title => or_label(self.title.as_deref().unwrap_or_default()),
            Field::Section => or_label(&section().unwrap_or_default()),
        };
        Some((text, String::new()))
    }

    /// Tells whether the lines of an agenda lead to these section slides.
    fn links(&self) -> String {
        let ids: Vec<String> = self.slides.iter().filter(|(_, chapter)| chapter.is_some()).map(|(id, _)| id.to_string()).collect();
        stamp(&ids.join(" "))
    }

    /// All slides in their new order, when a list holds the names it had in the deck `was` in another order.
    fn moved(&self, was: &Deck, spot: &Spot) -> Option<Vec<u32>> {
        let at = was.slides.iter().position(|(id, _)| *id == spot.slide)?;
        let chapters = was.chapters();
        let shown: Vec<usize> = match spot.field {
            Field::Siblings => siblings(&chapters, at),
            Field::Agenda | Field::Contents => (0..chapters.len()).filter(|i| chapters[*i].is_some()).collect(),
            _ => return None,
        };
        let shown: Vec<u32> = shown.into_iter().map(|i| was.slides[i].0).collect();
        let mut left: Vec<(u32, String)> = shown.iter().copied().zip(agenda::names_in(&was.text(spot.field, spot.slide)?.0)).collect();
        // Cutting and pasting a line leaves empty ones.
        let names = agenda::names_in(&spot.text).into_iter().filter(|name| !name.is_empty());
        let order = names.map(|name| left.iter().position(|(_, shown)| *shown == name).map(|i| left.remove(i).0)).collect::<Option<Vec<u32>>>()?;
        if !left.is_empty() || order == shown {
            return None;
        }
        // Slides may have come and gone since: every other line stays where it is.
        let starts: Vec<u32> = self.slides.iter().filter(|(_, chapter)| chapter.is_some()).map(|(id, _)| *id).collect();
        let mut next = order.iter().filter(|id| starts.contains(id));
        let lines = starts.iter().map(|id| if order.contains(id) { next.next().unwrap_or(id) } else { id });
        let lines: Vec<usize> = lines.filter_map(|id| starts.iter().position(|start| start == id)).collect();
        Some(slide_order(&self.chapters(), &lines).into_iter().map(|i| self.slides[i].0).collect())
    }

    /// The chapters by slide, with the names that were typed into a list or over a title when the deck was still `was`.
    fn renamed(&self, was: &Deck, spot: &Spot) -> Option<Vec<(u32, Chapter)>> {
        let at = was.slides.iter().position(|(id, _)| *id == spot.slide)?;
        let chapters = was.chapters();
        let title = || vec![one_line(&spot.text)];
        let (shown, names) = match spot.field {
            Field::Chapter => (vec![at], title()),
            Field::Around => (around(&chapters, at).into_iter().collect(), title()),
            Field::Siblings => (siblings(&chapters, at), agenda::names_in(&spot.text)),
            _ => ((0..chapters.len()).filter(|i| chapters[*i].is_some()).collect(), agenda::names_in(&spot.text)),
        };
        if names.len() != shown.len() || names.iter().any(String::is_empty) {
            return None;
        }
        let name = |id: u32| shown.iter().position(|i| was.slides[*i].0 == id).map(|i| names[i].clone());
        let chapter = |(id, now): &(u32, Option<Chapter>)| now.clone().map(|c| (*id, Chapter { name: name(*id).unwrap_or(c.name), ..c }));
        Some(self.slides.iter().filter_map(chapter).collect())
    }

    fn is_right(&self, spot: &Spot) -> bool {
        let is_as_made = || spot.look.split_once(' ').is_none_or(|(_, made_for)| made_for == stamp(&one_line(&spot.text)));
        let text = self.text(spot.field, spot.slide);
        let says = |look: &str| text.as_ref().is_none_or(|text| (text.0.as_str(), text.1.as_str()) == (&spot.text, look));
        match spot.field {
            Field::Contents => {
                let mut look = spot.look.split(' ');
                let levels = look.next().unwrap_or_default();
                let has_topics = levels == agenda::TOPICS && spot.text != agenda::SAMPLE;
                has_topics || (says(levels) && look.nth(2) == Some(&self.links()))
            }
            Field::Cover => is_as_made(),
            // The large title may be broken into lines by hand.
            Field::Chapter => is_as_made() && text.is_none_or(|(text, _)| one_line(&spot.text) == one_line(&text)),
            Field::Tracker => {
                let is_ours = if spot.look.is_empty() { spot.text == sample_tracker() } else { spot.look == stamp(&spot.text) };
                !is_ours || says(&spot.look)
            }
            _ => says(&spot.look),
        }
    }
}

/// A text box of the plugin as it is now.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    slide: u32,
    shape: u32,
    field: Field,
    /// See [`read_tag`].
    look: String,
    text: String,
}

#[derive(Debug, PartialEq)]
enum Todo {
    Nothing,
    /// A name was typed into the list with this shape id.
    Rename(u32, Vec<(u32, Chapter)>),
    /// The same for the title of the presentation.
    Retitle(u32, String),
    /// Lines of the list with this shape id were moved: the slides belong into this order.
    Move(u32, Vec<u32>),
    /// Slides were moved or deleted: do it again together with the text, starting from this order.
    Reorder(Vec<u32>),
    Sync,
}

const MAX_SEEN_KNOWN: usize = 64;

/// PowerPoint tells nobody when slides move, so each look at the deck has to find out.
#[derive(Default)]
struct Seen {
    calm: Option<(Deck, Vec<Spot>)>,
    /// What was taken care of already, and the deck before that. It comes back when the text is undone, or when it failed.
    known: Vec<(Deck, Vec<Spot>, Option<Deck>)>,
    /// The active slide at the last calm look, one undo away.
    was: Option<(u32, Vec<ShapeSnapshot>)>,
    last_look: Option<Instant>,
}

impl Seen {
    /// `spots` are the lists and what is on the active slide, `others` finds the text boxes on all other slides.
    fn decide(&mut self, deck: Deck, spots: Vec<Spot>, others: impl FnOnce() -> Vec<Spot>) -> Todo {
        if self.known.iter().any(|(d, s, _)| (d, s) == (&deck, &spots)) {
            return Todo::Nothing;
        }
        let has_changed = self.calm.as_ref().is_none_or(|(was, _)| *was != deck);
        // The title changes by typing, everything else in other ways.
        let has_moved = self.calm.as_ref().is_none_or(|(was, _)| Deck { title: was.title.clone(), ..deck.clone() } != *was);
        let was = self.calm_at(&deck.path);
        let in_list = deck.renamed_in_list(was);
        // The same headings are not tried again and again, whatever slide is in front.
        let are_headings_right = self.known.iter().any(|(d, ..)| *d == deck) || deck.are_headings_right(was);
        if are_headings_right && spots.iter().all(|s| deck.is_right(s)) && !(has_changed && others().iter().any(|s| !deck.is_right(s))) {
            // Undone all the way. Should it happen again, it is new.
            self.known.retain(|(.., before)| before.as_ref() != Some(&deck));
            self.calm = Some((deck, spots));
            return Todo::Nothing;
        }
        let typed = self.calm.as_ref().and_then(|(was, were)| {
            let holds_names = |s: &Spot| match s.field {
                Field::Agenda | Field::Siblings | Field::Contents => true,
                Field::Chapter | Field::Around | Field::Title | Field::Cover => !deck.is_right(s),
                _ => false,
            };
            let is_typed = |s: &&Spot| holds_names(s) && were.iter().any(|w| (w.slide, w.shape) == (s.slide, s.shape) && w.text != s.text);
            let named: Vec<&Spot> = spots.iter().filter(is_typed).collect();
            // Nobody types into two boxes while slides change: Undo brought back old ones.
            let are_old = has_moved && named.len() > 1;
            let names = |s: &Spot| match s.field {
                Field::Cover => (deck.title_slide == Some(s.slide)).then(|| Todo::Retitle(s.shape, s.text.clone())),
                Field::Title => deck.title_slide.map(|_| one_line(&s.text)).filter(|title| !title.is_empty()).map(|title| Todo::Retitle(s.shape, title)),
                _ => match deck.moved(was, s) {
                    // An old list that came back with the slides is no new name either.
                    Some(order) => (order != deck.ids()).then(|| Todo::Move(s.shape, order)),
                    None => deck.renamed(was, s).map(|slides| Todo::Rename(s.shape, slides)),
                },
            };
            named.into_iter().filter(|_| !are_old).find_map(names)
        });
        // No list has the shape id 0.
        let typed = typed.or(in_list.map(|slides| Todo::Rename(0, slides)));
        if has_moved && typed.is_some() {
            // The typing is no longer one undo away.
            self.was = None;
        }
        let todo = match (typed, &self.calm) {
            (Some(typed), _) => typed,
            (None, Some((was, _))) if has_changed => {
                let of_slides = Deck {
                    slides: was.slides.clone(),
                    agendas: was.agendas.clone(),
                    title_slide: was.title_slide,
                    title: was.title.clone(),
                    sections: was.sections.clone(),
                    homes: was.homes.clone(),
                    ..deck.clone()
                };
                // Among somebody else's sections, a slide moved by its index can land in the wrong one. Ours are put right.
                let is_same = |s: &sections::Section| was.sections.iter().any(|w| (&w.id, &w.name) == (&s.id, &s.name));
                let only_slides = of_slides == *was && was.has_only_ours() && deck.sections.iter().all(is_same);
                let none_is_new = deck.slides.iter().all(|slide| was.slides.contains(slide));
                let is_safe = self.was.is_some() && only_slides && none_is_new;
                if is_safe { Todo::Reorder(was.ids()) } else { Todo::Sync }
            }
            _ => Todo::Sync,
        };
        // A field that was typed over looks the same before and after: nothing would tell that it was undone.
        let is_restored = !has_changed && todo == Todo::Sync;
        let before = self.calm.as_ref().filter(|_| !is_restored).map(|(was, _)| was.clone());
        if self.known.len() >= MAX_SEEN_KNOWN {
            let drop_count = self.known.len() + 1 - MAX_SEEN_KNOWN;
            self.known.drain(..drop_count);
        }
        self.known.push((deck, spots, before));
        todo
    }
}

/// Where a new field goes at the left margin: above the ones that are there already.
fn bottom_spot(bottom: f64, shapes: &[ShapeSnapshot]) -> f64 {
    let is_free = |top: &f64| shapes.iter().all(|s| s.bounds_pt.left != 36.0 || (s.bounds_pt.top - top).abs() > FIELD_PT / 2.0);
    (1..).map(|row| bottom - FIELD_PT * f64::from(row)).find(is_free).unwrap_or(0.0)
}

/// Which lines of a list are the current one, from the look in its tag.
fn current_lines(look: &str) -> Vec<bool> {
    let levels = look.char_indices().filter(|(_, c)| c.is_ascii_digit());
    levels.map(|(at, _)| look[at + 1..].starts_with('*')).collect()
}

/// A paint for 960 x 540 pt on a slide of this size.
fn sized(mut paint: Paint, width: f64, height: f64) -> Paint {
    let k = height / 540.0;
    let at = paint.at;
    paint.at = RectPt { left: at.left * k, top: at.top * k, width: (at.width * k).min(width - 88.0 * k), height: at.height * k };
    paint.size_pt = (paint.size_pt * k).round();
    paint
}

/// One piece of a theme's drawing as part of a picture, `k` times as large.
fn piece_spot(piece: &pattern::Piece, k: f64) -> Drawn {
    let [x, y, width, height] = piece.at.map(|v| v * k);
    let frame = Frame { x, y, width, height };
    let scaled = |steps: &[[pattern::Point; 3]]| steps.iter().map(|step| step.map(|(x, y)| (x * k, y * k))).collect();
    let outline = match &piece.shape {
        pattern::Shape::Rectangle => Outline::Rounded { frame, radius: 0.0 },
        pattern::Shape::Oval => Outline::Oval(frame),
        pattern::Shape::RoundTop => {
            // A half circle on top of a box, as two curves.
            let (r, c) = (width / 2.0, width / 2.0 * 0.5523);
            let (left, right, middle, top, foot) = (x, x + width, x + r, y, y + height);
            let line = |at: pattern::Point| [at, at, at];
            let steps = vec![
                line((left, foot)),
                line((left, top + r)),
                [(left, top + r - c), (middle - c, top), (middle, top)],
                [(middle + c, top), (right, top + r - c), (right, top + r)],
                line((right, foot)),
            ];
            Outline::Path { steps, is_closed: true }
        }
        pattern::Shape::Path { steps, is_closed } => Outline::Path { steps: scaled(steps), is_closed: *is_closed },
    };
    let (mut fill, mut line, mut gradient) = (None, None, None);
    match &piece.paint {
        pattern::Paint::Plain(rgb) => fill = Some(*rgb),
        pattern::Paint::Gradient { angle, stops } => gradient = Some(Gradient { angle: *angle, stops: stops.clone() }),
        pattern::Paint::Line { rgb, weight_pt } => line = Some(Stroke { rgb: *rgb, weight_pt: weight_pt * k, is_dashed: false, ends: Default::default(), clear: 0.0 }),
    }
    Drawn { name: String::new(), row: None, role: Default::default(), own: fill.unwrap_or(0), state: Default::default(), outline, fill, line, turn: 0.0, joint: None, gradient, text: None }
}

/// The title slide of a theme as the pane shows it: its drawing, its title and the line below, without the ground.
// lean: the other places of a title slide are left out, as they are too small to read in a picture.
pub(crate) fn cover_picture(look: Look, (width, height): (f64, f64)) -> Vec<Drawn> {
    let style = look.style();
    let k = height / 540.0;
    let mut spots: Vec<Drawn> = pattern::drawing(style, Page::Title, width / k).iter().map(|piece| piece_spot(piece, k)).collect();
    let [(_, subtitle), ..] = cover_places(look);
    let title = page_paint(Field::Cover, Dress { look, page: Page::Title });
    for (says, paint, anchor) in [("Title Slide", title, anchor_of(Field::Cover, Page::Title)), ("Subtitle", subtitle, MSO_ANCHOR_TOP)] {
        let paint = sized(paint, width, height);
        let line = paragraph(says, paint.size_pt, paint.text_rgb, is_strong(&paint, style));
        spots.push(boxed(says.into(), &paint, 0.0, (0.0, 0.0), anchor, vec![line]));
    }
    spots
}

/// The fewest moves that bring the slides into this order: which one goes to which index.
fn moves(now: &[u32], want: &[u32]) -> Vec<(u32, usize)> {
    // The most slides that are in the right order among themselves stay where they are.
    let mut stays: Vec<Vec<u32>> = Vec::new();
    let place = |id: u32| want.iter().position(|w| *w == id);
    for id in now {
        let before = stays.iter().filter(|chain| chain.last().is_some_and(|last| place(*last) < place(*id)));
        let longest = before.max_by_key(|chain| chain.len()).cloned().unwrap_or_default();
        stays.push([longest, vec![*id]].concat());
    }
    let stays = stays.into_iter().max_by_key(Vec::len).unwrap_or_default();
    let mut slides = now.to_vec();
    let mut steps = Vec::new();
    for (i, id) in want.iter().enumerate().filter(|(_, id)| !stays.contains(id)) {
        slides.retain(|s| s != id);
        let to = i.checked_sub(1).and_then(|i| slides.iter().position(|s| *s == want[i])).map_or(0, |at| at + 1);
        slides.insert(to, *id);
        steps.push((*id, to));
    }
    steps
}

/// What makes the change from `goal` to `want` again: the slides to delete and the moves. A slide that came in since then
/// stays behind the same one.
fn put_back(now: &[u32], goal: &[u32], want: &[u32]) -> (Vec<u32>, Vec<(u32, usize)>) {
    let (gone, left): (Vec<u32>, Vec<u32>) = now.iter().partition(|id| goal.contains(id) && !want.contains(id));
    let mut order: Vec<u32> = want.iter().copied().filter(|id| left.contains(id)).collect();
    for (i, id) in left.iter().enumerate().filter(|(_, id)| !want.contains(id)) {
        let at = i.checked_sub(1).and_then(|i| order.iter().position(|o| *o == left[i])).map_or(0, |at| at + 1);
        order.insert(at, *id);
    }
    let steps = moves(&left, &order);
    (gone, steps)
}

/// Slides that PowerPoint moved or deleted, on the way back to where they were.
struct Ordering {
    /// The path of the deck. Another one may have slides with the same ids.
    deck: String,
    goal: Vec<u32>,
    want: Vec<u32>,
    slide: u32,
    shapes: Vec<ShapeSnapshot>,
    idle: usize,
    is_lost: bool,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
    static ORDERING: RefCell<Option<Ordering>> = const { RefCell::new(None) };
    /// A new divider slide whose name is to be marked.
    static TO_MARK: Cell<Option<u32>> = const { Cell::new(None) };
}

/// The slide as it was is no longer one undo away.
pub(crate) fn forget_looks() {
    SEEN.with_borrow_mut(|seen| seen.was = None);
}

/// The next look of the timer does not wait for the end of the pause.
pub(crate) fn look_soon() {
    SEEN.with_borrow_mut(|seen| seen.last_look = None);
}

pub(crate) fn has_looked() -> bool {
    SEEN.with_borrow(|seen| seen.last_look.is_some())
}

pub(crate) fn is_ordering() -> bool {
    ORDERING.with_borrow(Option::is_some)
}

/// The level of the chapter that starts on this slide.
pub(crate) fn chapter_level(slide: u32) -> Option<u8> {
    SEEN.with_borrow(|seen| {
        let (deck, _) = seen.calm.as_ref()?;
        deck.slides.iter().find(|(id, _)| *id == slide)?.1.as_ref().map(|c| c.level)
    })
}

/// Whether this is the agenda or the title slide.
pub(crate) fn is_fixed(slide: u32) -> bool {
    SEEN.with_borrow(|seen| seen.calm.as_ref().is_some_and(|(deck, _)| deck.agendas.contains(&slide) || deck.title_slide == Some(slide)))
}

impl MacPowerPointHost {
    /// Every slide with its id, in order.
    pub(crate) fn slides(&self) -> Result<Vec<(u32, ComDispatch)>, HostError> {
        let slides = self.items(&self.active_presentation()?.get_dispatch("Slides")?)?;
        slides.into_iter().map(|slide| Ok((slide.get_u32("SlideID")?, slide))).collect()
    }

    pub(crate) fn deck_path(&self) -> Result<String, HostError> {
        self.active_presentation()?.get_string("FullName")
    }

    /// The open question was about another deck.
    // lean: one that was saved under a new name since then counts as another one.
    pub(crate) fn is_in_another_deck(&self) -> bool {
        self.asked.borrow().deck != self.deck_path().unwrap_or_default()
    }

    pub(crate) fn slide_ids(&self) -> Result<Vec<u32>, HostError> {
        Ok(self.slides()?.into_iter().map(|(id, _)| id).collect())
    }

    fn read_deck(&self) -> Result<Deck, HostError> {
        self.read_deck_with_slides().map(|(deck, _)| deck)
    }

    fn read_deck_with_slides(&self) -> Result<(Deck, Vec<(u32, ComDispatch)>), HostError> {
        let deck = self.active_presentation()?;
        let settings = self.settings();
        let (mut agendas, mut slides, mut title_slide) = (Vec::new(), Vec::new(), None);
        let all = self.slides()?;
        for (id, slide) in all.clone() {
            let starts = self.tag_on(&slide, TAG_CHAPTER);
            match starts.as_deref() {
                Some(AGENDA_SLIDE) => agendas.push(id),
                Some(TITLE_SLIDE) if title_slide.is_none() => title_slide = Some((id, slide)),
                _ => {}
            }
            slides.push((id, starts.and_then(|json| serde_json::from_str(&json).ok())));
        }
        let title = title_slide.as_ref().and_then(|(id, slide)| self.spots_on(*id, slide).ok()?.into_iter().find(|(spot, _)| spot.field == Field::Cover));
        let (sections, homes) = self.read_slide_list(&all, &slides)?;
        let read = Deck {
            path: deck.get_string("FullName")?,
            case_code: settings.case_code,
            case_name: settings.case_name,
            slides,
            first_page: deck.get_dispatch("PageSetup")?.get_i32("FirstSlideNumber")?,
            agendas,
            title_slide: title_slide.map(|(id, _)| id),
            title: title.map(|(spot, _)| one_line(&spot.text)).filter(|title| !title.is_empty() && title != NEW_TITLE),
            sections,
            homes,
        };
        Ok((read, all))
    }

    // lean: a box inside a group is not found; look into GroupItems when somebody groups one.
    fn spots_on(&self, id: u32, slide: &ComDispatch) -> Result<Vec<(Spot, ComDispatch)>, HostError> {
        let spot = |shape: ComDispatch| {
            let [tag, part] = [TAG_FIELD, TAG_PART].map(|name| self.tag_on(&shape, name));
            tag.as_ref().or(part.as_ref())?;
            let text = shape.get_dispatch("TextFrame").and_then(|f| f.get_dispatch("TextRange")).and_then(|r| r.get_string("Text")).ok()?;
            let (field, look) = read_spot(tag.as_deref(), part.as_deref(), &text)?;
            Some((Spot { slide: id, shape: shape.get_u32("Id").ok()?, field, look, text }, shape))
        };
        Ok(self.items(&slide.get_dispatch("Shapes")?)?.into_iter().filter_map(spot).collect())
    }

    fn look_at_deck(&self, snap: &SelectionSnapshot) -> Result<Todo, HostError> {
        let (deck, slides) = self.read_deck_with_slides()?;
        let spots_on = |is_wanted: &dyn Fn(u32) -> bool| -> Vec<Spot> {
            let spots = slides.iter().filter(|(id, _)| is_wanted(*id)).filter_map(|(id, slide)| self.spots_on(*id, slide).ok());
            spots.flatten().map(|(spot, _)| spot).collect()
        };
        let has_list = |id: u32| deck.agendas.contains(&id) || deck.title_slide == Some(id) || deck.slides.iter().any(|(slide, chapter)| *slide == id && chapter.is_some());
        let mut spots = spots_on(&|id| id != snap.active_slide_id && has_list(id));
        spots.extend(snap.shapes.iter().filter_map(|s| {
            let text = s.text.clone().unwrap_or_default();
            let (field, look) = read_spot(tag(s, TAG_FIELD), tag(s, TAG_PART), &text)?;
            Some(Spot { slide: snap.active_slide_id, shape: s.shape_id, field, look, text })
        }));
        SEEN.with_borrow_mut(|seen| {
            if deck.sections.is_empty() && seen.calm_at(&deck.path).is_some_and(|was| !was.sections.is_empty()) {
                sections::UNMARKED.set(Some(snap.active_slide_id));
            }
            let todo = seen.decide(deck.clone(), spots, || spots_on(&|_| true));
            let is_calm = todo == Todo::Nothing && seen.calm.as_ref().is_some_and(|(calm, _)| *calm == deck);
            if todo == Todo::Nothing {
                seen.was = is_calm.then(|| (snap.active_slide_id, snap.shapes.clone()));
            }
            Ok(todo)
        })
    }

    /// Lets the lists and fields follow what PowerPoint did to the slides, and what was typed into a list.
    pub fn follow_deck(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        // In this order, as both move the focus.
        self.mark_in_slide_list(snap)?;
        self.mark_new_name(snap)?;
        let is_field = |id: &u32| snap.shapes.iter().any(|s| s.shape_id == *id && tag(s, TAG_FIELD).is_some());
        let is_typing = snap.selection_kind == SelectionKind::Text && snap.selected_shape_ids.iter().any(is_field);
        let is_soon = SEEN.with_borrow(|seen| seen.last_look.is_some_and(|look| look.elapsed() < PAUSE));
        if is_typing || is_soon {
            return Ok(());
        }
        // A deck that another program saved gets its labels back before anything reads them. It is another deck then:
        // what was seen before must not be compared with it, or an Undo of our own could take the labels away.
        if self.restore_spares()? {
            forget_all_looks();
            return Ok(());
        }
        let todo = self.look_at_deck(snap)?;
        let was = SEEN.with_borrow_mut(|seen| {
            seen.last_look = Some(Instant::now());
            if todo == Todo::Nothing { None } else { seen.was.take() }
        });
        match todo {
            Todo::Nothing => Ok(()),
            Todo::Sync => self.edit_step(|| self.write_deck()),
            Todo::Rename(shape, _) | Todo::Retitle(shape, _) | Todo::Move(shape, _) => {
                let was = was.filter(|(slide, _)| *slide == snap.active_slide_id).map(|(_, shapes)| shapes);
                self.take_over_for(true, snap, was, vec![format!("#{shape}")], move |host| {
                    host.edit_step(|| host.write_names(&todo).and_then(|()| host.write_deck()))
                })
            }
            Todo::Reorder(goal) if self.press("Undo") => {
                let (deck, want) = (self.deck_path()?, self.slide_ids()?);
                let going = Ordering { deck, goal, want, slide: snap.active_slide_id, shapes: snap.shapes.clone(), idle: 0, is_lost: false };
                ORDERING.set(Some(going));
                Ok(())
            }
            Todo::Reorder(_) => self.edit_step(|| self.write_deck()),
        }
    }

    /// `true` while slides are on the way back, to be moved again in the same step as the lists.
    pub(crate) fn keep_ordering(&self, now: &SelectionSnapshot) -> bool {
        let Some(mut going) = ORDERING.take() else { return false };
        if self.deck_path().ok().as_ref() != Some(&going.deck) {
            // Waits until that deck is back in front.
            ORDERING.set(Some(going));
            return false;
        }
        let slides = self.slide_ids().unwrap_or_default();
        // The user went on: nothing more to undo.
        let has_more = slides.iter().any(|id| !going.goal.contains(id));
        going.idle += 1;
        let is_done = going.idle > PATIENCE;
        let is_other = slides != going.want || (now.active_slide_id == going.slide && now.shapes != going.shapes);
        if slides != going.goal && !going.is_lost && !has_more && is_other {
            // PowerPoint took back something else.
            self.press("RedoOrRepeat");
            (going.is_lost, going.idle) = (true, 0);
        } else if slides == going.goal || has_more || is_done {
            let slide = if has_more { now.active_slide_id } else { going.slide };
            let redo = || self.edit_step(|| self.put_in_order(&going.goal, &going.want).and_then(|()| self.write_deck()).and_then(|()| self.go_to_slide(slide)));
            if let Err(err) = redo() {
                crate::write_log_line(&format!("event=keep_ordering_err err=\"{err}\""));
            }
            forget_all_looks();
            return true;
        }
        ORDERING.set(Some(going));
        true
    }

    fn put_in_order(&self, goal: &[u32], want: &[u32]) -> Result<(), HostError> {
        let (gone, steps) = put_back(&self.slide_ids()?, goal, want);
        for id in gone {
            self.find_slide_by_id(id)?.call_method("Delete", &[])?;
        }
        for (id, to) in steps {
            self.find_slide_by_id(id)?.call_method("MoveTo", &[ComVariant::from_i32(to as i32 + 1, self.app.ops())])?;
        }
        Ok(())
    }

    pub(crate) fn go_to_slide(&self, id: u32) -> Result<(), HostError> {
        let index = self.find_slide_by_id(id)?.get_i32("SlideIndex")?;
        self.app.get_dispatch("ActiveWindow")?.get_dispatch("View")?.call_method("GotoSlide", &[ComVariant::from_i32(index, self.app.ops())])?;
        Ok(())
    }

    /// Keeps what was typed: names in the tags of the slides, the title on the title slide, moved lines in the order of the
    /// slides.
    fn write_names(&self, todo: &Todo) -> Result<(), HostError> {
        if let Todo::Move(_, order) = todo {
            let active = self.active_slide_id();
            self.move_among_sections(order)?;
            return active.map_or(Ok(()), |id| self.go_to_slide(id));
        }
        for (id, slide) in self.slides()? {
            match todo {
                Todo::Rename(_, chapters) => {
                    if let Some((_, chapter)) = chapters.iter().find(|(of, _)| *of == id) {
                        self.write_chapter(&slide, chapter)?;
                    }
                }
                Todo::Retitle(_, title) if self.tag_on(&slide, TAG_CHAPTER).as_deref() == Some(TITLE_SLIDE) => {
                    let there = self.spots_on(id, &slide)?;
                    let there = there.iter().find(|(spot, _)| spot.field == Field::Cover && spot.text != *title);
                    return there.map_or(Ok(()), |(_, shape)| self.set_shape_text(shape, title));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn write_chapter(&self, slide: &ComDispatch, chapter: &Chapter) -> Result<(), HostError> {
        let json = serde_json::to_string(chapter).map_err(|e| HostError::Internal(e.to_string()))?;
        if self.tag_on(slide, TAG_CHAPTER).as_ref() == Some(&json) {
            return Ok(());
        }
        self.set_tag(slide, TAG_CHAPTER, &json)
    }

    /// Puts every list, field and heading in the slide list right that is not.
    pub(crate) fn write_deck(&self) -> Result<(), HostError> {
        let deck = self.read_deck()?;
        for (id, slide) in self.slides()? {
            let dress = self.tag_on(&slide, TAG_SECTION).map(|tag| Dress::from_tag(&tag));
            let spots = self.spots_on(id, &slide)?;
            for (spot, shape) in spots.iter().filter(|(spot, _)| !deck.is_right(spot)) {
                self.write_spot(&deck, &slide, spot, shape, dress)?;
            }
            self.mend_links(&deck, &slide, spots)?;
        }
        self.write_sections(&deck)
    }

    /// `dress` is how the slide is painted, if it is one of ours.
    fn write_spot(&self, deck: &Deck, slide: &ComDispatch, spot: &Spot, shape: &ComDispatch, dress: Option<Dress>) -> Result<(), HostError> {
        if matches!(spot.field, Field::Cover | Field::Chapter) {
            if let Some((name, _)) = deck.text(spot.field, spot.slide).filter(|(name, _)| one_line(name) != one_line(&spot.text)) {
                self.set_shape_text(shape, &name)?;
            }
            return dress.map_or(Ok(()), |dress| self.fit_title(shape, dress, size_in(&spot.look)));
        }
        let Some((text, look)) = deck.text(spot.field, spot.slide) else { return Ok(()) };
        if spot.field == Field::Contents {
            let theme = spot.look.split(' ').nth(2).map_or(self.deck_look(), Look::from_id);
            return self.write_contents(deck, slide, shape, &spot.look, &text, &look, theme);
        }
        if text != spot.text {
            self.set_shape_text(shape, &text)?;
        }
        self.set_tag(shape, TAG_FIELD, &write_tag(spot.field, &look))?;
        if spot.field == Field::Number {
            return self.link_back(deck, slide);
        }
        if !matches!(spot.field, Field::Agenda | Field::Siblings) {
            return Ok(());
        }
        let ops = self.app.ops();
        let at = deck.slides.iter().position(|(id, _)| *id == spot.slide).unwrap_or(0);
        let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let mut lines = list(&deck.chapters(), at);
        if spot.field == Field::Siblings {
            let there = siblings(&deck.chapters(), at);
            let starts = (0..deck.slides.len()).filter(|i| deck.slides[*i].1.is_some());
            lines = lines.into_iter().zip(starts).filter(|(_, i)| there.contains(i)).map(|(line, _)| Line { level: 0, ..line }).collect();
        }
        for (i, line) in (1..).zip(lines) {
            let text = dispatch(range.call_get_with_args("Paragraphs", &[i, 1].map(|v| ComVariant::from_i32(v, ops)))?, "Paragraphs")?;
            text.put_prop("IndentLevel", ComVariant::from_i32(i32::from(line.level) + 1, ops))?;
            let font = text.get_dispatch("Font")?;
            let is_current = line.tone == Tone::Current;
            if let Some(dress) = dress {
                let style = dress.look.style();
                let (name, rgb) = line_look(dress, is_current);
                font.put_prop("Name", ComVariant::from_str(name, ops))?;
                font.put_prop("Bold", ComVariant::from_i32(if is_current && style.font_strong == style.font { -1 } else { 0 }, ops))?;
                font.get_dispatch("Color")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
                continue;
            }
            font.put_prop("Bold", ComVariant::from_i32(if is_current { -1 } else { 0 }, ops))?;
            let color = font.get_dispatch("Color")?;
            match line.tone {
                Tone::Other => color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(GREY_RGB), ops))?,
                _ => color.put_prop("ObjectThemeColor", ComVariant::from_i32(MSO_THEME_COLOR_TEXT_1, ops))?,
            }
        }
        if dress.is_some() {
            self.fit_list(shape, spot.text.split('\r').count(), text.split('\r').count())?;
        }
        Ok(())
    }

    /// Before an edit of ours: a name that is still being typed counts.
    pub(crate) fn settle_deck(&self) -> Result<(), HostError> {
        match self.look_at_deck(&self.selection_snapshot()?)? {
            Todo::Nothing => Ok(()),
            todo => self.write_names(&todo).and_then(|()| self.write_deck()),
        }
    }

    /// Adds the section slide of this chapter at this place. The undo step is the caller's.
    pub(crate) fn add_section_slide(&self, at: i32, chapter: &Chapter) -> Result<ComDispatch, HostError> {
        let dress = Dress { look: self.deck_look(), page: page_at(chapter.level) };
        let layout = self.section_layout(dress)?;
        let slides = self.active_presentation()?.get_dispatch("Slides")?;
        let args = [ComVariant::from_i32(at, self.app.ops()), ComVariant::from_dispatch(&layout)];
        let slide = dispatch(slides.call_method("AddSlide", &args)?, "Slides.AddSlide")?;
        self.write_chapter(&slide, chapter)?;
        self.build_page(&slide, dress, &chapter.name)?;
        Ok(slide)
    }

    /// Puts a section slide behind the active slide and marks its name, ready to be typed over.
    pub fn insert_chapter(&self, level: u8) -> Result<(), HostError> {
        self.edit_step(|| {
            self.settle_deck()?;
            let deck = self.read_deck()?;
            let active = self.active_slide_id();
            let at = deck.slides.iter().position(|(id, _)| Some(*id) == active).map_or(deck.slides.len(), |i| i + 1);
            let name = new_name(&deck.chapters(), level);
            let slide = self.add_section_slide(at as i32 + 1, &Chapter { name, level })?;
            self.go_to_slide(slide.get_u32("SlideID")?)?;
            self.drop_spare_layouts()?;
            self.write_deck()
        })?;
        self.look_at_deck(&self.selection_snapshot()?)?;
        TO_MARK.set(self.active_slide_id());
        Ok(())
    }

    /// Puts the title slide first, or turns PowerPoint's own one into it, with its texts. Shows the one that is there.
    pub(crate) fn insert_title_slide(&self) -> Result<(), HostError> {
        self.show_slide_pane()?;
        if let Some(there) = self.read_deck()?.title_slide {
            self.go_to_slide(there)?;
            note("This is your title slide. A title typed here changes everywhere.");
            return Ok(());
        }
        let ops = self.app.ops();
        let mut is_new = false;
        self.edit_step(|| {
            self.settle_deck()?;
            let look = self.deck_look();
            let dress = Dress { look, page: Page::Title };
            let layout = ComVariant::from_dispatch(&self.section_layout(dress)?);
            let text = |shape: &ComDispatch| shape.get_dispatch("TextFrame").and_then(|f| f.get_dispatch("TextRange")).and_then(|r| r.get_string("Text")).ok().filter(|text| !text.trim().is_empty());
            let first = self.slides()?.into_iter().next().map(|(_, slide)| slide);
            let own = first.filter(|slide| slide.get_i32("Layout").is_ok_and(|kind| kind == PP_LAYOUT_TITLE) && self.tag_on(slide, TAG_CHAPTER).is_none());
            let (slide, title, line) = if let Some(slide) = own {
                let shapes = slide.get_dispatch("Shapes")?;
                let title = shapes.get_dispatch("Title").ok().and_then(|title| text(&title));
                let is_line = |shape: &ComDispatch| shape.get_dispatch("PlaceholderFormat").and_then(|p| p.get_i32("Type")).is_ok_and(|kind| kind == PP_PLACEHOLDER_SUBTITLE) && text(shape).is_some();
                let line = self.items(&shapes)?.into_iter().find(is_line);
                slide.put_prop("CustomLayout", layout)?;
                if slide.get_i32("DisplayMasterShapes")? == 0 {
                    slide.put_prop("DisplayMasterShapes", ComVariant::from_i32(-1, ops))?;
                }
                (slide, title, line)
            } else {
                let slides = self.active_presentation()?.get_dispatch("Slides")?;
                (dispatch(slides.call_method("AddSlide", &[ComVariant::from_i32(1, ops), layout])?, "Slides.AddSlide")?, None, None)
            };
            is_new = title.is_none();
            self.set_tag(&slide, TAG_CHAPTER, TITLE_SLIDE)?;
            self.build_page(&slide, dress, title.as_deref().unwrap_or(NEW_TITLE))?;
            self.fill_cover(&slide, look, line.as_ref())?;
            self.go_to_slide(slide.get_u32("SlideID")?)?;
            self.drop_spare_layouts()?;
            self.write_deck()
        })?;
        self.look_at_deck(&self.selection_snapshot()?)?;
        TO_MARK.set(self.active_slide_id().filter(|_| is_new));
        Ok(())
    }

    fn page_paint(&self, field: Field, dress: Dress) -> Result<Paint, HostError> {
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        Ok(sized(page_paint(field, dress), width, height))
    }

    /// Makes a slide with a title into one of ours. Numbers and lists are filled when the deck is written.
    fn build_page(&self, slide: &ComDispatch, dress: Dress, name: &str) -> Result<(), HostError> {
        self.set_tag(slide, TAG_SECTION, &dress.tag())?;
        let shapes = slide.get_dispatch("Shapes")?;
        let title = shapes.get_dispatch("Title").or_else(|_| dispatch(shapes.call_method("AddTitle", &[])?, "Shapes.AddTitle"))?;
        // Or it would be painted again as a slide part.
        if self.tag_on(&title, TAG_PART).is_some() {
            title.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(TAG_PART, self.app.ops())])?;
        }
        self.set_shape_text(&title, name)?;
        self.lay_title(&title, dress)?;
        self.write_paint(&title, &self.read_paint(&title)?, &self.page_paint(dress.title(), dress)?)?;
        self.fit_title(&title, dress, None)?;
        for (field, text) in fields_on(dress.page) {
            self.add_page_field(slide, *field, text, dress)?;
        }
        Ok(())
    }

    /// Paints the second line that a title slide had before, and puts today's date into its empty place.
    fn fill_cover(&self, slide: &ComDispatch, look: Look, line: Option<&ComDispatch>) -> Result<(), HostError> {
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let [subtitle, _, _, date, ..] = cover_places(look).map(|(_, paint)| sized(paint, width, height));
        if let Some(line) = line {
            self.lay_place(line, &subtitle)?;
        }
        let shapes = slide.get_dispatch("Shapes")?;
        // Only TextFrame2 knows the language on the Mac, and not that of an empty text.
        let text_of = |shape: &ComDispatch| shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange");
        let language = shapes.get_dispatch("Title").and_then(|title| text_of(&title)?.get_u32("LanguageID"));
        let Some(today) = language.ok().and_then(today_in) else { return Ok(()) };
        for place in self.items(&shapes.get_dispatch("Placeholders")?)? {
            if is_near(&self.read_paint(&place)?.at, &date.at) && text_of(&place)?.get_string("Text")?.is_empty() {
                // Not a field that changes by itself: it is the day of the meeting.
                self.set_shape_text(&place, &today)?;
            }
        }
        Ok(())
    }

    /// Paints a place of a title slide, which is a plain line of text and no list.
    fn lay_place(&self, place: &ComDispatch, paint: &Paint) -> Result<(), HostError> {
        let ops = self.app.ops();
        self.lay_box(place, MSO_ANCHOR_TOP)?;
        self.paint_new(place, paint)?;
        let format = place.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?.get_dispatch("ParagraphFormat")?;
        format.get_dispatch("Bullet")?.put_prop("Visible", ComVariant::from_i32(0, ops))?;
        for name in ["FirstLineIndent", "LeftIndent", "SpaceBefore"] {
            format.put_prop(name, ComVariant::from_f32(0.0, ops))?;
        }
        Ok(())
    }

    fn add_page_field(&self, slide: &ComDispatch, field: Field, text: &str, dress: Dress) -> Result<(), HostError> {
        let shape = self.add_field(slide, field)?;
        self.set_shape_text(&shape, text)?;
        self.lay_box(&shape, anchor_of(field, dress.page))?;
        if !matches!(field, Field::Agenda | Field::Siblings) {
            return self.paint_new(&shape, &self.page_paint(field, dress)?);
        }
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let (top, size, after) = list_place(1);
        let k = height / 540.0;
        self.put_bounds(&shape, &RectPt { left: 44.0 * k, top: top * k, width: (480.0 * k).min(width - 88.0 * k), height: (524.0 - top) * k })?;
        self.size_list(&shape, size * k, after * k)
    }

    fn lay_title(&self, title: &ComDispatch, dress: Dress) -> Result<(), HostError> {
        self.lay_box(title, anchor_of(dress.title(), dress.page))?;
        title.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.get_dispatch("ParagraphFormat")?.put_prop("SpaceWithin", ComVariant::from_f32(0.9, self.app.ops()))
    }

    /// Gives a title the largest size that needs at most three lines, unless somebody chose one. `ours` is the size we gave
    /// it before. The tag remembers the size and what it was made for.
    fn fit_title(&self, title: &ComDispatch, dress: Dress, ours: Option<f64>) -> Result<(), HostError> {
        let ops = self.app.ops();
        let text = title.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let font = text.get_dispatch("Font")?;
        let most = self.page_paint(dress.title(), dress)?.size_pt;
        let mut size = ours.unwrap_or(most);
        if font.get_f64("Size")? == size {
            size = most;
            font.put_prop("Size", ComVariant::from_f32(size as f32, ops))?;
            while size > LEAST_TITLE_PT && needs_less(&self.lines_of(&text)?) {
                size -= 2.0;
                font.put_prop("Size", ComVariant::from_f32(size as f32, ops))?;
            }
        }
        let made_for = stamp(&one_line(&text.get_string("Text")?));
        self.set_tag(title, TAG_FIELD, &write_tag(dress.title(), &format!("{size} {made_for}")))
    }

    /// A text as PowerPoint breaks it into lines.
    fn lines_of(&self, text: &ComDispatch) -> Result<Vec<String>, HostError> {
        let lines = |args: &[i32]| {
            let args: Vec<ComVariant> = args.iter().map(|v| ComVariant::from_i32(*v, self.app.ops())).collect();
            dispatch(text.call_get_with_args("Lines", &args)?, "Lines")
        };
        (1..=lines(&[])?.get_i32("Count")?).map(|i| lines(&[i, 1])?.get_string("Text")).collect()
    }

    /// The slide layout with the ground and the pattern of the theme, made when the deck has none yet. On the slide itself
    /// they could be moved by accident. The ground is a shape, as every change of a background is an undo step of its own.
    fn section_layout(&self, dress: Dress) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        let layouts = self.active_presentation()?.get_dispatch("SlideMaster")?.get_dispatch("CustomLayouts")?;
        let there = self.items(&layouts)?;
        if let Some(layout) = there.iter().find(|layout| self.section_of(layout) == Some(dress.tag())) {
            return Ok(layout.clone());
        }
        let style = dress.look.style();
        let layout = dispatch(layouts.call_method("Add", &[ComVariant::from_i32(there.len() as i32 + 1, ops)])?, "CustomLayouts.Add")?;
        layout.put_prop("Name", ComVariant::from_str(&format!("{} {}", dress.names().1, style.name), ops))?;
        let pattern = self.add_art(&layout, style, dress.page).inspect_err(|_| drop(layout.call_method("Delete", &[])))?;
        self.set_tag(&pattern, TAG_SECTION, &dress.tag())?;
        let shapes = layout.get_dispatch("Shapes")?;
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let place = [0.0, 0.0, width, height].map(|v| ComVariant::from_f32(v as f32, ops));
        let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(MSO_SHAPE_RECTANGLE, ops)).chain(place).collect();
        let ground = dispatch(shapes.call_method("AddShape", &args)?, "Shapes.AddShape")?;
        ground.put_prop("Name", ComVariant::from_str("Section Ground", ops))?;
        self.set_fill_and_line(&ground, Some(pattern::ground(style, dress.page)), None)?;
        ground.get_dispatch("Shadow")?.put_prop("Visible", ComVariant::from_i32(0, ops))?;
        ground.call_method("ZOrder", &[ComVariant::from_i32(MSO_SEND_TO_BACK, ops)])?;
        let title = shapes.get_dispatch("Title")?;
        self.lay_box(&title, anchor_of(dress.title(), dress.page))?;
        self.paint_new(&title, &self.page_paint(dress.title(), dress)?)?;
        if dress.page == Page::Title {
            // No page number, footer or date of the deck.
            for shape in self.items(&shapes.get_dispatch("Placeholders")?)?.iter().rev() {
                if PP_PLACEHOLDERS_OF_THE_PAGE.contains(&shape.get_dispatch("PlaceholderFormat")?.get_i32("Type")?) {
                    shape.call_method("Delete", &[])?;
                }
            }
            for (prompt, paint) in cover_places(dress.look) {
                let paint = sized(paint, width, height);
                let at = [paint.at.left, paint.at.top, paint.at.width, paint.at.height].map(|v| ComVariant::from_f32(v as f32, ops));
                let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(PP_PLACEHOLDER_BODY, ops)).chain(at).collect();
                let place = dispatch(shapes.call_method("AddPlaceholder", &args)?, "Shapes.AddPlaceholder")?;
                self.set_shape_text(&place, prompt)?;
                self.lay_place(&place, &paint)?;
            }
        }
        Ok(layout)
    }

    /// Deletes the layouts we made that no slide uses any more.
    pub(crate) fn drop_spare_layouts(&self) -> Result<(), HostError> {
        let used = self.slides()?.iter().map(|(_, slide)| Ok(self.section_of(&slide.get_dispatch("CustomLayout")?))).collect::<Result<Vec<_>, HostError>>()?;
        for design in self.items(&self.active_presentation()?.get_dispatch("Designs")?)? {
            let layouts = self.items(&design.get_dispatch("SlideMaster")?.get_dispatch("CustomLayouts")?)?;
            for layout in layouts.iter().filter(|layout| is_spare(self.section_of(layout).as_deref(), &used)) {
                // The slides are right without it.
                if let Err(err) = layout.call_method("Delete", &[]) {
                    crate::write_log_line(&format!("event=layout_kept err=\"{err}\""));
                }
            }
        }
        Ok(())
    }

    /// How one of our layouts is painted.
    pub(crate) fn section_of(&self, layout: &ComDispatch) -> Option<String> {
        self.items(&layout.get_dispatch("Shapes").ok()?).ok()?.iter().find_map(|shape| self.tag_on(shape, TAG_SECTION))
    }

    /// The layout of a title or section slide of ours covers the background with a color of its own.
    pub(crate) fn section_rgb(&self, slide: &ComDispatch) -> Option<u32> {
        let tag = self.tag_on(slide, TAG_SECTION).filter(|tag| self.wears(slide, tag).unwrap_or(false))?;
        let dress = Dress::from_tag(&tag);
        dress.look.is_known().then(|| pattern::ground(dress.look.style(), dress.page))
    }

    /// Whether the slide still shows the layout that this tag names.
    fn wears(&self, slide: &ComDispatch, tag: &str) -> Result<bool, HostError> {
        Ok(self.section_of(&slide.get_dispatch("CustomLayout")?).as_deref() == Some(tag) && slide.get_i32("DisplayMasterShapes")? != 0)
    }

    /// No margins, and a box that stays as it is.
    fn lay_box(&self, shape: &ComDispatch, anchor: i32) -> Result<(), HostError> {
        let ops = self.app.ops();
        let frame = shape.get_dispatch("TextFrame")?;
        shape.get_dispatch("TextFrame2")?.put_prop("AutoSize", ComVariant::from_i32(0, ops))?;
        frame.put_prop("WordWrap", ComVariant::from_i32(-1, ops))?;
        for margin in ["MarginLeft", "MarginRight", "MarginTop", "MarginBottom"] {
            frame.put_prop(margin, ComVariant::from_f32(0.0, ops))?;
        }
        frame.put_prop("VerticalAnchor", ComVariant::from_i32(anchor, ops))
    }

    fn size_list(&self, list: &ComDispatch, size: f64, after: f64) -> Result<(), HostError> {
        let ops = self.app.ops();
        let text = list.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        text.get_dispatch("Font")?.put_prop("Size", ComVariant::from_f32(size as f32, ops))?;
        text.get_dispatch("ParagraphFormat")?.put_prop("SpaceAfter", ComVariant::from_f32(after as f32, ops))
    }

    /// Moves the list up or down for its new number of lines, unless it was moved by hand.
    fn fit_list(&self, list: &ComDispatch, was: usize, now: usize) -> Result<(), HostError> {
        let k = self.active_slide_transform()?.slide_size_pt.1 / 540.0;
        if list_place(was) == list_place(now) || (list.get_f64("Top")? - list_place(was).0 * k).abs() > 1.0 {
            return Ok(());
        }
        let (top, size, after) = list_place(now);
        let at = RectPt { left: list.get_f64("Left")?, top: top * k, width: list.get_f64("Width")?, height: (524.0 - top) * k };
        self.put_bounds(list, &at)?;
        self.size_list(list, size * k, after * k)
    }

    /// Paints every slide of ours in another theme and tells how many changed. What was changed by hand stays.
    pub(crate) fn restyle_sections(&self, look: Look) -> Result<usize, HostError> {
        let mut changed = 0;
        let mut has_new_kinds = false;
        let deck = self.read_deck()?;
        for (id, slide) in self.slides()? {
            for (list, shape) in self.spots_on(id, &slide)?.iter().filter(|(spot, _)| spot.field == Field::Contents) {
                let was = list.look.split(' ').nth(2).map(Look::from_id).filter(|was| was.is_known() && *was != look);
                if let Some((levels, _)) = was.and_then(|_| list.look.split_once(' ')) {
                    self.write_contents(&deck, &slide, shape, &list.look, &list.text, levels, look)?;
                    changed += 1;
                }
            }
            let Some(tag) = self.tag_on(&slide, TAG_SECTION) else { continue };
            let was = Dress::from_tag(&tag);
            let chapter = self.tag_on(&slide, TAG_CHAPTER).and_then(|json| serde_json::from_str::<Chapter>(&json).ok());
            let now = Dress { look, page: chapter.map_or(was.page, |chapter| page_at(chapter.level)) };
            // In a theme that is not here, nothing can be told from what was changed by hand.
            if tag == now.tag() || !was.look.is_known() {
                continue;
            }
            self.redress(id, &slide, &tag, now)?;
            has_new_kinds |= was.page != now.page;
            changed += 1;
        }
        self.drop_spare_layouts()?;
        if has_new_kinds {
            self.write_deck()?;
        }
        Ok(changed)
    }

    /// Paints a slide of ours in another theme, or as another kind: then its lists are filled when the deck is written.
    fn redress(&self, id: u32, slide: &ComDispatch, tag: &str, now: Dress) -> Result<(), HostError> {
        let ops = self.app.ops();
        let was = Dress::from_tag(tag);
        let is_ours = self.wears(slide, tag)?;
        if is_ours {
            slide.put_prop("CustomLayout", ComVariant::from_dispatch(&self.section_layout(now)?))?;
        }
        // On a background made by hand, another color of text might not be readable, nor the texts of another kind.
        let now_text = if is_ours { now } else { was };
        let now = Dress { page: now_text.page, ..now };
        let is_new_kind = was.page != now.page;
        for (spot, shape) in self.spots_on(id, slide)? {
            match spot.field {
                Field::Around if is_new_kind => {
                    shape.call_method("Delete", &[])?;
                }
                Field::Cover | Field::Chapter | Field::Number | Field::Around => {
                    let (mut old, mut new) = (self.page_paint(spot.field, was)?, self.page_paint(spot.field, now)?);
                    if !is_ours {
                        new.text_rgb = old.text_rgb;
                    }
                    let is_title = spot.field == now.title();
                    if is_title {
                        old.size_pt = size_in(&spot.look).unwrap_or(old.size_pt);
                    }
                    if is_title && is_new_kind {
                        self.lay_title(&shape, now)?;
                    }
                    let live = self.read_paint(&shape)?;
                    self.write_paint(&shape, &live, &repaint(&live, &old, &new))?;
                    if is_title {
                        self.fit_title(&shape, now, Some(new.size_pt))?;
                    }
                }
                Field::Agenda | Field::Siblings if is_new_kind => {
                    let field = if now.page == Page::SubChapter { Field::Siblings } else { Field::Agenda };
                    self.set_tag(&shape, TAG_FIELD, &write_tag(field, ""))?;
                }
                Field::Agenda | Field::Siblings => {
                    let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
                    for (i, is_current) in (1..).zip(current_lines(&spot.look)) {
                        let line = dispatch(range.call_get_with_args("Paragraphs", &[i, 1].map(|v| ComVariant::from_i32(v, ops)))?, "Paragraphs")?;
                        let font = line.get_dispatch("Font")?;
                        let color = font.get_dispatch("Color")?;
                        let ((old_font, old_rgb), (new_font, _), (_, new_rgb)) = (line_look(was, is_current), line_look(now, is_current), line_look(now_text, is_current));
                        if font.get_string("Name")? == old_font {
                            font.put_prop("Name", ComVariant::from_str(new_font, ops))?;
                        }
                        if ole_color_to_rgb(color.get_u32("RGB")?) == old_rgb {
                            color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(new_rgb), ops))?;
                        }
                    }
                }
                _ => {}
            }
        }
        if is_new_kind && now.page == Page::SubChapter {
            self.add_page_field(slide, Field::Around, " ", now)?;
        }
        self.set_tag(slide, TAG_SECTION, &now.tag())
    }

    /// Marks the name on a new section slide. Only at the look after it was added: PowerPoint goes down when the focus
    /// leaves its slide list before that has shown the new slide.
    fn mark_new_name(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        if TO_MARK.take() != Some(snap.active_slide_id) {
            return Ok(());
        }
        let slide = self.active_slide()?;
        let spots = self.spots_on(snap.active_slide_id, &slide)?;
        let Some((_, shape)) = spots.into_iter().find(|(spot, _)| matches!(spot.field, Field::Chapter | Field::Cover)) else { return Ok(()) };
        // Takes the focus from the slide list, where no text can be marked.
        shape.call_method("Select", &[])?;
        shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.call_method("Select", &[])?;
        Ok(())
    }

    /// Makes the active slide start a chapter of this level. One that starts there already only changes its level.
    pub fn set_chapter_level(&self, level: u8) -> Result<(), HostError> {
        let slide = self.current_slide()?;
        let chapter = || starting(self.tag_on(&slide, TAG_CHAPTER).as_deref()).ok_or_else(|| hint(NOT_A_SECTION));
        chapter()?;
        // Of a slide that becomes one: whether its name is new, and whether something else is left on it.
        let mut made = None;
        self.edit_step(|| {
            self.settle_deck()?;
            let Some(chapter) = chapter()? else {
                made = Some(self.make_chapter(&slide, level)?);
                return self.write_deck();
            };
            self.write_chapter(&slide, &Chapter { level, ..chapter })?;
            if let Some(tag) = self.tag_on(&slide, TAG_SECTION) {
                let was = Dress::from_tag(&tag);
                if was.look.is_known() && was.page != page_at(level) {
                    self.redress(slide.get_u32("SlideID")?, &slide, &tag, Dress { page: page_at(level), ..was })?;
                    self.drop_spare_layouts()?;
                }
            }
            self.write_deck()
        })?;
        let Some((is_new, has_more)) = made else { return Ok(()) };
        self.look_at_deck(&self.selection_snapshot()?)?;
        TO_MARK.set(self.active_slide_id().filter(|_| is_new));
        if has_more {
            note("The rest of the slide stayed where it was.");
        }
        Ok(())
    }

    /// Whether a slide with these shapes shows more than its title.
    pub(crate) fn has_more_than_a_title(&self, shapes: &ComDispatch) -> Result<bool, HostError> {
        let title_id = shapes.get_dispatch("Title").and_then(|title| title.get_u32("Id")).ok();
        Ok(self.items(shapes)?.iter().any(|shape| {
            let text = shape.get_dispatch("TextFrame").and_then(|f| f.get_dispatch("TextRange")).and_then(|r| r.get_string("Text")).ok();
            let placeholder = shape.get_dispatch("PlaceholderFormat").and_then(|p| p.get_i32("Type")).ok();
            shape.get_u32("Id").ok() != title_id
                && shape.get_i32("Visible").is_ok_and(|visible| visible != 0)
                && shape.get_i32("Type").is_ok_and(|kind| is_content(kind, text.as_deref(), placeholder))
        }))
    }

    /// Turns a slide into the one that opens a chapter, in the theme of the deck.
    fn make_chapter(&self, slide: &ComDispatch, level: u8) -> Result<(bool, bool), HostError> {
        let ops = self.app.ops();
        let shapes = slide.get_dispatch("Shapes")?;
        // Read before the new layout.
        let typed = shapes.get_dispatch("Title").and_then(|title| title.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.get_string("Text")).ok();
        let has_more = self.has_more_than_a_title(&shapes)?;
        let named = name_from(typed.as_deref());
        let name = named.clone().map_or_else(|| self.read_deck().map(|deck| new_name(&deck.chapters(), level)), Ok)?;
        let dress = Dress { look: self.deck_look(), page: page_at(level) };
        slide.put_prop("CustomLayout", ComVariant::from_dispatch(&self.section_layout(dress)?))?;
        if slide.get_i32("DisplayMasterShapes")? == 0 {
            slide.put_prop("DisplayMasterShapes", ComVariant::from_i32(-1, ops))?;
        }
        self.write_chapter(slide, &Chapter { name: name.clone(), level })?;
        // A title keeps the lines somebody broke by hand.
        self.build_page(slide, dress, typed.as_deref().filter(|_| named.is_some()).unwrap_or(&name))?;
        self.drop_spare_layouts()?;
        Ok((named.is_none(), has_more))
    }

    /// Moves a line of the agenda, and its section with all slides, to where `to` lines stand above it now.
    pub fn move_line(&self, from: usize, to: usize) -> Result<(), HostError> {
        self.edit_step(|| {
            self.settle_deck()?;
            let deck = self.read_deck()?;
            let chapters = deck.chapters();
            let levels: Vec<u8> = chapters.iter().flatten().map(|chapter| chapter.level).collect();
            let order = slide_order(&chapters, &drop_line(&levels, from, to));
            self.write_names(&Todo::Move(0, order.into_iter().map(|i| deck.slides[i].0).collect()))?;
            self.write_deck()
        })
    }

    pub(crate) fn text_field_dialog(&self) -> Dialog {
        let settings = self.settings();
        let options: Vec<String> = offered().map(String::from).collect();
        Dialog {
            id: "text_field",
            title: "Text Field".into(),
            text: "Inserts text that keeps itself up to date.".into(),
            ok: "Insert",
            also: "Save Without Inserting",
            fields: vec![
                DialogField { key: "field", kind: "choice", label: "Show", value: options[0].clone(), options, ..DialogField::default() },
                DialogField { key: "case_code", label: "Case code", value: settings.case_code, ..DialogField::default() },
                DialogField { key: "case_name", label: "Case name", value: settings.case_name, ..DialogField::default() },
            ],
            ask: "Insert {field} · For the whole deck: Case code {case_code} · Case name {case_name}",
            ..Dialog::default()
        }
    }

    pub(crate) fn insert_text_field(&self, answer: &Answer) -> Result<(), HostError> {
        let entered = |key: &str| answer.values.get(key).map(|v| v.trim().to_string()).unwrap_or_default();
        self.edit_step(|| {
            self.settle_deck()?;
            let settings = PresentationSettings { case_code: entered("case_code"), case_name: entered("case_name"), ..self.settings() };
            self.write_settings(&settings)?;
            let field = FIELDS.iter().find(|(.., label)| *label == entered("field")).filter(|_| !answer.is_other);
            if let Some((field, ..)) = field {
                self.add_field(&self.active_slide()?, *field)?.call_method("Select", &[])?;
            }
            self.write_deck()
        })?;
        if answer.is_other {
            note("The case code and name are saved.");
        }
        Ok(())
    }

    /// Lets a new tracker show the title of the presentation and the section of its slide.
    pub(crate) fn follow_section(&self, shape: &ComDispatch, slide: u32) -> Result<(), HostError> {
        let Some((text, look)) = self.read_deck()?.text(Field::Tracker, slide) else { return Ok(()) };
        self.set_shape_text(shape, &text)?;
        self.set_tag(shape, TAG_FIELD, &write_tag(Field::Tracker, &look))
    }

    /// An empty box, until the deck is written.
    fn add_field(&self, slide: &ComDispatch, field: Field) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        let shapes = slide.get_dispatch("Shapes")?;
        let size = self.active_slide_transform()?.slide_size_pt;
        let is_list = matches!(field, Field::Agenda | Field::Siblings | Field::Contents);
        let place = if is_list {
            let title = shapes.get_dispatch("Title").ok();
            let at = |name| title.as_ref().and_then(|t| t.get_f64(name).ok());
            let (left, width) = at("Left").zip(at("Width")).unwrap_or((36.0, size.0 - 72.0));
            let top = at("Top").zip(at("Height")).map_or(96.0, |(top, height)| top + height + 12.0);
            RectPt { left, top, width, height: size.1 - 36.0 - top }
        } else {
            RectPt { left: 36.0, top: bottom_spot(size.1 - 36.0, &self.selection_snapshot()?.shapes), width: 160.0, height: FIELD_PT }
        };
        let args = [place.left, place.top, place.width, place.height].map(|v| ComVariant::from_f32(v as f32, ops));
        let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(1, ops)).chain(args).collect();
        let shape = dispatch(shapes.call_method("AddTextbox", &args)?, "Shapes.AddTextbox")?;
        let label = FIELDS.iter().find(|(f, ..)| *f == field).map_or("", |(.., label)| label);
        shape.put_prop("Name", ComVariant::from_str(&format!("{label} {}", shape.get_u32("Id")?), ops))?;
        self.set_tag(&shape, TAG_FIELD, &write_tag(field, ""))?;
        let frame = shape.get_dispatch("TextFrame")?;
        let text = frame.get_dispatch("TextRange")?;
        text.get_dispatch("Font")?.put_prop("Size", ComVariant::from_f32(if is_list { 20.0 } else { 12.0 }, ops))?;
        if is_list {
            text.get_dispatch("ParagraphFormat")?.put_prop("SpaceAfter", ComVariant::from_f32(6.0, ops))?;
            shape.get_dispatch("TextFrame2")?.put_prop("AutoSize", ComVariant::from_i32(MSO_AUTO_SIZE_TEXT_TO_FIT_SHAPE, ops))?;
            shape.put_prop("Height", ComVariant::from_f32(place.height as f32, ops))?;
        } else {
            frame.put_prop("WordWrap", ComVariant::from_i32(0, ops))?;
            frame.put_prop("AutoSize", ComVariant::from_i32(PP_AUTO_SIZE_SHAPE_TO_FIT_TEXT, ops))?;
        }
        if field == Field::Date {
            text.call_method("InsertDateTime", &[PP_DATE_TIME_SHORT, -1].map(|v| ComVariant::from_i32(v, ops)))?;
        }
        Ok(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use cc_charts::palette::contrast_ratio;

    #[test]
    fn a_slide_of_ours_has_the_color_of_its_ground_and_not_of_its_background() {
        type Texts = &'static [(&'static str, &'static str)];
        type Numbers = &'static [(&'static str, i32)];
        const WHITE: Numbers = &[("Count", 1), ("Type", 1), ("RGB", 0xFFFFFF), ("DisplayMasterShapes", -1)];
        const HIDDEN: Numbers = &[("Count", 1), ("Type", 1), ("RGB", 0xFFFFFF), ("DisplayMasterShapes", 0)];
        let color = |numbers: Numbers, texts: Texts| {
            with_fake(None, numbers, |slide| {
                fake_says(numbers, texts);
                fake_host(slide).slide_rgb(slide)
            })
            .1
        };
        assert_eq!(color(WHITE, &[(TAG_SECTION, "house")]), Some(Look::HOUSE.style().section[0]));
        assert_eq!(color(WHITE, &[(TAG_SECTION, "house sub")]), Some(Look::HOUSE.style().ground));
        assert_eq!(color(HIDDEN, &[(TAG_SECTION, "house")]), Some(0xFFFFFF), "without the shapes of its layout");
        assert_eq!(color(WHITE, &[]), Some(0xFFFFFF), "a slide of somebody else");
    }

    pub(super) fn chapter(name: &str, level: u8) -> Option<Chapter> {
        Some(Chapter { name: name.into(), level })
    }

    /// A section that somebody else made.
    fn theirs(first: usize, name: &str) -> sections::Section {
        sections::Section { id: String::new(), name: name.into(), first: Some(first), is_ours: false }
    }

    /// Cover, Market with Europe, Plan.
    pub(super) fn deck() -> Deck {
        Deck {
            path: "/decks/Raven.pptx".into(),
            case_code: "AB-12".into(),
            case_name: String::new(),
            slides: vec![(1, None), (2, chapter("Market", 0)), (3, chapter("Europe", 1)), (4, None), (5, chapter("Plan", 0))],
            agendas: Vec::new(),
            title_slide: None,
            title: None,
            first_page: 1,
            sections: Vec::new(),
            homes: Vec::new(),
        }
    }

    /// The first slide is the title slide.
    fn with_title() -> Deck {
        Deck { title_slide: Some(1), title: Some("How we grow".into()), ..deck() }
    }

    fn cover(text: &str) -> Spot {
        Spot { slide: 1, shape: 11, field: Field::Cover, look: format!("60 {}", stamp(&one_line(text))), text: text.into() }
    }

    /// With the agenda on its second slide.
    fn with_agenda() -> Deck {
        let mut deck = deck();
        deck.slides.insert(1, (6, None));
        Deck { agendas: vec![6], ..deck }
    }

    fn spot(deck: &Deck, slide: u32, field: Field) -> Spot {
        let (text, look) = deck.text(field, slide).unwrap_or_default();
        Spot { slide, shape: 10 * slide + field as u32, field, look, text }
    }

    fn agenda_list(deck: &Deck) -> Spot {
        Spot { look: format!("010 24 slate {}", deck.links()), ..spot(deck, 6, Field::Contents) }
    }

    pub(super) fn lists(deck: &Deck) -> Vec<Spot> {
        deck.slides.iter().filter(|(_, c)| c.is_some()).map(|(id, _)| spot(deck, *id, Field::Agenda)).collect()
    }

    /// Everything was right a moment ago.
    pub(super) fn calm(deck: &Deck, spots: Vec<Spot>) -> Seen {
        let mut seen = Seen::default();
        assert_eq!(seen.decide(deck.clone(), spots, Vec::new), Todo::Nothing);
        seen.was = Some((1, Vec::new()));
        seen
    }

    #[test]
    fn a_slide_becomes_a_section_unless_it_is_the_agenda_or_the_title_slide() {
        assert_eq!(starting(None), Some(None));
        assert_eq!(starting(Some(r#"{"name":"Market","level":1}"#)), Some(chapter("Market", 1)));
        assert_eq!([AGENDA_SLIDE, TITLE_SLIDE, "from somewhere else"].map(|tag| starting(Some(tag))), [None, None, None]);
    }

    #[test]
    fn the_title_of_a_slide_names_its_section_in_one_line() {
        assert_eq!(name_from(Some("Where we\u{b}play\r")).as_deref(), Some("Where we play"));
        assert_eq!([None, Some(""), Some(" \r ")].map(name_from), [None, None, None]);
    }

    #[test]
    fn only_something_to_see_is_said_to_be_left_on_the_slide() {
        let [placeholder, textbox, rectangle, picture] = [MSO_PLACEHOLDER, MSO_TEXT_BOX, 1, 13];
        assert!(is_content(placeholder, Some("Sales grew"), None));
        assert!(is_content(rectangle, Some(""), None));
        assert!(is_content(picture, None, None));
        // A picture or chart in a placeholder has no text frame.
        assert!(is_content(placeholder, None, Some(7)));
        assert!(!is_content(placeholder, Some(" "), Some(7)));
        assert!(!is_content(textbox, Some(""), None));
        // Page number and footer stand on most slides.
        assert!(!is_content(placeholder, Some("4"), Some(13)));
    }

    #[test]
    fn every_field_says_what_it_stands_for() {
        let deck = deck();
        let text = |field, slide| deck.text(field, slide).map(|(text, _)| text);
        assert_eq!(text(Field::CaseCode, 1).as_deref(), Some("AB-12"));
        assert_eq!(text(Field::CaseName, 1).as_deref(), Some("[Case name]"), "an empty box could not be seen");
        assert_eq!(text(Field::FilePath, 4).as_deref(), Some("/decks/Raven.pptx"));
        assert_eq!(text(Field::Section, 4).as_deref(), Some("Market – Europe"));
        assert_eq!(text(Field::Section, 1).as_deref(), Some("[Section]"));
        assert_eq!(text(Field::Date, 1), None);
        assert_eq!(deck.text(Field::Agenda, 3), Some(("Market\rEurope\rPlan".into(), "01*0".into())));
        assert_eq!(deck.text(Field::Agenda, 4), Some(("Market\rEurope\rPlan".into(), "010".into())), "an overview");
        assert_eq!(deck.text(Field::Section, 99), None, "the slide is gone");
        let plain = Deck { slides: vec![(1, None), (2, None)], sections: vec![theirs(0, "Intro"), theirs(1, "Annex")], ..deck.clone() };
        assert_eq!(plain.text(Field::Section, 2).unwrap().0, "Annex", "without an agenda, PowerPoint's own section");
        for (field, ..) in FIELDS {
            assert_eq!(read_tag(&write_tag(field, "")), Some((field, String::new())));
        }
        assert_eq!(read_tag(&write_tag(Field::Agenda, "01*0")), Some((Field::Agenda, "01*0".into())));
        assert_eq!(read_tag("something else"), None);
    }

    #[test]
    fn a_section_slide_says_the_name_and_the_number_of_its_chapter() {
        let deck = deck();
        let text = |field, slide| deck.text(field, slide).map(|(text, _)| text);
        assert_eq!((text(Field::Chapter, 3).as_deref(), text(Field::Number, 3).as_deref()), (Some("Europe"), Some("1.1")));
        assert_eq!(text(Field::Number, 5).as_deref(), Some("02"));
        assert_eq!((text(Field::Chapter, 4), text(Field::Number, 4)), (None, None), "no chapter starts there, so it is left alone");
        for field in [Field::Chapter, Field::Number] {
            assert_eq!(read_tag(&write_tag(field, "")), Some((field, String::new())));
        }
        assert_eq!(offered().collect::<Vec<_>>(), ["Case code", "Case name", "File path", "Date", "Presentation title", "Section", "Agenda"], "the others only come with a slide");
        assert!(FIELDS.iter().all(|(.., label)| !label.to_lowercase().contains("chapter")), "one word for it everywhere");
    }

    #[test]
    fn a_name_typed_over_the_large_title_renames_the_chapter() {
        let was = deck();
        let name = spot(&was, 3, Field::Chapter);
        let spots = [lists(&was), vec![name.clone()]].concat();
        let typed = |text: &str| [lists(&was), vec![Spot { text: text.into(), ..name.clone() }]].concat();

        let mut seen = calm(&was, spots.clone());
        let Todo::Rename(shape, slides) = seen.decide(was.clone(), typed("Where we\rinvest "), Vec::new) else { panic!("not seen as a new name") };
        assert_eq!((shape, &slides[1]), (name.shape, &(3, chapter("Where we invest", 1).unwrap())));
        assert_eq!(slides[0], (2, chapter("Market", 0).unwrap()));

        let mut seen = calm(&was, spots.clone());
        assert_eq!(seen.decide(was.clone(), typed(""), Vec::new), Todo::Sync, "a chapter has a name");

        // Broken into two lines by hand, it is still the same name.
        let mut seen = calm(&was, spots);
        assert_eq!(seen.decide(was.clone(), typed("Eu\u{b}rope"), Vec::new), Todo::Rename(name.shape, vec![(2, chapter("Market", 0).unwrap()), (3, chapter("Eu rope", 1).unwrap()), (5, chapter("Plan", 0).unwrap())]));
        let long = Deck { slides: vec![(1, chapter("Where we invest", 0))], ..was };
        let broken = Spot { text: "Where we\u{b}invest".into(), ..spot(&long, 1, Field::Chapter) };
        assert!(long.is_right(&broken));
        assert_eq!(calm(&long, vec![spot(&long, 1, Field::Chapter)]).decide(long.clone(), vec![broken], Vec::new), Todo::Nothing);
    }

    #[test]
    fn the_agenda_slide_says_where_every_chapter_starts() {
        let deck = with_agenda();
        assert_eq!(deck.text(Field::Contents, 6), Some(("Market\t3\rEurope\t4\rPlan\t6".into(), "010".into())));
        let later = Deck { first_page: 10, ..deck.clone() };
        assert_eq!(later.text(Field::Contents, 6).unwrap().0, "Market\t12\rEurope\t13\rPlan\t15");
        let painted = agenda_list(&deck);
        assert!(deck.is_right(&painted), "the size and the theme are not up to the deck");
        assert!(!deck.is_right(&Spot { look: painted.look.replace("010", "000"), ..painted.clone() }) && !later.is_right(&painted));
        assert!(!deck.is_right(&Spot { look: "010 24 slate".into(), ..painted }), "from before its lines were links");
    }

    #[test]
    fn the_agenda_leads_to_the_sections_and_they_lead_back() {
        let mut deck = with_agenda();
        for (_, chapter) in deck.slides.iter_mut().filter(|(_, chapter)| chapter.is_some()) {
            *chapter = Some(Chapter { name: "To do".into(), level: 0 });
        }
        let mut now = deck.clone();
        now.slides.swap(2, 3);
        let list = Spot { look: format!("000 24 slate {}", deck.links()), ..spot(&deck, 6, Field::Contents) };
        assert_eq!(deck.text(Field::Contents, 6), now.text(Field::Contents, 6));
        assert!(deck.is_right(&list) && !now.is_right(&list), "it says the same and leads elsewhere");

        let first = deck.slides.iter().find(|(_, chapter)| chapter.is_some()).unwrap().0;
        let number = spot(&deck, first, Field::Number);
        assert_eq!(number.look, "6");
        deck.agendas.clear();
        assert!(!deck.is_right(&number), "there is no agenda to go back to");
    }

    #[test]
    fn an_agenda_without_chapters_has_topics_to_type_over() {
        let empty = Deck { slides: vec![(1, None), (6, None)], agendas: vec![6], ..deck() };
        let sample = Spot { look: format!("- 24 slate {}", empty.links()), ..spot(&empty, 6, Field::Contents) };
        assert_eq!((sample.text.as_str(), empty.is_right(&sample)), (agenda::SAMPLE, true));
        let topics = Spot { text: "Results\rNext steps".into(), ..sample.clone() };
        let sections = with_agenda();
        assert!(!sections.is_right(&sample), "nobody needs the sample once there are sections");
        assert!(empty.is_right(&topics) && sections.is_right(&topics), "what somebody typed is never written over");
        let list = agenda_list(&sections);
        assert!(!empty.is_right(&list), "all sections were deleted");
    }

    #[test]
    fn the_agenda_slide_follows_slides_and_names() {
        let was = with_agenda();
        let list = agenda_list(&was);
        let spots = [lists(&was), vec![list.clone()]].concat();
        let mut now = was.clone();
        now.slides.insert(2, (7, None));
        assert_eq!(calm(&was, spots.clone()).decide(now, spots.clone(), Vec::new), Todo::Sync, "every page is one further");
        let mut now = was.clone();
        now.slides.swap(4, 5);
        assert_eq!(calm(&was, spots.clone()).decide(now, spots.clone(), Vec::new), Todo::Reorder(was.ids()), "a plain slide went behind the plan");
        let renumbered = Deck { first_page: 0, ..was.clone() };
        assert_eq!(calm(&was, spots.clone()).decide(renumbered, spots.clone(), Vec::new), Todo::Sync, "no slide moved, so there is nothing to undo");
        let mut now = was.clone();
        now.slides.remove(1);
        now.agendas.clear();
        assert_eq!(calm(&was, spots.clone()).decide(now, lists(&was), Vec::new), Todo::Nothing, "the lists on the section slides are still right");

        let typed = Spot { text: "Market\t3\rEMEA and\u{b}more\t4\rPlan\t6".into(), ..list.clone() };
        let Todo::Rename(shape, slides) = calm(&was, spots.clone()).decide(was.clone(), [lists(&was), vec![typed]].concat(), Vec::new) else { panic!("not seen as a new name") };
        assert_eq!((shape, &slides[1]), (list.shape, &(3, chapter("EMEA and more", 1).unwrap())));
        for broken in ["Market\t3\rPlan\t6", "Market\t3\rEu\rrope\t4\rPlan\t6", "Market\t3\r \t4\rPlan\t6"] {
            let typed = Spot { text: broken.into(), ..list.clone() };
            assert_eq!(calm(&was, spots.clone()).decide(was.clone(), [lists(&was), vec![typed]].concat(), Vec::new), Todo::Sync, "{broken:?} comes back as it was");
        }
    }

    #[test]
    fn a_title_typed_on_the_title_slide_is_the_title_everywhere() {
        let was = with_title();
        let field = spot(&was, 4, Field::Title);
        assert_eq!((field.text.as_str(), deck().text(Field::Title, 4).unwrap().0.as_str()), ("How we grow", "[Presentation title]"));
        let spots = [lists(&was), vec![cover("How we grow")]].concat();
        let typed = Spot { text: "How we\rwin".into(), ..cover("How we grow") };
        let now = Deck { title: Some("How we win".into()), ..was.clone() };
        let mut seen = calm(&was, spots.clone());
        assert_eq!(seen.decide(now.clone(), [lists(&was), vec![typed.clone()]].concat(), || vec![field.clone()]), Todo::Retitle(11, "How we\rwin".into()));
        assert!(seen.was.is_some(), "the typing is still one undo away");
        let done = [lists(&was), vec![cover("How we\rwin")]].concat();
        assert_eq!(seen.decide(now.clone(), done, || vec![spot(&now, 4, Field::Title)]), Todo::Nothing);
        assert_eq!(seen.decide(was.clone(), spots.clone(), || vec![field.clone()]), Todo::Nothing, "undone");

        // Alone, too: its size has to fit.
        assert_eq!(calm(&was, spots.clone()).decide(now, [lists(&was), vec![typed]].concat(), Vec::new), Todo::Retitle(11, "How we\rwin".into()));
        let gone = Deck { title: None, ..was.clone() };
        let empty = Spot { text: String::new(), ..cover("How we grow") };
        assert_eq!(calm(&was, spots).decide(gone, [lists(&was), vec![empty]].concat(), Vec::new), Todo::Retitle(11, String::new()));
    }

    #[test]
    fn a_title_typed_into_a_field_goes_to_the_title_slide() {
        let was = with_title();
        let field = spot(&was, 4, Field::Title);
        let typed = |text: &str| vec![cover("How we grow"), Spot { text: text.into(), ..field.clone() }];
        let mut seen = calm(&was, typed("How we grow"));
        assert_eq!(seen.decide(was.clone(), typed("How we win"), Vec::new), Todo::Retitle(field.shape, "How we win".into()));
        assert_eq!(calm(&was, typed("How we grow")).decide(was.clone(), typed(" "), Vec::new), Todo::Sync, "an empty box could not be seen");
        let without = deck();
        let field = spot(&without, 4, Field::Title);
        let typed = Spot { text: "How we win".into(), ..field.clone() };
        assert_eq!(calm(&without, vec![field]).decide(without, vec![typed], Vec::new), Todo::Sync, "no slide could keep it");
    }

    #[test]
    fn a_title_slide_that_is_deleted_takes_the_title_with_it_in_one_step() {
        let was = with_title();
        let mut now = Deck { title: None, title_slide: None, ..was.clone() };
        now.slides.remove(0);
        let tracker = spot(&was, 4, Field::Tracker);
        assert_eq!(calm(&was, lists(&was)).decide(now, lists(&was), || vec![tracker]), Todo::Reorder(was.ids()));
    }

    #[test]
    fn the_tracker_says_the_title_and_the_section() {
        let text = |deck: &Deck, slide| deck.text(Field::Tracker, slide).unwrap().0;
        let (with, without) = (with_title(), deck());
        assert_eq!(text(&with, 4), "How we grow  |  Market – Europe");
        assert_eq!(text(&with, 1), "How we grow", "before the first section");
        assert_eq!(text(&without, 4), "Market – Europe", "without a title slide");
        assert_eq!(text(&without, 1), sample_tracker());
        let mut long = Deck { title: Some("A title that says so much about everything we do that nobody would ever want to read all of it".into()), ..with };
        let line = text(&long, 4);
        assert!(line.chars().count() <= TRACKER_LETTERS && line.ends_with("…  |  Market – Europe"), "{line}");
        long.slides[1].1 = chapter("A section with a name that is much longer than any name should ever be, as we all know", 0);
        let line = text(&long, 2);
        assert!(line.chars().count() <= TRACKER_LETTERS && line.starts_with("A title that says") && line.matches('…').count() == 2, "{line}");
    }

    #[test]
    fn a_tracker_follows_unless_somebody_typed_over_it() {
        let (titled, plain) = (with_title(), deck());
        let tracker = spot(&plain, 4, Field::Tracker);
        assert!(plain.is_right(&tracker) && !titled.is_right(&tracker));
        let typed = Spot { text: "My own words".into(), ..tracker };
        assert!(plain.is_right(&typed) && titled.is_right(&typed));

        let part = |part| serde_json::to_string(&PartTag { part, look: Look::SLATE, is_short: false, ground: None }).unwrap();
        let read = |field: Option<&str>, part: &str, text: &str| read_spot(field, Some(part), text);
        // They used to follow the section only.
        assert_eq!(read(Some("section"), &part(Part::Tracker), "Market – Europe"), Some((Field::Tracker, stamp("Market – Europe"))));
        let (field, look) = read(None, &part(Part::Tracker), sample_tracker()).unwrap();
        let sample = Spot { slide: 1, shape: 7, field, look, text: sample_tracker().into() };
        assert!(plain.is_right(&sample) && !titled.is_right(&sample), "one that nobody has filled gets the title");
        assert!(titled.is_right(&Spot { text: "Mine".into(), ..sample }));
        assert_eq!(read(None, &part(Part::Sticker), "Preliminary"), None);
        assert_eq!(read(Some("section"), "", "Market"), Some((Field::Section, String::new())));
    }

    #[test]
    fn a_sub_section_slide_names_its_section_and_lists_only_its_neighbours() {
        let mut deck = deck();
        deck.slides.insert(4, (7, chapter("Asia", 1)));
        deck.slides.push((8, chapter("Money", 1)));
        let text = |field, slide| deck.text(field, slide).unwrap();
        assert_eq!(text(Field::Around, 7).0, "Market");
        assert_eq!(text(Field::Siblings, 7), ("Europe\rAsia".into(), "00*".into()));
        assert_eq!((text(Field::Siblings, 8).0.as_str(), text(Field::Around, 8).0.as_str()), ("Money", "Plan"));
        let alone = Deck { slides: vec![(3, chapter("Europe", 1))], ..deck.clone() };
        assert_eq!((alone.text(Field::Around, 3).unwrap().0.as_str(), alone.text(Field::Siblings, 3).unwrap().0.as_str()), (" ", "Europe"), "the slide of its section is gone");

        let rename = |field, typed: &str| {
            let was = spot(&deck, 7, field);
            let mut seen = calm(&deck, vec![was.clone()]);
            match seen.decide(deck.clone(), vec![Spot { text: typed.into(), ..was }], Vec::new) {
                Todo::Rename(_, slides) => slides.into_iter().map(|(_, c)| c.name).collect::<Vec<_>>().join(", "),
                other => format!("{other:?}"),
            }
        };
        assert_eq!(rename(Field::Around, "Markets"), "Markets, Europe, Asia, Plan, Money");
        assert_eq!(rename(Field::Siblings, "EMEA\rAsia"), "Market, EMEA, Asia, Plan, Money");
        assert_eq!(rename(Field::Siblings, "Asia"), "Sync", "a line that is deleted comes back, and its slide stays");
    }

    #[test]
    fn a_title_takes_three_lines_at_most_and_no_word_is_cut() {
        let needs = |lines: &[&str]| needs_less(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>());
        assert!(!needs(&["How we get ", "from the plan ", "to results"]) && needs(&["How we ", "get from ", "the plan ", "to results"]));
        assert!(needs(&["Internationali", "sierung"]), "a word was cut");
        assert!(!needs(&["Go-to-", "market"]) && !needs(&["Plan"]) && !needs(&[]));
        assert!(!needs(&["市场", "进入"]), "there a line may end anywhere");
        assert!(!needs(&["One\r", "Two\r", "Three\r", "Four"]), "somebody wanted four");
        assert!(needs(&["One\r", "Two\r", "Three\r", "Four and ", "more"]));
    }

    #[test]
    fn the_size_of_a_title_belongs_to_what_it_said() {
        let deck = deck();
        let title = Spot { look: format!("48 {}", stamp("Europe")), ..spot(&deck, 3, Field::Chapter) };
        assert!(deck.is_right(&title) && size_in(&title.look) == Some(48.0));
        assert!(!deck.is_right(&Spot { look: format!("48 {}", stamp("Asia")), ..title.clone() }), "it was made to fit another name");
        assert!(deck.is_right(&Spot { look: String::new(), ..title }), "one from before the sizes is left alone");
    }

    #[test]
    fn a_slide_tells_how_it_is_painted() {
        for page in [Page::Title, Page::Chapter, Page::SubChapter] {
            let dress = Dress { look: Look::SLATE, page };
            assert_eq!(Dress::from_tag(&dress.tag()), dress);
        }
        assert_eq!(Dress::from_tag("slate"), Dress { look: Look::SLATE, page: Page::Chapter }, "from before there were three kinds");
        assert_ne!(Dress { look: Look::SLATE, page: Page::Chapter }.tag(), "slate", "so that it gets the new drawing with the next theme");
    }

    #[test]
    fn only_layouts_of_ours_that_no_slide_uses_are_deleted() {
        let used = [None, Some("slate sub".to_string())];
        assert!(is_spare(Some("slate title"), &used) && is_spare(Some("garnet"), &used));
        assert!(!is_spare(Some("slate sub"), &used) && !is_spare(None, &used), "in use, and one of the user");
    }

    /// The numbers of artifacts/milestones/M15/section-designs/spec.md, which the user approved.
    #[test]
    fn every_text_stands_where_the_approved_pictures_have_it() {
        let paint = |look, page, field| page_paint(field, Dress { look, page });
        let place = |p: &Paint| (p.at.left, p.at.top, p.at.width, p.at.height);
        for look in Look::ALL {
            let s = look.style();
            let larger = look == Look::GARNET;
            let title = paint(look, Page::Title, Field::Cover);
            assert_eq!((place(&title), title.size_pt, title.text_rgb), ((44.0, 96.0, 544.0, 250.0), if larger { 76.0 } else { 72.0 }, s.section[1]));
            let [line, client, ..] = cover_places(look).map(|(_, paint)| paint);
            assert_eq!((line.at.width, line.size_pt, line.text_rgb, &line.font), (460.0, 24.0, s.section[1], &s.font));
            assert_eq!((client.size_pt, client.text_rgb), (14.0, s.section[2]));
            let sub = paint(look, Page::SubChapter, Field::Chapter);
            assert_eq!((place(&sub), sub.size_pt, sub.text_rgb), ((44.0, 214.0, 480.0, 176.0), if larger { 56.0 } else { 48.0 }, s.ink));
            let around = paint(look, Page::SubChapter, Field::Around);
            assert_eq!((around.size_pt, around.text_rgb, &around.font), (16.0, s.soft, &s.font));
            let number = paint(look, Page::SubChapter, Field::Number);
            assert_eq!((number.size_pt, number.text_rgb, &number.font), (20.0, s.accent, &s.font_numbers));
            assert_eq!(number.at, paint(look, Page::Chapter, Field::Number).at);
            // Baselines: a line has 0.94 of its size above and 0.28 under it.
            let from_top = |p: &Paint| (p.at.top + 0.94 * p.size_pt).round();
            assert_eq!((from_top(&line), from_top(&client), from_top(&number)), (384.0, 60.0, 60.0));
            assert_eq!((around.at.top + around.at.height - 0.28 * around.size_pt).round(), 200.0);
            let dress = Dress { look, page: Page::SubChapter };
            assert_eq!((line_look(dress, true), line_look(dress, false)), ((s.font_strong.as_str(), s.ink), (s.font.as_str(), s.soft)));
        }
    }

    #[test]
    fn every_text_stays_on_the_slide_and_can_be_read_in_every_theme() {
        let texts = [(Page::Title, vec![Field::Cover]), (Page::Chapter, vec![Field::Chapter, Field::Number]), (Page::SubChapter, vec![Field::Chapter, Field::Number, Field::Around])];
        for (look, (page, fields)) in Look::ALL.into_iter().flat_map(|look| texts.clone().map(|text| (look, text))) {
            let dress = Dress { look, page };
            let on = pattern::ground(look.style(), page);
            let places = if page == Page::Title { cover_places(look).map(|(_, paint)| paint).to_vec() } else { vec![] };
            let lines = if page == Page::Title { vec![] } else { vec![line_look(dress, true).1, line_look(dress, false).1] };
            let paints: Vec<Paint> = fields.iter().map(|field| page_paint(*field, dress)).chain(places).collect();
            for rgb in paints.iter().map(|paint| paint.text_rgb).chain(lines) {
                assert!(contrast_ratio(rgb, on) >= 4.5, "{look:?} {page:?}: {rgb:06X} on {on:06X}");
            }
            for (width, height) in [(960.0, 540.0), (720.0, 405.0), (720.0, 540.0)] {
                for at in paints.iter().map(|paint| sized(paint.clone(), width, height).at) {
                    assert!(at.left > 0.0 && at.left + at.width <= width - 40.0 * height / 540.0 && at.top + at.height <= height, "{page:?} on {width} x {height}: {at:?}");
                }
            }
        }
    }

    #[test]
    fn a_title_slide_asks_for_what_belongs_on_it() {
        let places = cover_places(Look::HOUSE);
        let prompts = places.each_ref().map(|(prompt, _)| *prompt);
        assert_eq!(prompts, ["Subtitle", "Client name", "Kind of document", "Date", "Presenter or team", "Confidentiality note"], "PowerPoint keeps the subtitle of a slide in the first place");
        // Three lines of the title at its largest, and two of the subtitle.
        let title = page_paint(Field::Cover, Dress { look: Look::HOUSE, page: Page::Title });
        let title = (346.0 - 3.0 * 0.9 * 1.22 * title.size_pt, 346.0);
        let boxes: Vec<_> = places.iter().map(|(_, p)| p.at).collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a.top >= title.1 || a.top + a.height <= title.0, "{a:?} runs into the title");
            for b in &boxes[..i] {
                let is_apart = |a: &RectPt, b: &RectPt| a.left + a.width <= b.left || a.top + a.height <= b.top;
                assert!(is_apart(a, b) || is_apart(b, a), "{a:?} on {b:?}");
            }
        }
        assert!(boxes[0].height >= 2.0 * 1.22 * 24.0);
    }

    #[test]
    fn a_title_slide_from_before_it_had_places_stays_as_it_is() {
        assert!(!Dress::from_tag("slate title").look.is_known());
    }

    #[test]
    fn a_long_list_of_chapters_stays_on_the_slide() {
        let bottom = |lines: usize| {
            let (top, size, after) = list_place(lines);
            top + lines as f64 * (size * 1.22 + after)
        };
        let (top, size, after) = list_place(3);
        assert_eq!((size, (top + 0.94 * size).round(), (size * 1.22 + after).round()), (14.0, 440.0, 24.0), "first baseline and step");
        assert!(list_place(7).0 < top, "it starts higher");
        for lines in 1..40 {
            assert!(bottom(lines) <= 540.0 && list_place(lines).0 >= 355.0, "{lines} lines");
        }
    }

    #[test]
    fn a_theme_paints_the_title_and_number_of_a_section_slide() {
        let (house, garnet) = (Look::HOUSE.style(), Look::GARNET.style());
        let paint = |field, look| page_paint(field, Dress { look, page: Page::Chapter });
        let title = paint(Field::Chapter, Look::HOUSE);
        assert_eq!((title.at.left, title.size_pt, title.text_rgb, title.font.as_str()), (44.0, 62.0, house.section[1], house.font_title.as_str()));
        assert_eq!(paint(Field::Chapter, Look::GARNET).size_pt, 72.0);
        assert_eq!(paint(Field::Number, Look::GARNET).font, garnet.font_numbers);
        assert_eq!(current_lines("01*0"), [false, true, false]);
        let small = sized(title, 720.0, 405.0);
        assert_eq!((small.at.left, small.at.width, small.size_pt), (33.0, 360.0, 47.0));
    }

    #[test]
    fn a_moved_divider_is_moved_again_together_with_the_lists() {
        let was = deck();
        let mut seen = calm(&was, lists(&was));
        let mut now = was.clone();
        now.slides.swap(1, 4);
        assert_eq!(seen.decide(now.clone(), lists(&was), Vec::new), Todo::Reorder(vec![1, 2, 3, 4, 5]));
        assert_eq!(seen.decide(now.clone(), lists(&was), Vec::new), Todo::Nothing, "undone, so it stays");
        assert_eq!(seen.decide(now.clone(), lists(&now), Vec::new), Todo::Nothing);
        let mut plain = now.clone();
        plain.slides.swap(0, 3);
        assert_eq!(seen.decide(plain.clone(), lists(&plain), Vec::new), Todo::Nothing, "no list is wrong");
    }

    #[test]
    fn deleted_and_new_dividers_change_the_lists() {
        let was = deck();
        let mut seen = calm(&was, lists(&was));
        let mut now = was.clone();
        now.slides.remove(2);
        let left = |spots: Vec<Spot>| -> Vec<Spot> { spots.into_iter().filter(|s| s.slide != 3).collect() };
        assert_eq!(seen.decide(now, left(lists(&was)), Vec::new), Todo::Reorder(vec![1, 2, 3, 4, 5]));

        let mut seen = calm(&was, lists(&was));
        let mut now = was.clone();
        now.slides.insert(3, (6, chapter("Europe", 1)));
        assert_eq!(seen.decide(now, lists(&was), Vec::new), Todo::Sync, "undoing would lose a slide that nobody can bring back");
    }

    #[test]
    fn a_new_level_changes_the_lists_although_the_names_stay() {
        let was = deck();
        let mut now = was.clone();
        now.slides[2].1 = chapter("Europe", 0);
        assert!(lists(&was).iter().all(|s| !now.is_right(s)));
        assert_eq!(calm(&was, lists(&was)).decide(now, lists(&was), Vec::new), Todo::Sync);
    }

    #[test]
    fn slides_are_not_moved_again_when_that_is_not_safe() {
        let was = Deck { sections: vec![theirs(0, "Intro")], ..deck() };
        let mut now = was.clone();
        now.slides.swap(1, 4);
        let mut seen = calm(&was, lists(&was));
        assert_eq!(seen.decide(now, lists(&was), Vec::new), Todo::Sync, "the slide could end up in another section");
        let was = deck();
        let mut now = was.clone();
        now.slides.swap(1, 4);
        let mut seen = calm(&was, lists(&was));
        seen.was = None;
        assert_eq!(seen.decide(now, lists(&was), Vec::new), Todo::Sync, "something of ours came in between");
    }

    #[test]
    fn a_name_typed_into_a_list_renames_the_chapter() {
        let was = deck();
        let mut seen = calm(&was, lists(&was));
        let mut typed = lists(&was);
        typed[2].text = "Market\rEurope\rRoadmap".into();
        let Todo::Rename(shape, slides) = seen.decide(was.clone(), typed, Vec::new) else { panic!("not seen as a new name") };
        assert_eq!((shape, &slides[2]), (50, &(5, chapter("Roadmap", 0).unwrap())));

        let mut broken = lists(&was);
        broken[0].text = "Market".into();
        assert_eq!(seen.decide(was, broken, Vec::new), Todo::Sync, "a line without its slide comes back");
    }

    /// What happens when the list on this slide says something else all of a sudden.
    fn after_typing(was: &Deck, now: &Deck, slide: u32, field: Field, text: &str) -> Todo {
        let list = if field == Field::Contents { agenda_list(was) } else { spot(was, slide, field) };
        let mut others = lists(was);
        others.retain(|s| s.shape != list.shape);
        let spots = |list: Spot| [others.clone(), vec![list]].concat();
        calm(was, spots(list.clone())).decide(now.clone(), spots(Spot { text: text.into(), ..list }), Vec::new)
    }

    #[test]
    fn a_moved_line_moves_the_section_with_its_slides() {
        let was = with_agenda();
        let on_agenda = |text: &str| after_typing(&was, &was, 6, Field::Contents, text);
        let shape = spot(&was, 6, Field::Contents).shape;
        assert_eq!(on_agenda("Plan\t6\rMarket\t3\rEurope\t4"), Todo::Move(shape, vec![1, 6, 5, 2, 3, 4]));
        assert_eq!(on_agenda("Europe\t4\rMarket\t3\rPlan\t6"), Todo::Move(shape, vec![1, 6, 3, 4, 2, 5]), "without its sub-section");
        assert_eq!(on_agenda("\rEurope\t4\rPlan\t6\rMarket\t3\r"), Todo::Move(shape, vec![1, 6, 3, 4, 5, 2]), "cutting and pasting leaves empty lines");
        assert_eq!(on_agenda("Market\t3\rEurope\t4\rPlan\t6\r"), Todo::Sync, "nothing was moved");
        assert_eq!(on_agenda("Plan\t6\rMarket\t3"), Todo::Sync, "a line is missing");

        let was = deck();
        let on_section = |text: &str| after_typing(&was, &was, 3, Field::Agenda, text);
        assert_eq!(on_section("Plan\rMarket\rEurope"), Todo::Move(30, vec![1, 5, 2, 3, 4]));
        assert!(matches!(on_section("Plan\rMarket\rEMEA"), Todo::Rename(30, _)), "new names are no move");
    }

    #[test]
    fn a_line_moved_among_the_sub_sections_moves_only_those() {
        let mut was = deck();
        was.slides.insert(4, (7, chapter("Asia", 1)));
        was.slides.push((8, chapter("Money", 1)));
        let shape = spot(&was, 7, Field::Siblings).shape;
        assert_eq!(after_typing(&was, &was, 7, Field::Siblings, "Asia\rEurope"), Todo::Move(shape, vec![1, 2, 7, 3, 4, 5, 8]));
    }

    #[test]
    fn lines_with_the_same_name_move_in_the_order_they_come() {
        let mut was = deck();
        was.slides[2].1 = chapter("Summary", 1);
        was.slides.push((7, chapter("Summary", 1)));
        let after = |text: &str| after_typing(&was, &was, 2, Field::Agenda, text);
        assert_eq!(after("Plan\rSummary\rMarket\rSummary"), Todo::Move(20, vec![1, 5, 3, 4, 2, 7]));
        assert_eq!(after("Summary\rMarket\rSummary\rPlan"), Todo::Move(20, vec![1, 3, 4, 2, 7, 5]));
    }

    #[test]
    fn a_moved_line_survives_slides_that_change_right_after_it() {
        let was = deck();
        let mut now = was.clone();
        now.slides.insert(2, (9, None));
        now.slides.push((8, chapter("Annex", 0)));
        assert_eq!(after_typing(&was, &now, 2, Field::Agenda, "Plan\rMarket\rEurope"), Todo::Move(20, vec![1, 5, 2, 9, 3, 4, 8]), "what is new stays where it is");
        let mut now = was.clone();
        now.slides.remove(2);
        assert_eq!(after_typing(&was, &now, 2, Field::Agenda, "Plan\rMarket\rEurope"), Todo::Move(20, vec![1, 5, 2, 4]));
    }

    #[test]
    fn a_moved_line_can_be_undone_and_moved_again() {
        let was = deck();
        let mut now = was.clone();
        now.slides = [1, 5, 2, 3, 4].map(|id| was.slides.iter().find(|(of, _)| *of == id).unwrap().clone()).to_vec();
        let mut typed = lists(&was);
        typed[0].text = "Plan\rMarket\rEurope".into();
        let mut seen = calm(&was, lists(&was));
        let todo = Todo::Move(20, now.ids());
        assert_eq!(seen.decide(was.clone(), typed.clone(), Vec::new), todo);
        assert_eq!(seen.decide(was.clone(), typed.clone(), Vec::new), Todo::Nothing, "it failed, or only that was undone");
        assert_eq!(seen.decide(now.clone(), lists(&now), Vec::new), Todo::Nothing);
        assert_eq!(seen.decide(was.clone(), lists(&was), Vec::new), Todo::Nothing, "undone");
        assert_eq!(seen.decide(was.clone(), typed, Vec::new), todo, "the user moves the line again");

        // Undo brought back the slides and an old list: neither a new name nor one more move.
        let mut old = lists(&now);
        *old.iter_mut().find(|s| s.slide == 3).unwrap() = spot(&was, 3, Field::Agenda);
        assert_eq!(calm(&now, lists(&now)).decide(was, old, Vec::new), Todo::Reorder(now.ids()));
    }

    #[test]
    fn a_typed_name_survives_a_slide_added_right_after_it() {
        let was = deck();
        let mut typed = lists(&was);
        typed[1].text = "Market\rAsia\rPlan".into();
        let mut now = was.clone();
        now.slides.insert(3, (6, None));
        now.slides.swap(1, 5);
        let mut seen = calm(&was, lists(&was));
        let Todo::Rename(_, slides) = seen.decide(now.clone(), typed, Vec::new) else { panic!("the name is lost") };
        let names = [(5, "Plan", 0), (3, "Asia", 1), (2, "Market", 0)].map(|(id, name, level)| (id, chapter(name, level).unwrap()));
        assert_eq!(slides, names, "by slide, as another one may come in before they are written");
        assert!(seen.was.is_none(), "one undo would take back the new slide, not the name");

        // The slides were swapped, the lists followed, and one Undo took only the lists back.
        let mut swapped = was.clone();
        swapped.slides.swap(1, 4);
        let mut seen = calm(&swapped, lists(&swapped));
        assert_eq!(seen.decide(now, lists(&was), Vec::new), Todo::Sync, "old lists are not typed names");
    }

    #[test]
    fn fields_on_other_slides_follow_too() {
        let was = deck();
        let section = spot(&was, 4, Field::Section);
        let mut seen = calm(&was, lists(&was));
        let mut now = was.clone();
        now.slides.swap(0, 3);
        assert_eq!(seen.decide(now, lists(&was), || vec![section]), Todo::Reorder(vec![1, 2, 3, 4, 5]), "it now lies before the first chapter");

        let mut seen = calm(&was, lists(&was));
        assert_eq!(seen.decide(was.clone(), lists(&was), || panic!("nothing has changed")), Todo::Nothing);
        let renamed = Deck { case_code: "CD-34".into(), ..was.clone() };
        assert_eq!(seen.decide(renamed, lists(&was), || vec![spot(&was, 1, Field::CaseCode)]), Todo::Sync);

        let mut typed_over = spot(&was, 1, Field::CaseCode);
        typed_over.text = "mine".into();
        let spots = [lists(&was), vec![typed_over]].concat();
        assert_eq!(seen.decide(was, spots, Vec::new), Todo::Sync, "only the dialog changes the case code");
    }

    #[test]
    fn what_was_undone_can_be_done_once_more() {
        let was = deck();
        let mut seen = calm(&was, lists(&was));
        let mut now = was.clone();
        now.slides.swap(1, 4);
        assert_ne!(seen.decide(now.clone(), lists(&was), Vec::new), Todo::Nothing);
        assert_eq!(seen.decide(now.clone(), lists(&now), Vec::new), Todo::Nothing);
        seen.was = Some((1, Vec::new()));
        assert_eq!(seen.decide(was.clone(), lists(&was), Vec::new), Todo::Nothing, "undone");
        assert_ne!(seen.decide(now, lists(&was), Vec::new), Todo::Nothing, "the user moves the slide again");

        let field = spot(&was, 1, Field::CaseCode);
        let typed = Spot { text: "mine".into(), ..field.clone() };
        let mut seen = calm(&was, vec![field.clone()]);
        assert_eq!(seen.decide(was.clone(), vec![typed.clone()], Vec::new), Todo::Sync);
        assert_eq!(seen.decide(was.clone(), vec![field], Vec::new), Todo::Nothing);
        assert_eq!(seen.decide(was, vec![typed], Vec::new), Todo::Nothing, "Undo has to get past it");
    }

    #[test]
    fn only_what_the_user_deleted_is_deleted_again() {
        let result = |now: &[u32], want: &[u32]| {
            let (gone, steps) = put_back(now, &[1, 2, 3, 4], want);
            let mut slides: Vec<u32> = now.iter().copied().filter(|id| !gone.contains(id)).collect();
            for (id, to) in steps {
                slides.retain(|s| *s != id);
                slides.insert(to, id);
            }
            slides
        };
        assert_eq!(result(&[1, 2, 3, 4], &[1, 4, 3]), [1, 4, 3]);
        assert_eq!(result(&[1, 2, 3, 9, 4], &[4, 1, 2, 3]), [4, 1, 2, 3, 9], "a new slide stays behind the same one");
        assert_eq!(result(&[9, 1, 2, 3, 4], &[1, 3, 4]), [9, 1, 3, 4]);
        assert_eq!(result(&[1, 2, 4], &[2, 1, 3, 4]), [2, 1, 4], "one that is gone by now needs no move");
    }

    #[test]
    fn slides_go_back_into_order_with_few_moves() {
        let apply = |now: &[u32], want: &[u32]| {
            let mut slides = now.to_vec();
            let steps = moves(now, want);
            for (id, to) in &steps {
                slides.retain(|s| s != id);
                slides.insert(*to, *id);
            }
            assert_eq!(slides, want);
            steps.len()
        };
        assert_eq!(apply(&[1, 2, 3, 4, 5], &[1, 2, 3, 4, 5]), 0);
        assert_eq!(apply(&[1, 2, 3, 4, 5], &[2, 3, 4, 5, 1]), 1, "down");
        assert_eq!(apply(&[1, 2, 3, 4, 5], &[1, 5, 2, 3, 4]), 1, "up");
        assert_eq!(apply(&[1, 2, 3, 4, 5], &[3, 4, 5, 1, 2]), 2, "a block");
        apply(&[1, 2, 3, 4, 5], &[5, 4, 3, 2, 1]);
    }
}
