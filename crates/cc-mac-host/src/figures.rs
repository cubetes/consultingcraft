//! Diagrams with a list, on the slide. `cc_charts::figure` decides where every shape goes.
//!
//! A figure is one group of normal shapes. The tag on the group holds the list, and every change draws the whole group
//! again in one undo step. Texts typed on the slide are read back first, so none of them is lost.

use crate::arrange::{tag, MSO_BRING_TO_FRONT};
use crate::art::{self, kept, set_color, shade};
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::{clear_of, dispatch};
use crate::host::MacPowerPointHost;
use crate::parts::{MARGIN, MSO_SHAPE_ROUNDED};
use crate::smart::new_grid_name;
use crate::take_over::forget_looks;
use crate::{hint, own_styles, write_log_line};
use cc_charts::figure::{self, frame_of, holds, steps_of, Choice, Colors, Control, Edit, End, Family, Figure, Frame, Gradient, Hand, IconPicture, Make, Outline, Row, Side, SmallShape, Spot, Stand, Text};
use cc_charts::style::Look;
use cc_office_com::{HostError, OfficeHost, RectPt, ShapeSnapshot};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(crate) const TAG_FIGURE: &str = "CC_FIGURE";
/// Of a figure in a style. One in Plain keeps version 1.
const VERSION: u32 = 2;
/// Stands for no style in the menu and in the tag of the deck, and never in that of a figure.
pub(crate) const PLAIN: &str = "plain";
/// The style that is another one in each theme.
pub(crate) const THEME: &str = "theme";
/// What the color of any gradient reads as: PowerPoint may say anything, and no color is this high.
// lean: another gradient in place of ours goes unnoticed; compare the stops if people do that.
const GRADIENT: u32 = 0x100_0000;
const MSO_FILL_GRADIENT: i32 = 3;
const MSO_SHAPE_RECTANGLE: i32 = 1;
const MSO_SHAPE_OVAL: i32 = 9;
const MSO_LINE_DASH: i32 = 4;
const MSO_ARROWHEAD_TRIANGLE: i32 = 2;
const MSO_ARROWHEAD_OVAL: i32 = 6;
const GONE: &str = "This diagram is no longer on the slide.";
const BY_HAND: &str = "One part of this diagram changed by hand. Redraw or any change here puts it back.";
const PLAIN_NOW: &str = "This diagram is in Plain now: its style is not in this deck.";

/// x, y, width and height on the slide.
type Place = [f64; 4];
/// A shape as it was drawn: its place and its fill, as `fill_of` reads it.
type Drawn = (f64, f64, f64, f64, Option<u32>);

/// The tag on the group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stored {
    v: u32,
    /// Finds the group again after an undo in PowerPoint.
    key: String,
    look: String,
    /// `None` is Plain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    /// What the figure was laid out in.
    area: Place,
    /// The group as drawn. A group that was moved or resized takes the area along.
    at: Place,
    figure: Figure,
    drawn: BTreeMap<String, Drawn>,
}

/// A shape of the group as it is now.
#[derive(Debug, Clone, PartialEq)]
struct Child {
    name: String,
    text: String,
    at: Place,
    fill: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
struct Reading {
    tag: String,
    at: Place,
    children: Vec<Child>,
    /// Neither turned nor flipped: PowerPoint tells the places of the shapes as if the group were not.
    is_upright: bool,
}

const MAX_HISTORY: usize = 50;

struct Session {
    /// Slide ids repeat across decks, so the slide itself tells us which deck the figure is in.
    slide: ComDispatch,
    slide_id: u32,
    shape_id: u32,
    /// As last read or drawn, with the texts of the slide.
    stored: Stored,
    /// The list in the tag. The history leads on from it.
    written: Figure,
    history: Vec<Figure>,
    /// The group at the last look, `None` while it is gone.
    seen: Option<Reading>,
    last_look: Instant,
    /// While the panel shows the looks.
    wants_pictures: bool,
}

thread_local! {
    static ACTIVE_FIGURE: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// The key of the figure just inserted, until a panel opens.
    static NEW_FIGURE: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[derive(Debug, Serialize)]
struct RowState {
    level: u8,
    rgb: Option<u32>,
    icon: Option<String>,
    cells: Vec<String>,
    /// The shape with that color, on the slide. `None` without one, or while nobody knows where it is.
    outline: Option<Vec<[f64; 6]>>,
    /// The words of the row that do not stand on it.
    texts: Vec<Place>,
}

#[derive(Debug, Serialize)]
struct ChoiceState {
    #[serde(flatten)]
    choice: Choice,
    place: figure::Place,
    /// One for each option.
    pictures: Option<Vec<Vec<SmallShape>>>,
}

/// The whole panel.
#[derive(Debug, Serialize)]
pub(crate) struct FigureState {
    ok: bool,
    name: &'static str,
    heading: String,
    /// In the first state of a figure from the menu.
    is_new: bool,
    slide_id: u32,
    shape_id: u32,
    columns: &'static [&'static str],
    levels: u8,
    rows: Vec<RowState>,
    selected: Option<usize>,
    choices: Vec<ChoiceState>,
    /// All there are to choose from. Only the state that opens the column has them.
    icons: Option<Vec<IconPicture>>,
    can_undo: bool,
    notice: Option<&'static str>,
    error: Option<String>,
}

/// Where the area lies now that the group went from `at` to `now`.
fn mapped(area: Place, at: Place, now: Place) -> Place {
    let by = |i: usize| if at[i + 2] > 0.0 { now[i + 2] / at[i + 2] } else { 1.0 };
    let (x, y) = (by(0), by(1));
    [now[0] + (area[0] - at[0]) * x, now[1] + (area[1] - at[1]) * y, area[2] * x, area[3] * y]
}

/// A shape is missing, extra, filled otherwise, or elsewhere within the group. A text is no sign: it goes into the list.
fn changed_by_hand(drawn: &BTreeMap<String, Drawn>, at: Place, children: &[Child], now: Place) -> bool {
    children.len() != drawn.len()
        || drawn.iter().any(|(name, &(x, y, width, height, fill))| {
            let Some(child) = children.iter().find(|child| child.name == *name) else { return true };
            let wanted = mapped([x, y, width, height], at, now);
            child.fill != fill || wanted.iter().zip(child.at).any(|(want, is)| (want - is).abs() > 1.0)
        })
}

/// The outline of a row's shape on the slide now, and where its words are that do not stand on it.
// lean: a single part that was turned by hand counts as upright; read `Rotation` of every shape if people do that.
fn lies(row: usize, shape: Option<&Spot>, spots: &[Spot], reading: &Reading) -> (Option<Vec<[f64; 6]>>, Vec<Place>) {
    if !reading.is_upright {
        return (None, Vec::new());
    }
    // Each shape as it is, not the plan in the area of now: a stretched group is not laid out anew.
    let way = |spot: &Spot| {
        let Frame { x, y, width, height } = frame_of(&spot.outline);
        reading.children.iter().find(|child| child.name == spot.name).map(|child| ([x, y, width, height], child.at))
    };
    let moved = |place: Place, (was, now): (Place, Place)| mapped(place, was, now).map(|v| (v * 10.0).round() / 10.0);
    let outline = shape.and_then(|shape| {
        let way = way(shape)?;
        let step = |step: [(f64, f64); 3]| {
            let [a, b, to] = step.map(|(x, y)| moved([x, y, 0.0, 0.0], way));
            [a[0], a[1], b[0], b[1], to[0], to[1]]
        };
        Some(steps_of(&shape.outline).into_iter().map(step).collect())
    });
    let words = spots.iter().filter(|spot| spot.row == Some(row)).filter_map(|spot| {
        let Frame { x, y, width, height } = spot.text.as_ref()?.room;
        let is_on_it = shape.is_some_and(|shape| holds(&shape.outline, (x + width / 2.0, y + height / 2.0)));
        way(spot).filter(|_| !is_on_it).map(|way| moved([x, y, width, height], way))
    });
    (outline, words.collect())
}

/// The list in the tag, or a sentence about why it cannot be opened.
fn read_stored(tag: &str) -> Result<Stored, HostError> {
    let version = serde_json::from_str::<serde_json::Value>(tag).ok().and_then(|json| json["v"].as_u64());
    if version.is_some_and(|v| v > u64::from(VERSION)) {
        return Err(hint("This diagram was made with a newer version of ConsultingCraft. Update ConsultingCraft to change it."));
    }
    serde_json::from_str(tag).map_err(|_| hint("The list of this diagram cannot be read. Its shapes stay as they are."))
}

/// Left, right, top and bottom. PowerPoint keeps the text of a rounded or oval shape inside its curve before any margin.
fn margins(outline: &Outline, room: Frame) -> [f64; 4] {
    let frame = frame_of(outline);
    let (x, y) = match outline {
        Outline::Rounded { radius, .. } => (0.29289 * radius, 0.29289 * radius),
        Outline::Oval(_) => (0.14645 * frame.width, 0.14645 * frame.height),
        // It has no room for words, and no figure writes any there.
        Outline::Path { .. } => (0.0, 0.0),
    };
    [
        room.x - frame.x - x,
        frame.x + frame.width - x - (room.x + room.width),
        room.y - frame.y - y,
        frame.y + frame.height - y - (room.y + room.height),
    ]
    .map(|margin| margin.max(0.0))
}

fn figure_name(family: Family, row: &Row) -> &str {
    row.cells.get(family.name_column()).map_or("", |name| name.trim())
}

/// What a screen reader says about the group.
fn alt_text(figure: &Figure) -> String {
    let parts: Vec<&str> = figure.rows.iter().filter(|row| row.level == 0).map(|row| figure_name(figure.family, row)).collect();
    let count = parts.len();
    let names: Vec<String> = parts.into_iter().filter(|name| !name.is_empty()).map(|name| name.replace('\n', " ")).collect();
    let list = if names.is_empty() { String::new() } else { format!(": {}", names.join(", ")) };
    format!("{} with {count} parts{list}", figure.family.name())
}

/// Whether a description of the group is not the one that this list gave it.
fn is_by_user(description: &str, drawn_from: &Figure) -> bool {
    !description.trim().is_empty() && description != alt_text(drawn_from)
}

/// The figures among the shapes with these ids.
pub(crate) fn figures_of(shapes: &[ShapeSnapshot], ids: &[u32]) -> BTreeSet<u32> {
    shapes.iter().filter(|s| ids.contains(&s.shape_id) && tag(s, TAG_FIGURE).is_some()).map(|s| s.shape_id).collect()
}

/// Whether a diagram can be drawn in the style with this id.
pub(crate) fn is_here(style: &str) -> bool {
    style == THEME || make_of(style).is_some()
}

/// The rules of the style with this id, if it is here: one of ours, or one that the deck in front carries. Theme's Own
/// has some for each theme.
pub(crate) fn make_of(style: &str) -> Option<Make> {
    let ours = Make::ours().iter().find(|(id, _)| *id == style).map(|(_, make)| make.clone());
    ours.or_else(|| own_styles::of_deck(style))
}

/// PowerPoint stretches a gradient with the box of its shape. With this angle it runs at `angle` on the slide.
fn bent(angle: f64, width: f64, height: f64) -> f64 {
    let (sin, cos) = angle.to_radians().sin_cos();
    // A hair below 0 would come out as 360.
    (height * sin).atan2(width * cos).to_degrees().rem_euclid(360.0) % 360.0
}

fn frame(at: Place) -> Frame {
    Frame { x: at[0], y: at[1], width: at[2], height: at[3] }
}

impl Stored {
    fn look(&self) -> Result<Look, HostError> {
        let look = Look::from_id(&self.look);
        if look.is_known() {
            return Ok(look);
        }
        Err(hint("This diagram stays as it is: its theme is not on this Mac. Pick another theme for it in the Theme menu, then try again."))
    }

    /// On a slide of this color. `None` where it has no single one.
    fn colors(&self, slide_rgb: Option<u32>) -> Colors<'static> {
        let look = Look::from_id(&self.look);
        let ground = slide_rgb.unwrap_or(look.style().ground);
        Colors { style: look.style_on(ground), ground }
    }

    /// All its shapes, in its style.
    fn spots(&self, colors: Colors) -> Vec<Spot> {
        let area = frame(self.area);
        match self.style.as_deref() {
            Some(THEME) => self.figure.by_hand(area, colors, Hand::of(Look::from_id(&self.look).id())),
            style => self.figure.drawn(area, colors, style.and_then(make_of).as_ref()),
        }
    }

    /// The text of the tag.
    fn written(&mut self) -> Result<String, HostError> {
        self.v = if self.style.is_some() { VERSION } else { 1 };
        serde_json::to_string(self).map_err(|e| HostError::Internal(e.to_string()))
    }

    /// The look and the style to draw it in now. `None` when it has both, or when one of them is not here.
    fn restyled(&self, look: Option<Look>, style: Option<&str>) -> Option<(String, Option<String>)> {
        // Another file may have taken the place of the one it was drawn in.
        let may_differ = style.is_some_and(|id| own_styles::of_deck(id).is_some());
        let look = look.map_or(self.look.clone(), |look| look.id().into());
        let style = style.map_or(self.style.clone(), |id| (id != PLAIN).then(|| id.into()));
        let is_new = may_differ || (&look, &style) != (&self.look, &self.style);
        let can_draw = Look::from_id(&look).is_known() && style.as_deref().is_none_or(is_here);
        (is_new && can_draw).then_some((look, style))
    }

    /// True when its style is not here. From then on it is Plain.
    fn gives_up_style(&mut self) -> bool {
        self.style.take_if(|id| !is_here(id)).is_some()
    }

    /// Takes over what was typed on the slide and where the group was moved to.
    fn follow(&mut self, reading: &Reading, slide_rgb: Option<u32>) {
        self.area = mapped(self.area, self.at, reading.at);
        // No style changes a text or the name of what it stands on, so the plan is enough.
        let spots = self.figure.plan(frame(self.area), self.colors(slide_rgb));
        let live: BTreeMap<String, String> = reading.children.iter().map(|child| (child.name.clone(), child.text.clone())).collect();
        self.figure.adopt(&spots, &live);
    }
}

impl Session {
    fn state(&self, host: &MacPowerPointHost, selected: Option<usize>, notice: Option<&'static str>, error: Option<String>) -> FigureState {
        let figure = &self.stored.figure;
        let colors = self.stored.colors(host.slide_rgb(&self.slide));
        // As it was drawn. What was typed since then has moved nothing.
        let drawn = self.seen.as_ref().and_then(|seen| read_stored(&seen.tag).ok());
        let spots = drawn.as_ref().unwrap_or(&self.stored).spots(colors);
        let columns = figure.family.columns();
        let rows = figure.rows.iter().zip(figure.row_shapes(&spots)).enumerate().map(|(i, (row, shape))| {
            let mut cells = row.cells.clone();
            cells.resize(columns.len(), String::new());
            let (outline, texts) = self.seen.as_ref().map_or((None, Vec::new()), |seen| lies(i, shape, &spots, seen));
            RowState { level: row.level, rgb: shape.and_then(|shape| shape.fill), icon: row.icon.clone(), cells, outline, texts }
        });
        let choices = figure.choices(colors).into_iter().map(|choice| {
            let place = choice.place(figure.family);
            let has_pictures = self.wants_pictures && place == figure::Place::Looks && matches!(choice.control, Control::Pick { .. });
            let pictures = has_pictures.then(|| figure.pictures(&choice, frame(self.stored.area), colors));
            ChoiceState { choice, place, pictures }
        });
        let number = self.slide.get_u32("SlideIndex").map_or(String::new(), |n| format!(" on slide {n}"));
        FigureState {
            ok: error.is_none(),
            name: figure.family.name(),
            heading: format!("{}{number}", figure.family.name()),
            is_new: false,
            slide_id: self.slide_id,
            shape_id: self.shape_id,
            columns,
            levels: figure.family.levels(),
            rows: rows.collect(),
            selected,
            choices: choices.collect(),
            icons: None,
            can_undo: !self.history.is_empty(),
            notice,
            error,
        }
    }

    /// The group, by its id or else by its key: an undo in PowerPoint brings the old group back with its old id.
    fn find(&self, host: &MacPowerPointHost) -> Result<Option<ComDispatch>, HostError> {
        let is_ours = |shape: &ComDispatch| {
            let tag = host.tag_on(shape, TAG_FIGURE);
            tag.and_then(|tag| serde_json::from_str::<serde_json::Value>(&tag).ok()).is_some_and(|json| json["key"] == self.stored.key)
        };
        let shapes = host.slide_stack(&self.slide)?;
        if let Some((_, shape)) = shapes.iter().find(|(id, shape)| *id == self.shape_id && is_ours(shape)) {
            return Ok(Some(shape.clone()));
        }
        Ok(shapes.into_iter().map(|(_, shape)| shape).find(is_ours))
    }

    /// Carries out what the panel sent. Gives the row to select.
    fn act(&mut self, host: &MacPowerPointHost, action: &str, json: &str) -> Result<(Option<usize>, Option<&'static str>), HostError> {
        if !host.is_in_active_deck(&self.slide)? {
            return Err(hint("This diagram belongs to another presentation. Switch back to it first."));
        }
        let group = self.find(host)?.ok_or_else(|| hint(GONE))?;
        let reading = host.read_figure(&group)?;
        let mut now = read_stored(&reading.tag)?;
        // Undone in PowerPoint, or drawn by another panel: the history leads somewhere else.
        if now.figure != self.written {
            self.history.clear();
            self.written = now.figure.clone();
        }
        let is_by_hand = changed_by_hand(&now.drawn, now.at, &reading.children, reading.at);
        now.follow(&reading, host.slide_rgb(&self.slide));
        self.shape_id = group.get_u32("Id")?;
        self.stored = now.clone();
        self.seen = Some(reading);
        let notice = is_by_hand.then_some(BY_HAND);

        let mut selected = None;
        match action {
            "look" | "pictures" => return Ok((None, notice)),
            // Puts back what was changed by hand. The list stays, so there is nothing for the history.
            "redraw" => {}
            "undo" => match self.history.last() {
                Some(before) => now.figure = before.clone(),
                None => return Ok((None, notice)),
            },
            _ => {
                let edit: Edit = serde_json::from_str(json).map_err(|e| HostError::Internal(e.to_string()))?;
                selected = now.figure.apply(&edit).map_err(HostError::Hint)?;
                if now.figure == self.stored.figure {
                    return Ok((selected, notice));
                }
            }
        }
        now.look()?;
        let notice = now.gives_up_style().then_some(PLAIN_NOW);
        let slide = self.slide.clone();
        let mut drawn = None;
        let done = host.edit_step(|| {
            drawn = Some(host.replace_figure(&slide, Some(&group), &mut now, true)?);
            Ok(())
        });
        // The connectors are put right after the drawing, so the figure may be there although this step failed.
        let Some((group, reading)) = drawn else { return Err(done.err().unwrap_or_else(|| hint(GONE))) };
        if let Err(err) = done {
            write_log_line(&format!("event=figure_reroute_err err=\"{err}\""));
        }
        forget_looks();
        if action == "undo" {
            self.history.pop();
        } else if action != "redraw" {
            if self.history.len() >= MAX_HISTORY {
                let drop_count = self.history.len() + 1 - MAX_HISTORY;
                self.history.drain(..drop_count);
            }
            self.history.push(self.stored.figure.clone());
        }
        self.shape_id = group.get_u32("Id")?;
        self.written = now.figure.clone();
        self.stored = now;
        self.seen = Some(reading);
        Ok((selected, notice))
    }
}

/// Opens the panel's state for a figure. `shape_id` 0 is the selected one, `slide_id` 0 the slide in view.
/// `None` when there is nothing to show; the user has then read why.
pub(crate) fn open(host: &MacPowerPointHost, slide_id: u32, shape_id: u32) -> Option<FigureState> {
    let new = NEW_FIGURE.take();
    let opened = (|| {
        let slide = host.find_slide_by_id(slide_id)?;
        let ids = if shape_id == 0 { host.selected_shape_ids() } else { vec![shape_id] };
        let shapes = host.slide_stack(&slide)?;
        let mut ours = shapes.into_iter().filter(|(id, _)| ids.contains(id));
        let found = ours.find_map(|(id, shape)| Some((id, host.tag_on(&shape, TAG_FIGURE)?, shape)));
        let (shape_id, _, group) = found.ok_or_else(|| hint("Select a diagram first."))?;
        let reading = host.read_figure(&group)?;
        let mut stored = read_stored(&reading.tag)?;
        let is_by_hand = changed_by_hand(&stored.drawn, stored.at, &reading.children, reading.at);
        let written = stored.figure.clone();
        stored.follow(&reading, host.slide_rgb(&slide));
        let session = Session {
            slide_id: slide.get_u32("SlideID")?,
            slide,
            shape_id,
            stored,
            written,
            history: Vec::new(),
            seen: Some(reading),
            last_look: Instant::now(),
            wants_pictures: false,
        };
        let state = FigureState {
            is_new: new.is_some_and(|key| key == session.stored.key),
            icons: session.stored.figure.icons(),
            ..session.state(host, None, is_by_hand.then_some(BY_HAND), None)
        };
        ACTIVE_FIGURE.set(Some(session));
        Ok::<_, HostError>(state)
    })();
    opened.map_err(|err| crate::tell("figure", &err)).ok()
}

/// Carries out one action of the panel. `None` when no figure is open, or none is any more.
pub(crate) fn action(host: &MacPowerPointHost, json: &str) -> Option<FigureState> {
    let sent: serde_json::Value = serde_json::from_str(json).ok()?;
    let action = sent.get("action")?.as_str()?;
    if action == "close" {
        close();
        return None;
    }
    ACTIVE_FIGURE.with_borrow_mut(|session| {
        let session = session.as_mut()?;
        if action == "pictures" {
            session.wants_pictures = sent["on"] == true;
        }
        Some(match session.act(host, action, json) {
            Ok((selected, notice)) => session.state(host, selected, notice, None),
            Err(err) => {
                write_log_line(&format!("event=figure_action_err action={action} err=\"{err}\""));
                session.state(host, None, None, Some(crate::reason(&err)))
            }
        })
    })
}

/// True when the open figure changed on the slide without the panel. No call to PowerPoint while none is open.
pub(crate) fn follow(host: &MacPowerPointHost, slide_id: u32) -> bool {
    ACTIVE_FIGURE.with(|cell| {
        let Ok(mut session) = cell.try_borrow_mut() else { return false };
        let is_due = |s: &&mut Session| s.slide_id == slide_id && s.last_look.elapsed() > Duration::from_secs(1);
        let Some(session) = session.as_mut().filter(is_due) else { return false };
        session.last_look = Instant::now();
        if !host.is_in_active_deck(&session.slide).unwrap_or(false) {
            return false;
        }
        let Ok(group) = session.find(host) else { return false };
        let now = match group {
            Some(group) => match host.read_figure(&group) {
                Ok(reading) => Some(reading),
                Err(_) => return false,
            },
            None => None,
        };
        let is_changed = session.seen != now;
        session.seen = now;
        is_changed
    })
}

pub(crate) fn close() {
    ACTIVE_FIGURE.set(None);
}

impl MacPowerPointHost {
    /// Puts a new figure below the title and selects it. Gives its slide and shape, to open the panel.
    pub(crate) fn insert_figure(&self, family: Family) -> Result<(u32, u32), HostError> {
        let snap = self.selection_snapshot()?;
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let taken: Vec<RectPt> = snap.shapes.iter().map(|s| s.bounds_pt).collect();
        let below_title = RectPt { left: MARGIN, top: height * 140.0 / 540.0, width: width - 2.0 * MARGIN, height: height * 346.0 / 540.0 };
        let at = clear_of(below_title, &taken);
        let area = [at.left, at.top, at.width, at.height];
        let (mut stored, style) = self.new_figure(family.start(), area)?;
        let slide = self.active_slide()?;
        let mut id = 0;
        self.edit_step(|| {
            id = self.replace_figure(&slide, None, &mut stored, true)?.0.get_u32("Id")?;
            self.keep_style(&style)
        })?;
        forget_looks();
        NEW_FIGURE.set(Some(stored.key));
        Ok((snap.active_slide_id, id))
    }

    /// A figure that is not on a slide yet, in the look and style of the deck. Also gives that style.
    fn new_figure(&self, figure: Figure, area: Place) -> Result<(Stored, String), HostError> {
        let look = self.deck_look().id().into();
        let style = self.deck_style()?;
        let stored = Stored { v: VERSION, key: new_grid_name(), look, style: Some(style.clone()).filter(|id| is_here(id)), area, at: area, figure, drawn: BTreeMap::new() };
        Ok((stored, style))
    }

    /// A diagram in its place on a new slide. Nothing gets selected, see `insert_layout`.
    pub(crate) fn add_figure_at(&self, slide: &ComDispatch, figure: Figure, at: RectPt) -> Result<(), HostError> {
        let (mut stored, style) = self.new_figure(figure, [at.left, at.top, at.width, at.height])?;
        self.replace_figure(slide, None, &mut stored, false)?;
        self.keep_style(&style)
    }

    /// Whether a diagram of the deck has no style: it is from before there were any, or somebody wanted it so.
    pub(crate) fn has_plain_figure(&self) -> Result<bool, HostError> {
        for (_, slide) in self.slides()? {
            let tags = self.slide_stack(&slide)?.into_iter().filter_map(|(_, shape)| self.tag_on(&shape, TAG_FIGURE));
            if tags.filter_map(|tag| read_stored(&tag).ok()).any(|stored| stored.style.is_none()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Draws the figures of the deck in another look or style, or only these of the active slide. What is not given stays.
    /// Returns how many changed, and how many of those had changes made by hand.
    pub(crate) fn restyle_figures(&self, look: Option<Look>, style: Option<&str>, only: Option<&BTreeSet<u32>>) -> Result<(usize, usize), HostError> {
        let slides = match only {
            Some(ids) if ids.is_empty() => Vec::new(),
            Some(_) => vec![self.active_slide()?],
            None => self.slides()?.into_iter().map(|(_, slide)| slide).collect(),
        };
        let (mut changed, mut by_hand) = (0, 0);
        for slide in slides {
            for (id, group) in self.slide_stack(&slide)? {
                if only.is_some_and(|ids| !ids.contains(&id)) || self.tag_on(&group, TAG_FIGURE).is_none() {
                    continue;
                }
                let reading = self.read_figure(&group)?;
                // One of a newer version stays as it is.
                let Ok(mut stored) = read_stored(&reading.tag) else { continue };
                let Some(wanted) = stored.restyled(look, style) else { continue };
                by_hand += usize::from(changed_by_hand(&stored.drawn, stored.at, &reading.children, reading.at));
                stored.follow(&reading, self.slide_rgb(&slide));
                (stored.look, stored.style) = wanted;
                self.replace_figure(&slide, Some(&group), &mut stored, only.is_some())?;
                changed += 1;
            }
        }
        Ok((changed, by_hand))
    }

    /// Draws the figure in the layer of the old group and deletes that one. On a failure the old one stays.
    fn replace_figure(
        &self,
        slide: &ComDispatch,
        old: Option<&ComDispatch>,
        stored: &mut Stored,
        select: bool,
    ) -> Result<(ComDispatch, Reading), HostError> {
        let (group, reading) = self.draw_figure(slide, stored)?;
        let placed = old.map_or(Ok(()), |old| {
            if let Some(text) = self.description_by_user(old) {
                group.put_prop("AlternativeText", ComVariant::from_str(&text, self.app.ops()))?;
            }
            let (old_id, new_id) = (old.get_u32("Id")?, group.get_u32("Id")?);
            let stack = self.slide_stack(slide)?;
            for (_, shape) in stack.iter().skip_while(|(id, _)| *id != old_id).skip(1).filter(|(id, _)| *id != new_id) {
                shape.call_method("ZOrder", &[ComVariant::from_i32(MSO_BRING_TO_FRONT, self.app.ops())])?;
            }
            old.call_method("Delete", &[]).map(drop)
        });
        if let Err(err) = placed {
            let _ = group.call_method("Delete", &[]);
            return Err(err);
        }
        // Not on a slide that is out of view, where nothing can be selected.
        if select && self.active_slide_id() == slide.get_u32("SlideID").ok() {
            let _ = group.call_method("Select", &[]);
        }
        Ok((group, reading))
    }

    /// What somebody wrote for screen readers in place of our words.
    fn description_by_user(&self, group: &ComDispatch) -> Option<String> {
        let drawn_from = read_stored(&self.tag_on(group, TAG_FIGURE)?).ok()?.figure;
        group.get_string("AlternativeText").ok().filter(|text| is_by_user(text, &drawn_from))
    }

    /// The shapes of the figure as one group with its tag. Nothing stays behind when it fails.
    fn draw_figure(&self, slide: &ComDispatch, stored: &mut Stored) -> Result<(ComDispatch, Reading), HostError> {
        let ops = self.app.ops();
        let colors = stored.colors(self.slide_rgb(slide));
        let spots = stored.spots(colors);
        if spots.len() < 2 {
            return Err(HostError::Internal("a diagram of less than two shapes".into()));
        }
        let shapes = slide.get_dispatch("Shapes")?;
        // Unique on the slide while they are grouped: the old group has the same names.
        let end = format!(" ~{}", new_grid_name());
        let mut made: Vec<ComDispatch> = Vec::new();
        let mut refused = None;
        let group = (|| {
            let mut names = Vec::new();
            for spot in &spots {
                made.push(add_outline(&shapes, &spot.outline)?);
                let Some(shape) = made.last() else { continue };
                let name = format!("{}{end}", spot.name);
                shape.put_prop("Name", ComVariant::from_str(&name, ops))?;
                names.push(name);
                self.dress(shape, spot, colors, &mut refused)?;
            }
            let names = ComVariant::from_str_array(&names, ops).ok_or_else(|| HostError::Internal("no list of names".into()))?;
            let range = dispatch(shapes.call_get_with_args("Range", &[names])?, "Shapes.Range")?;
            dispatch(range.call_method("Group", &[])?, "ShapeRange.Group")
        })();
        let group = match group {
            Ok(group) => group,
            Err(err) => {
                made.iter().for_each(|shape| drop(shape.call_method("Delete", &[])));
                return Err(err);
            }
        };
        if let Some(err) = refused {
            write_log_line(&format!("event=figure_made_plainer family={:?} err=\"{err}\"", stored.figure.family));
        }
        let reading = (|| {
            for item in self.items(&group.get_dispatch("GroupItems")?)? {
                let name = item.get_string("Name")?;
                if let Some(name) = name.strip_suffix(&end) {
                    item.put_prop("Name", ComVariant::from_str(name, ops))?;
                }
            }
            group.put_prop("Name", ComVariant::from_str(stored.figure.family.name(), ops))?;
            group.put_prop("AlternativeText", ComVariant::from_str(&alt_text(&stored.figure), ops))?;
            let (at, children) = self.read_group(&group)?;
            // As PowerPoint has them, so that only what somebody does later counts as changed by hand.
            let round = |v: f64| (v * 100.0).round() / 100.0;
            stored.at = at.map(round);
            let drawn = |c: &Child| (c.name.clone(), (round(c.at[0]), round(c.at[1]), round(c.at[2]), round(c.at[3]), c.fill));
            stored.drawn = children.iter().map(drawn).collect();
            let tag = stored.written()?;
            self.set_tag(&group, TAG_FIGURE, &tag)?;
            Ok::<_, HostError>(Reading { tag, at, children, is_upright: true })
        })();
        match reading {
            Ok(reading) => Ok((group, reading)),
            Err(err) => {
                let _ = group.call_method("Delete", &[]);
                Err(err)
            }
        }
    }

    /// Fill, line, turn and text of a shape just made.
    fn dress(&self, shape: &ComDispatch, spot: &Spot, colors: Colors, refused: &mut Option<HostError>) -> Result<(), HostError> {
        let ops = self.app.ops();
        let int = |v: i32| ComVariant::from_i32(v, ops);
        let number = |v: f64| ComVariant::from_f32(v as f32, ops);
        shape.get_dispatch("Shadow")?.put_prop("Visible", int(0))?;
        fill_in(&shape.get_dispatch("Fill")?, spot, refused)?;
        let line = shape.get_dispatch("Line")?;
        line.put_prop("Visible", int(if spot.line.is_some() { -1 } else { 0 }))?;
        if let Some(wanted) = spot.line {
            set_color(&line, "ForeColor", wanted.rgb)?;
            line.put_prop("Weight", number(wanted.weight_pt))?;
            if wanted.clear > 0.0 {
                line.put_prop("Transparency", number(wanted.clear))?;
            }
            if wanted.is_dashed {
                line.put_prop("DashStyle", int(MSO_LINE_DASH))?;
            }
            for (name, end) in ["BeginArrowheadStyle", "EndArrowheadStyle"].into_iter().zip(wanted.ends) {
                match end {
                    End::Plain => {}
                    End::Arrow => line.put_prop(name, int(MSO_ARROWHEAD_TRIANGLE))?,
                    End::Dot => line.put_prop(name, int(MSO_ARROWHEAD_OVAL))?,
                }
            }
        }
        if let Some(text) = &spot.text {
            self.write_text(shape, text, margins(&spot.outline, text.room), colors)?;
        }
        if spot.turn != 0.0 {
            shape.put_prop("Rotation", number(spot.turn))?;
        }
        Ok(())
    }

    fn write_text(&self, shape: &ComDispatch, text: &Text, margins: [f64; 4], colors: Colors) -> Result<(), HostError> {
        let ops = self.app.ops();
        let int = |v: i32| ComVariant::from_i32(v, ops);
        let number = |v: f64| ComVariant::from_f32(v as f32, ops);
        let frame = shape.get_dispatch("TextFrame")?;
        shape.get_dispatch("TextFrame2")?.put_prop("AutoSize", int(0))?;
        frame.put_prop("WordWrap", int(-1))?;
        for (name, margin) in ["MarginLeft", "MarginRight", "MarginTop", "MarginBottom"].into_iter().zip(margins) {
            frame.put_prop(name, number(margin))?;
        }
        let anchor = match text.stand {
            Stand::Top => 1,
            Stand::Middle => 3,
            Stand::Bottom => 4,
        };
        frame.put_prop("VerticalAnchor", int(anchor))?;
        let lines: Vec<&str> = text.paragraphs.iter().map(|p| p.text.as_str()).collect();
        self.set_shape_text(shape, &lines.join("\r"))?;
        let align = match text.side {
            Side::Left => 1,
            Side::Middle => 2,
            Side::Right => 3,
        };
        let range = shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
        range.get_dispatch("ParagraphFormat")?.put_prop("Alignment", int(align))?;
        let style = colors.style;
        let format = |of: &ComDispatch, size_pt: f64, rgb: u32, is_strong: bool| {
            let font = of.get_dispatch("Font")?;
            let name = if is_strong { &style.font_strong } else { &style.font };
            font.put_prop("Name", ComVariant::from_str(name, ops))?;
            font.put_prop("Size", number(size_pt))?;
            // A theme without a strong cut of its font gets bold.
            font.put_prop("Bold", int(-i32::from(is_strong && style.font_strong == style.font)))?;
            font.get_dispatch("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))
        };
        // All of it at once, which also holds for a text that is still empty; then only the paragraphs that differ.
        let Some(first) = text.paragraphs.first() else { return Ok(()) };
        format(&range, first.size_pt, first.rgb, first.is_strong)?;
        for (i, p) in text.paragraphs.iter().enumerate().skip(1) {
            if p.text.is_empty() || (p.size_pt, p.rgb, p.is_strong) == (first.size_pt, first.rgb, first.is_strong) {
                continue;
            }
            let paragraph = dispatch(range.call_get_with_args("Paragraphs", &[int(i as i32 + 1), int(1)])?, "Paragraphs")?;
            format(&paragraph, p.size_pt, p.rgb, p.is_strong)?;
        }
        Ok(())
    }

    fn read_figure(&self, group: &ComDispatch) -> Result<Reading, HostError> {
        let tag = self.tag_on(group, TAG_FIGURE).ok_or_else(|| hint(GONE))?;
        let (at, children) = self.read_group(group)?;
        let is_flipped = |name: &str| group.get_i32(name).map_or(true, |flip| flip != 0);
        let is_upright = group.get_f64("Rotation").is_ok_and(|turn| turn == 0.0) && !is_flipped("HorizontalFlip") && !is_flipped("VerticalFlip");
        Ok(Reading { tag, at, children, is_upright })
    }

    fn read_group(&self, group: &ComDispatch) -> Result<(Place, Vec<Child>), HostError> {
        let child = |item: ComDispatch| {
            // A shape that somebody added by hand may hold no text at all.
            let text = item.get_dispatch("TextFrame").and_then(|f| f.get_dispatch("TextRange")?.get_string("Text")).unwrap_or_default();
            Ok::<_, HostError>(Child { name: item.get_string("Name")?, text, at: place(&item)?, fill: item.get_dispatch("Fill").ok().and_then(|fill| fill_of(&fill)) })
        };
        let children = self.items(&group.get_dispatch("GroupItems")?)?.into_iter().map(child).collect::<Result<_, _>>()?;
        Ok((place(group)?, children))
    }
}

/// Left, top, width and height.
fn place(shape: &ComDispatch) -> Result<Place, HostError> {
    Ok([shape.get_f64("Left")?, shape.get_f64("Top")?, shape.get_f64("Width")?, shape.get_f64("Height")?])
}

/// Fills a shape just made. A gradient that PowerPoint refuses becomes the color behind the words, and `refused` says why.
fn fill_in(fill: &ComDispatch, spot: &Spot, refused: &mut Option<HostError>) -> Result<(), HostError> {
    let ops = fill.ops();
    let clear = |share: f64| fill.put_prop("Transparency", ComVariant::from_f32(share as f32, ops));
    fill.put_prop("Visible", ComVariant::from_i32(if spot.fill.is_some() { -1 } else { 0 }, ops))?;
    let Some(rgb) = spot.fill else { return Ok(()) };
    let Some(Gradient { angle, stops }) = &spot.gradient else { return set_color(fill, "ForeColor", rgb) };
    let done = match stops[..] {
        [stop] => set_color(fill, "ForeColor", stop.rgb).and_then(|_| clear(stop.transparency)),
        _ => {
            let at = frame_of(&spot.outline);
            shade(fill, bent(*angle, at.width, at.height), stops)
        }
    };
    if kept(done, refused).is_none() {
        fill.call_method("Solid", &[])?;
        set_color(fill, "ForeColor", rgb)?;
        // This may be what was refused.
        kept(clear(0.0), refused);
    }
    Ok(())
}

/// The color of a fill, or `GRADIENT`. `None` without a fill, or when PowerPoint does not say.
fn fill_of(fill: &ComDispatch) -> Option<u32> {
    if fill.get_i32("Visible").ok()? == 0 {
        return None;
    }
    if fill.get_i32("Type").ok()? == MSO_FILL_GRADIENT {
        return Some(GRADIENT);
    }
    fill.get_dispatch("ForeColor").ok()?.get_u32("RGB").ok().map(ole_color_to_rgb)
}

fn add_outline(shapes: &ComDispatch, outline: &Outline) -> Result<ComDispatch, HostError> {
    let ops = shapes.ops();
    let (kind, f, radius) = match outline {
        Outline::Path { steps, is_closed } => return art::free_shape(shapes, steps, *is_closed, 1.0),
        Outline::Rounded { frame, radius } if *radius > 0.0 => (MSO_SHAPE_ROUNDED, frame, Some(*radius)),
        Outline::Rounded { frame, .. } => (MSO_SHAPE_RECTANGLE, frame, None),
        Outline::Oval(frame) => (MSO_SHAPE_OVAL, frame, None),
    };
    let sides = [f.x, f.y, f.width, f.height].map(|v| ComVariant::from_f32(v as f32, ops));
    let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(kind, ops)).chain(sides).collect();
    let shape = dispatch(shapes.call_method("AddShape", &args)?, "Shapes.AddShape")?;
    if let Some(radius) = radius {
        let share = (radius / f.width.min(f.height).max(1.0)).min(0.5);
        shape.get_dispatch("Adjustments")?.put_item(1, ComVariant::from_f32(share as f32, ops))?;
    }
    Ok(shape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use cc_charts::pattern::Stop;
    use serde_json::json;

    const AT: Place = [100.0, 100.0, 200.0, 100.0];
    /// Word for word from the version before the styles.
    const BEFORE: &str = r#"{"v":1,"key":"g1","look":"house","area":[100.0,100.0,200.0,100.0],"at":[100.0,100.0,200.0,100.0],"figure":{"family":"wheel","rows":[{"cells":["Win",""]}]},"drawn":{"Part 1":[100.0,100.0,80.0,40.0,1193046],"Part 1 text":[220.0,150.0,80.0,50.0,null]}}"#;

    fn drawn() -> BTreeMap<String, Drawn> {
        let text = (220.0, 150.0, 80.0, 50.0, None);
        [("Part 1".to_string(), (100.0, 100.0, 80.0, 40.0, Some(0x123456))), ("Part 1 text".to_string(), text)].into()
    }

    fn children() -> Vec<Child> {
        drawn().into_iter().map(|(name, (x, y, w, h, fill))| Child { name, text: "Win".into(), at: [x, y, w, h], fill }).collect()
    }

    fn figure(names: &[&str]) -> Figure {
        let row = |name: &&str| Row { cells: vec![name.to_string(), String::new()], ..Row::default() };
        Figure { family: Family::Wheel, rows: names.iter().map(row).collect(), choices: BTreeMap::new(), words: BTreeMap::new() }
    }

    fn stored() -> Stored {
        Stored { v: 1, key: "g1".into(), look: Look::HOUSE.id().into(), style: None, area: AT, at: AT, figure: figure(&["Win"]), drawn: drawn() }
    }

    fn in_style(style: &str) -> Stored {
        Stored { style: Some(style.into()), ..stored() }
    }

    #[test]
    fn a_moved_and_resized_group_takes_its_area_along() {
        assert_eq!(mapped([90.0, 80.0, 220.0, 140.0], AT, AT), [90.0, 80.0, 220.0, 140.0]);
        assert_eq!(mapped([90.0, 80.0, 220.0, 140.0], AT, [300.0, 50.0, 400.0, 50.0]), [280.0, 40.0, 440.0, 70.0]);
        assert_eq!(mapped(AT, [100.0, 100.0, 0.0, 0.0], [110.0, 100.0, 0.0, 0.0]), [110.0, 100.0, 200.0, 100.0], "nothing to divide by");
    }

    #[test]
    fn a_group_that_only_moved_or_was_resized_is_not_changed_by_hand() {
        assert!(!changed_by_hand(&drawn(), AT, &children(), AT));
        let now = [300.0, 50.0, 400.0, 50.0];
        let moved: Vec<Child> = children().into_iter().map(|c| Child { at: mapped(c.at, AT, now), ..c }).collect();
        assert!(!changed_by_hand(&drawn(), AT, &moved, now));
    }

    #[test]
    fn a_typed_text_is_no_change_by_hand() {
        let mut typed = children();
        typed[0].text = "Win more".into();
        assert!(!changed_by_hand(&drawn(), AT, &typed, AT));
    }

    #[test]
    fn a_shape_that_is_missing_extra_moved_or_filled_otherwise_is() {
        let is_changed = |change: fn(&mut Vec<Child>)| {
            let mut now = children();
            change(&mut now);
            changed_by_hand(&drawn(), AT, &now, AT)
        };
        assert!(is_changed(|c| drop(c.pop())), "missing");
        assert!(is_changed(|c| c.push(c[0].clone())), "extra");
        assert!(is_changed(|c| c[1].name = "Star".into()), "another one in its place");
        assert!(is_changed(|c| c[0].at[0] += 1.5), "moved");
        assert!(!is_changed(|c| c[0].at[0] += 0.8), "PowerPoint rounds");
        assert!(is_changed(|c| c[0].fill = Some(0)), "filled otherwise");
        assert!(is_changed(|c| c[0].fill = None), "fill taken away");
    }

    #[test]
    fn a_gradient_is_no_color_and_not_nothing() {
        let mut then = drawn();
        then.get_mut("Part 1").unwrap().4 = Some(GRADIENT);
        let is_changed = |fill: Option<u32>| {
            let mut now = children();
            now[0].fill = fill;
            changed_by_hand(&then, AT, &now, AT)
        };
        assert!(!is_changed(Some(GRADIENT)));
        assert!(is_changed(Some(0x123456)), "a solid color in its place");
        assert!(is_changed(None), "taken away");
    }

    #[test]
    fn a_fill_is_read_by_its_kind() {
        let read = |numbers: &'static [(&'static str, i32)]| with_fake(None, numbers, fill_of).1;
        assert_eq!(read(&[("Visible", -1), ("Type", 1), ("RGB", 0x563412)]), Some(0x123456));
        assert_eq!(read(&[("Visible", 0), ("Type", 1), ("RGB", 0x563412)]), None);
        assert_eq!(read(&[("Visible", -1), ("Type", 3), ("RGB", 0x563412)]), Some(GRADIENT), "whatever its color reads as");
        assert_eq!(read(&[("Visible", -1), ("Type", 3)]), Some(GRADIENT), "also when it has none");
        assert_eq!(read(&[("Visible", -1), ("Type", 1)]), None, "no color to be had");
        assert_eq!(read(&[("Visible", -1)]), None);
    }

    #[test]
    fn a_figure_from_before_the_styles_is_plain() {
        assert_eq!(read_stored(BEFORE).unwrap(), stored());
    }

    #[test]
    fn only_a_figure_in_a_style_needs_the_new_version() {
        assert_eq!(stored().written().unwrap(), BEFORE, "the version before can go on with it");
        let tag = in_style("soft_light").written().unwrap();
        assert!(tag.starts_with(r#"{"v":2,"#) && tag.contains(r#""style":"soft_light""#), "{tag}");
        let mut again = read_stored(&tag).unwrap();
        assert_eq!(again, Stored { v: 2, ..in_style("soft_light") });
        again.style = None;
        assert_eq!(again.written().unwrap(), BEFORE);
    }

    #[test]
    fn a_tag_of_version_3_is_left_alone() {
        let why = crate::reason(&read_stored(&BEFORE.replace(r#""v":1"#, r#""v":3"#)).unwrap_err());
        assert!(why.contains("newer version"), "{why}");
    }

    #[test]
    fn the_same_look_in_another_style_is_drawn_again() {
        let to = |look: &str, style: Option<&str>| Some((look.to_string(), style.map(String::from)));
        let (house, slate) = (Some(Look::HOUSE), Some(Look::SLATE));
        assert_eq!(stored().restyled(house, Some("soft_light")), to("house", Some("soft_light")));
        assert_eq!(stored().restyled(None, Some("soft_light")), to("house", Some("soft_light")));
        assert_eq!(in_style("soft_light").restyled(None, Some("plain")), to("house", None));
        assert_eq!(in_style("soft_light").restyled(slate, None), to("slate", Some("soft_light")), "a theme keeps the style");
        for (now, look, style) in [(stored(), house, None), (stored(), None, Some("plain")), (in_style("soft_light"), house, Some("soft_light")), (stored(), None, None)] {
            assert_eq!(now.restyled(look, style), None, "{look:?} and {style:?} are there already");
        }
    }

    #[test]
    fn what_is_not_here_stays_as_it_is() {
        assert_eq!(in_style("own:Acme").restyled(Some(Look::SLATE), None), None);
        assert_eq!(stored().restyled(None, Some("own:Acme")), None);
        let gone = Stored { look: "gone_00000000".into(), ..stored() };
        assert_eq!(gone.restyled(None, Some("soft_light")), None);
        assert_eq!(gone.restyled(Some(Look::SLATE), None), Some(("slate".into(), None)), "the way out of a theme that is not here");
        assert!(in_style("own:Acme").restyled(None, Some("soft_light")).is_some(), "the way out of a style that is not here");
        let mut now = in_style("own:Acme");
        assert!(now.gives_up_style() && now.style.is_none(), "with a change it becomes plain");
        let mut now = in_style("soft_light");
        assert!(!now.gives_up_style() && now.style.is_some());
        assert!(!stored().gives_up_style());
    }

    #[test]
    fn a_style_of_the_deck_is_drawn_and_drawn_again_when_it_is_chosen_again() {
        crate::own_styles::tests::open_deck(&["Acme"]);
        let acme = Some(("house".to_string(), Some("own:Acme".to_string())));
        assert_eq!(stored().restyled(None, Some("own:Acme")), acme);
        assert_eq!(in_style("own:Acme").restyled(None, Some("own:Acme")), acme, "its file may be another one now");
        assert_eq!(in_style("own:Acme").restyled(Some(Look::HOUSE), None), None, "nobody chose a style");
        assert!(!in_style("own:Acme").gives_up_style());
    }

    #[test]
    fn a_diagram_in_themes_own_gets_the_hand_of_its_theme() {
        let area = [60.0, 140.0, 840.0, 340.0];
        let now = Stored { area, at: area, figure: Family::Cards.start(), ..in_style(THEME) };
        let shapes = |stored: &Stored| stored.spots(stored.colors(None));
        assert_eq!(now.restyled(Some(Look::SLATE), None), Some(("slate".into(), Some(THEME.into()))));
        assert!(now.clone().style.is_some() && !now.clone().gives_up_style());
        let plain = Stored { style: None, ..now.clone() };
        let light = |stored: &Stored| shapes(stored).into_iter().filter(|s| s.name.ends_with(" light")).map(|s| s.outline).collect::<Vec<_>>();
        let slate = Stored { look: "slate".into(), ..now.clone() };
        assert!(light(&plain).is_empty() && !light(&now).is_empty() && !light(&slate).is_empty());
        assert_ne!(light(&now), light(&slate), "dots in one, threads in the other");
    }

    #[test]
    fn the_squares_in_the_panel_have_the_colors_on_the_slide() {
        let crimson = Look::ALL.iter().find(|look| look.id() == "crimson").unwrap();
        let area = [60.0, 140.0, 840.0, 340.0];
        let of = |style: Option<&str>| {
            let now = Stored { look: crimson.id().into(), area, at: area, figure: Family::Wheel.start(), style: style.map(String::from), ..stored() };
            now.figure.row_shapes(&now.spots(now.colors(None))).into_iter().map(|shape| shape?.fill).collect::<Vec<_>>()
        };
        let (plain, own) = (of(None), of(Some(THEME)));
        assert_eq!(plain.len(), own.len());
        assert!(own.iter().all(Option::is_some) && plain != own, "its second group is another color there");
    }

    #[test]
    fn a_diagram_has_light_words_on_a_dark_slide() {
        let on = |look: Look, slide: Option<u32>| Stored { look: look.id().into(), ..stored() }.colors(slide);
        let dark = on(Look::HOUSE, Some(0x12263F));
        assert_eq!((dark.ground, dark.style.ink), (0x12263F, Look::HOUSE.style().ground), "right on the slide");
        let pale = on(Look::SLATE, Some(0xFFFFFF));
        assert_eq!((pale.ground, pale.style.ink), (0xFFFFFF, Look::SLATE.style().ground));
        // A photo or a gradient tells no color.
        assert_eq!((on(Look::HOUSE, None).ground, on(Look::HOUSE, None).style), (Look::HOUSE.style().ground, Look::HOUSE.style()));
    }

    #[test]
    fn a_style_is_for_the_selected_diagrams_only() {
        let shape = |id: u32, tag: &str| -> ShapeSnapshot {
            let at = json!({ "left": 0.0, "top": 0.0, "width": 9.0, "height": 9.0 });
            serde_json::from_value(json!({ "shape_id": id, "name": "", "bounds_pt": at, "z_order": 1, "has_text": false, "tags": [[tag, "{}"]] })).unwrap()
        };
        let shapes = [shape(1, TAG_FIGURE), shape(2, TAG_FIGURE), shape(3, "CC_PART")];
        assert_eq!(figures_of(&shapes, &[2, 3]), [2].into());
        assert!(figures_of(&shapes, &[3]).is_empty() && figures_of(&shapes, &[]).is_empty(), "then it is for the deck");
    }

    #[test]
    fn a_description_by_the_user_stays() {
        let list = figure(&["Find", "Win"]);
        assert!(is_by_user("How we win a client", &list));
        assert!(!is_by_user(&alt_text(&list), &list) && !is_by_user("", &list) && !is_by_user(" ", &list));
    }

    #[test]
    fn an_angle_bends_with_the_box() {
        for (angle, width, height, wanted) in [(45.0, 200.0, 100.0, 26.57), (90.0, 200.0, 100.0, 90.0), (0.0, 200.0, 100.0, 0.0), (225.0, 200.0, 100.0, 206.57), (315.0, 100.0, 100.0, 315.0)] {
            let bent = bent(angle, width, height);
            assert!((bent - wanted).abs() < 0.005, "{angle} in {width} by {height}: {bent}");
        }
        assert!(bent(360.0 - 1e-13, 200.0, 100.0) < 360.0);
    }

    #[test]
    fn a_refused_gradient_leaves_a_solid_fill() {
        let style = Look::HOUSE.style();
        let colors = Colors { style, ground: style.ground };
        let plan = Family::Wheel.start().plan(frame([100.0, 100.0, 600.0, 300.0]), colors);
        let stop = |at: f64, rgb: u32| Stop { at, rgb, transparency: 0.25 };
        let outline = Outline::Rounded { frame: frame([0.0, 0.0, 200.0, 100.0]), radius: 0.0 };
        let spot = |stops: Vec<Stop>| Spot { outline: outline.clone(), fill: Some(0x123456), gradient: Some(Gradient { angle: 45.0, stops }), ..plan[0].clone() };
        let made = |spot: &Spot, refuses| {
            let mut refused = None;
            let (calls, done) = with_fake(refuses, &[], |fill| fill_in(fill, spot, &mut refused));
            (calls, done, refused.map(|err| err.to_string()))
        };
        let several = spot(vec![stop(0.0, 0x111111), stop(0.5, 0x222222), stop(1.0, 0x333333)]);
        for spot in [several.clone(), spot(vec![stop(0.0, 0x111111)])] {
            let (calls, done, refused) = made(&spot, None);
            assert!(done.is_ok() && refused.is_none() && calls.iter().all(|call| call.0 != "Solid"));
            for what in ["TwoColorGradient", "GradientAngle", "GradientStops", "Item", "Color", "Insert", "Transparency"] {
                for from in 0..calls.iter().filter(|call| call.0.trim_end_matches('=') == what).count() {
                    let (calls, done, refused) = made(&spot, Some((what, from)));
                    assert!(done.is_ok(), "the figure is drawn all the same");
                    assert!(refused.is_some_and(|err| err.contains(what)), "one line for the log");
                    let solid = calls.iter().position(|call| call.0 == "Solid").expect(what);
                    let puts: Vec<_> = calls[solid..].iter().filter(|call| call.0.ends_with('=')).cloned().collect();
                    assert_eq!(puts, [("RGB=".to_string(), vec![f64::from(0x563412)]), ("Transparency=".to_string(), vec![0.0])], "{what} from {from}");
                }
            }
        }
        let angle = made(&several, None).0.into_iter().find(|call| call.0 == "GradientAngle=").unwrap().1[0];
        assert!((angle - 26.565).abs() < 0.001, "bent with the box: {angle}");
        let calls = made(&Spot { gradient: None, ..several }, None).0;
        assert_eq!(calls.iter().map(|call| call.0.as_str()).collect::<Vec<_>>(), ["Visible=", "ForeColor", "RGB="], "Plain as ever");
    }

    #[test]
    fn a_tag_of_a_newer_version_or_a_broken_one_is_told_in_plain_words() {
        let why = |tag: &str| crate::reason(&read_stored(tag).unwrap_err());
        assert!(why(r#"{"v":3,"something":"new"}"#).contains("newer version"));
        assert!(why("{").contains("cannot be read"));
        assert!(why(r#"{"v":1}"#).contains("cannot be read"));
    }

    #[test]
    fn a_text_stands_in_its_room_whatever_the_shape_around_it() {
        let frame = Frame { x: 0.0, y: 0.0, width: 100.0, height: 60.0 };
        let room = Frame { x: 20.0, y: 10.0, width: 60.0, height: 40.0 };
        assert_eq!(margins(&Outline::Rounded { frame, radius: 0.0 }, room), [20.0, 20.0, 10.0, 10.0]);
        let oval = margins(&Outline::Oval(frame), room);
        assert!((oval[0] - 5.355).abs() < 0.001 && (oval[2] - 1.213).abs() < 0.001, "{oval:?}");
        assert_eq!(margins(&Outline::Oval(frame), frame), [0.0; 4], "never less than none");
    }

    #[test]
    fn the_group_reads_as_its_list() {
        assert_eq!(alt_text(&figure(&["Find", "Win\nmore", ""])), "Wheel with 3 parts: Find, Win more");
        assert_eq!(alt_text(&figure(&["", ""])), "Wheel with 2 parts");
        assert!(alt_text(&Family::Route.start()).starts_with("Route with 6 parts: Kick-off, Diagnosis"));
    }

    const AREA: Place = [60.0, 140.0, 840.0, 340.0];

    fn choose(figure: &mut Figure, id: &str, value: i32) {
        figure.apply(&Edit::Choose { id: id.into(), value }).unwrap();
    }

    /// The figure on a slide, as `draw_figure` leaves it.
    fn on_slide(figure: Figure, style: Option<&str>) -> (Stored, Reading) {
        let mut stored = Stored { area: AREA, at: AREA, figure, style: style.map(String::from), ..stored() };
        let child = |spot: Spot| {
            let Frame { x, y, width, height } = frame_of(&spot.outline);
            let text = spot.text.map_or(String::new(), |text| text.paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\r"));
            Child { name: spot.name, text, at: [x, y, width, height], fill: spot.gradient.map_or(spot.fill, |_| Some(GRADIENT)) }
        };
        let children: Vec<Child> = stored.spots(stored.colors(None)).into_iter().map(child).collect();
        stored.drawn = children.iter().map(|c| (c.name.clone(), (c.at[0], c.at[1], c.at[2], c.at[3], c.fill))).collect();
        let tag = stored.written().unwrap();
        (stored, Reading { tag, at: AREA, children, is_upright: true })
    }

    /// What the panel gets for a figure that somebody may have changed on the slide since it was drawn.
    fn state_of((mut stored, reading): (Stored, Reading), wants_pictures: bool) -> FigureState {
        with_fake(None, &[("SlideIndex", 4)], |slide| {
            stored.follow(&reading, None);
            let written = stored.figure.clone();
            let session = Session { slide: slide.clone(), slide_id: 7, shape_id: 5, stored, written, history: Vec::new(), seen: Some(reading), last_look: Instant::now(), wants_pictures };
            session.state(&fake_host(slide), None, None, None)
        })
        .1
    }

    /// The box around an outline.
    fn around(outline: &[[f64; 6]]) -> Place {
        let path = Outline::Path { steps: outline.iter().map(|s| [(s[0], s[1]), (s[2], s[3]), (s[4], s[5])]).collect(), is_closed: true };
        let Frame { x, y, width, height } = frame_of(&path);
        [x, y, width, height]
    }

    fn is_near(a: Place, b: Place) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.25)
    }

    #[test]
    fn a_row_says_where_it_lies() {
        let moved_to = [300.0, 50.0, 420.0, 510.0];
        for family in Family::ALL {
            for style in [None, Some(THEME), Some("soft_light")] {
                let (stored, drawn) = on_slide(family.start(), style);
                let mut moved = drawn.clone();
                moved.at = moved_to;
                moved.children.iter_mut().for_each(|child| child.at = mapped(child.at, AREA, moved_to));
                // A longer name would make the figure plan itself anew. On the slide nothing moves.
                let named = moved.children.iter_mut().find(|child| child.name == "Part 1 name");
                named.into_iter().for_each(|child| child.text += " and everything else that belongs to it");
                let spots = stored.spots(stored.colors(None));
                let shapes = stored.figure.row_shapes(&spots);
                for reading in [drawn, moved] {
                    let state = state_of((stored.clone(), reading.clone()), false);
                    let at = |name: &str| reading.children.iter().find(|child| child.name == name).unwrap().at;
                    for (row, shape) in state.rows.iter().zip(&shapes) {
                        assert_eq!(row.outline.is_some(), shape.is_some());
                        let (Some(outline), Some(shape)) = (&row.outline, shape) else { continue };
                        assert!(is_near(around(outline), at(&shape.name)), "{family:?} {style:?} {}: {:?}", shape.name, around(outline));
                        assert_eq!(row.rgb, shape.fill);
                        assert!(outline.iter().flatten().all(|v| (v * 10.0 - (v * 10.0).round()).abs() < 1e-6), "one digit is enough");
                    }
                    // Words are where a row can be clicked too, unless they stand on its shape.
                    for (i, row) in state.rows.iter().enumerate() {
                        let words = spots.iter().filter(|spot| spot.row == Some(i) && spot.text.is_some()).count();
                        assert!(row.texts.len() <= words && (row.outline.is_some() || row.texts.len() == words), "{family:?} {i}");
                        for text in &row.texts {
                            assert!(reading.children.iter().any(|c| (0..2).all(|i| c.at[i] - 0.1 <= text[i] && text[i] + text[i + 2] <= c.at[i] + c.at[i + 2] + 0.1)));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn words_beside_a_part_are_told_and_words_on_it_are_not() {
        let texts = |value: i32| {
            let mut wheel = Family::Wheel.start();
            choose(&mut wheel, "texts", value);
            state_of(on_slide(wheel, None), false).rows.iter().filter(|row| row.level == 0).map(|row| row.texts.len()).collect::<Vec<_>>()
        };
        assert_eq!(texts(0), [0; 6], "Inside");
        assert_eq!(texts(1), [1; 6], "Beside");
        assert_eq!(texts(2), [1; 6], "Both");
    }

    #[test]
    fn a_pulled_piece_lies_where_it_is_drawn_and_not_at_its_hole() {
        let mut jigsaw = Family::Jigsaw.start();
        choose(&mut jigsaw, "pulled", 2);
        let (stored, reading) = on_slide(jigsaw, None);
        let at = |name: &str| reading.children.iter().find(|child| child.name == name).unwrap().at;
        let state = state_of((stored, reading.clone()), false);
        let lies = around(state.rows[1].outline.as_ref().unwrap());
        assert!(is_near(lies, at("Part 2")) && !is_near(lies, at("Hole")), "{lies:?}");
    }

    #[test]
    fn a_place_that_is_not_known_is_not_told() {
        let (stored, reading) = on_slide(Family::Wheel.start(), None);
        let turned = Reading { is_upright: false, ..reading.clone() };
        let state = state_of((stored.clone(), turned), false);
        assert!(state.rows.iter().all(|row| row.outline.is_none() && row.texts.is_empty() && row.rgb.is_some()), "the group was turned");
        let part = |row: usize| stored.figure.row_shapes(&stored.spots(stored.colors(None)))[row].unwrap().name.clone();
        let gone = Reading { children: reading.children.iter().filter(|child| child.name != part(1)).cloned().collect(), ..reading };
        let state = state_of((stored.clone(), gone), false);
        assert!(state.rows[1].outline.is_none() && state.rows[2].outline.is_some(), "one shape was deleted");
        // PowerPoint is asked once for the whole group.
        for (numbers, wanted) in [
            (&[("Count", 0), ("Left", 1), ("Top", 1), ("Width", 9), ("Height", 9), ("Rotation", 0), ("HorizontalFlip", 0), ("VerticalFlip", 0)] as &'static [(&'static str, i32)], true),
            (&[("Count", 0), ("Left", 1), ("Top", 1), ("Width", 9), ("Height", 9), ("Rotation", 90), ("HorizontalFlip", 0), ("VerticalFlip", 0)], false),
            (&[("Count", 0), ("Left", 1), ("Top", 1), ("Width", 9), ("Height", 9), ("Rotation", 0), ("HorizontalFlip", -1), ("VerticalFlip", 0)], false),
            (&[("Count", 0), ("Left", 1), ("Top", 1), ("Width", 9), ("Height", 9), ("Rotation", 0), ("HorizontalFlip", 0), ("VerticalFlip", -1)], false),
            (&[("Count", 0), ("Left", 1), ("Top", 1), ("Width", 9), ("Height", 9)], false),
        ] {
            with_fake(None, numbers, |group| {
                fake_says(numbers, &[("CC_FIGURE", "{}")]);
                assert_eq!(fake_host(group).read_figure(group).unwrap().is_upright, wanted, "{numbers:?}");
            });
        }
    }

    /// Word for word from the version that wrote the texts of cards on free forms.
    const CARDS_BEFORE: &str = r#"{"v":2,"key":"g1","look":"house","style":"theme","area":[60.0,140.0,840.0,340.0],"at":[60.0,140.0,840.0,340.0],"figure":{"family":"cards","rows":[{"cells":["Speed","Two weeks to a first draft"]},{"cells":["Trust","One team\nOne plan"]}]},"drawn":{"Part 1":[174.0,231.0,300.0,79.0,1189439],"Part 1 light":[342.896,256.2,119.10399999999998,6.399999999999977,5234891],"Part 1 name":[188.0,276.8,272.0,19.2,null],"Part 1 number":[188.0,245.0,272.0,28.799999999999997,null],"Part 1 text":[174.0,310.0,300.0,79.0,16777215],"Part 2":[486.0,231.0,300.0,79.0,1189439],"Part 2 light":[654.896,256.2,119.10400000000004,6.399999999999977,5234891],"Part 2 name":[500.0,276.8,272.0,19.2,null],"Part 2 number":[500.0,245.0,272.0,28.799999999999997,null],"Part 2 text":[486.0,310.0,300.0,79.0,16777215]}}"#;

    /// These cards on a slide, as that version left them.
    fn cards_before() -> (Stored, Reading) {
        let stored = read_stored(CARDS_BEFORE).unwrap();
        let plan = stored.figure.plan(frame(stored.area), stored.colors(None));
        let text = |name: &str| {
            let text = plan.iter().find(|spot| spot.name == name).and_then(|spot| spot.text.as_ref());
            text.map_or(String::new(), |text| text.paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\r"))
        };
        let child = |(name, &(x, y, width, height, fill)): (&String, &Drawn)| Child { name: name.clone(), text: text(name), at: [x, y, width, height], fill };
        let children = stored.drawn.iter().map(child).collect();
        let reading = Reading { tag: CARDS_BEFORE.into(), at: stored.at, children, is_upright: true };
        (stored, reading)
    }

    #[test]
    fn what_is_typed_on_a_card_goes_into_the_list() {
        let now = on_slide(cards_before().0.figure, Some(THEME));
        for (stored, reading) in [now, cards_before()] {
            let text_of = |change: &dyn Fn(&mut Vec<Child>)| {
                let mut reading = reading.clone();
                change(&mut reading.children);
                state_of((stored.clone(), reading), false).rows.into_iter().map(|row| (row.cells[1].clone(), row.texts.len())).collect::<Vec<_>>()
            };
            let is_text = |child: &Child| child.name == "Part 1 text";
            let cells = |first: &str, words: usize| vec![(first.to_string(), words), ("One team\nOne plan".to_string(), 1)];
            assert!(!changed_by_hand(&stored.drawn, stored.at, &reading.children, reading.at));
            assert_eq!(text_of(&|_| {}), cells("Two weeks to a first draft", 1));
            assert_eq!(text_of(&|all| all.iter_mut().filter(|c| is_text(c)).for_each(|c| c.text = "Two days".into())), cells("Two days", 1));
            assert_eq!(text_of(&|all| all.retain(|c| !is_text(c))), cells("Two weeks to a first draft", 0), "deleted by hand, and Redraw brings it back");
        }
    }

    #[test]
    fn the_next_change_of_cards_leaves_no_old_words() {
        let says: &[(&str, &str)] = &[("CC_FIGURE", CARDS_BEFORE), ("FullName", "/Plan.pptx"), ("Name", "Part 1"), ("Text", "")];
        let (calls, state) = with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, says);
            let (_closes, host) = (Closes, fake_host(app));
            open(&host, 7, 5).unwrap();
            action(&host, r#"{"action":"redraw"}"#).unwrap()
        });
        assert!(state.ok, "{:?}", state.error);
        let group = calls.iter().position(|call| call.0 == "Group").unwrap();
        assert_eq!([times(&calls[..group], "Delete"), times(&calls[group..], "Delete")], [0, 1], "the old group goes as a whole");
        let is_made = |call: &&(String, Vec<f64>)| ["AddShape", "ConvertToShape"].contains(&call.0.as_str());
        let under = |at: usize| calls[..at].iter().rfind(is_made).unwrap().0.as_str();
        let texts: Vec<&str> = (0..calls.len()).filter(|&at| calls[at].0 == "WordWrap=").map(under).collect();
        assert_eq!(texts, ["AddShape"; 6], "the number, the name and the text of two cards, each where PowerPoint has room for words");
    }

    const SLIDE: &[(&str, i32)] = &[
        ("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 4), ("ViewType", 9), ("Left", 60), ("Top", 140), ("Width", 840), ("Height", 340),
        ("Rotation", 0), ("HorizontalFlip", 0), ("VerticalFlip", 0), ("Visible", -1), ("Type", 1), ("RGB", 0xFFFFFF),
    ];

    /// The figure in the panel must not outlive the fake PowerPoint, also when a test fails.
    struct Closes;
    impl Drop for Closes {
        fn drop(&mut self) {
            close();
        }
    }

    /// A slide with this figure and nothing else, in a PowerPoint that knows one shape only.
    fn with_figure<T>(figure: Figure, run: impl FnOnce(&MacPowerPointHost) -> T) -> (Vec<(String, Vec<f64>)>, T) {
        let tag: &'static str = on_slide(figure, None).1.tag.leak();
        let says: &'static [(&'static str, &'static str)] = vec![("CC_FIGURE", tag), ("FullName", "/Plan.pptx"), ("Name", "Part 1"), ("Text", "")].leak();
        with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, says);
            let _closes = Closes;
            run(&fake_host(app))
        })
    }

    #[test]
    fn a_state_has_pictures_only_when_asked() {
        let (calls, _) = with_figure(Family::Wheel.start(), |host| {
            let has_pictures = |state: &FigureState| {
                for choice in &state.choices {
                    let is_look = matches!(choice.choice.control, Control::Pick { .. }) && choice.place == figure::Place::Looks;
                    assert!(choice.pictures.is_none() || is_look, "{}", choice.choice.id);
                }
                state.choices.iter().filter(|choice| choice.pictures.is_some()).count()
            };
            let ask = |json: &str| has_pictures(&action(host, json).unwrap());
            assert_eq!(has_pictures(&open(host, 7, 5).unwrap()), 0);
            assert_eq!(ask(r#"{"action":"look"}"#), 0);
            assert_eq!(ask(r#"{"action":"pictures","on":true}"#), 2);
            assert_eq!(ask(r#"{"action":"look"}"#), 2, "from now on in each");
            assert_eq!(ask(r#"{"action":"pictures","on":false}"#), 0);
            assert_eq!(ask(r#"{"action":"pictures","on":true}"#), 2);
            assert_eq!(has_pictures(&open(host, 7, 5).unwrap()), 0, "a panel that opens has the looks folded away");
        });
        assert!(!calls.iter().any(|call| call.0.ends_with('=') || ["Delete", "Group", "AddShape", "Select"].contains(&call.0.as_str())), "nothing changes on the slide");
    }

    #[test]
    fn icons_come_once() {
        for is_on in [0, 1] {
            let mut wheel = Family::Wheel.start();
            choose(&mut wheel, "icons", is_on);
            with_figure(wheel, |host| {
                assert!(open(host, 7, 5).unwrap().icons.is_some());
                assert!(action(host, r#"{"action":"look"}"#).unwrap().icons.is_none(), "in no state after it");
                assert!(open(host, 7, 5).unwrap().icons.is_some(), "a second column gets them again");
            });
        }
    }

    #[test]
    fn only_the_first_state_is_new() {
        with_figure(Family::Wheel.start(), |host| {
            let is_new = || open(host, 7, 5).unwrap().is_new;
            assert!(!is_new());
            NEW_FIGURE.set(Some(stored().key));
            assert!(is_new());
            assert!(!action(host, r#"{"action":"look"}"#).unwrap().is_new);
            assert!(!is_new(), "opened again");
            NEW_FIGURE.set(Some("g2".into()));
            assert!(!is_new(), "another one was inserted, and this one opened");
            assert!(!is_new());
            host.insert_figure(Family::Wheel).unwrap();
            assert!(NEW_FIGURE.take().is_some(), "the menu leaves its key");
        });
    }

    #[test]
    fn the_panel_gets_the_name_and_the_place_of_each_choice() {
        let state = state_of(on_slide(Family::Meters.start(), None), true);
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!((&json["name"], &json["heading"], &json["is_new"]), (&json!("Meters"), &json!("Meters on slide 4"), &json!(false)));
        let choice = |id: &str| json["choices"].as_array().unwrap().iter().find(|choice| choice["id"] == id).unwrap().clone();
        assert_eq!((&choice("form")["place"], &choice("form")["control"]), (&json!("looks"), &json!("pick")));
        assert_eq!((&choice("steps")["place"], &choice("steps")["pictures"]), (&json!("below"), &json!(null)));
        let slide = &choice("form")["pictures"][0][0];
        assert_eq!(slide, &json!({ "rgb": Look::HOUSE.style().ground, "steps": [[0, 0, 0, 0, 0, 0], [960, 0, 960, 0, 960, 0], [960, 540, 960, 540, 960, 540], [0, 540, 0, 540, 0, 540]] }));
        // For the pictures of the Swift side.
        let Ok(folder) = std::env::var("CC_FIGURES_JSON") else { return };
        let write = |name: &str, figure: Figure, is_new: bool| {
            let icons = figure.icons();
            let state = FigureState { is_new, icons, ..state_of(on_slide(figure, None), true) };
            std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string_pretty(&state).unwrap()).unwrap();
        };
        write("wheel_new", Family::Wheel.start(), true);
        let row = |level: u8, name: String, text: &str| Row { level, cells: vec![name, text.into()], ..Row::default() };
        let mut rings = Family::Wheel.start();
        rings.rows.clear();
        for i in 0..20 {
            if i % 10 == 0 {
                rings.rows.push(row(2, format!("Area {}", i / 10 + 1), ""));
            }
            if i % 5 == 0 {
                rings.rows.push(row(1, format!("Group {}", i / 5 + 1), ""));
            }
            rings.rows.push(row(0, format!("Part {}", i + 1), "A short note about it"));
        }
        choose(&mut rings, "icons", 1);
        write("wheel_20_parts_3_rings_icons", rings, false);
        let mut meters = Family::Meters.start();
        choose(&mut meters, "colors", 1);
        write("meters_limits", meters, false);
    }
}
