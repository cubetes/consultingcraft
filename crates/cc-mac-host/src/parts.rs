//! The parts of a consulting slide around its charts: title, tracker, takeaway, source and so on.
//!
//! Each is a normal shape. Its tag says which part it is and in which look it was painted, and its text lives nowhere
//! else, so there is nothing to keep in step and a colleague without the plugin can edit everything.

use crate::arrange::{tag, union};
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::note;
use crate::smart::TAG_CELL;
use cc_charts::palette::readable_on;
use cc_charts::style::{Look, Style};
use cc_core::smartgrid::{Cell, GridKind, TILE_RADIUS};
use cc_office_com::{HostError, OfficeHost, RectPt, ShapeOp, ShapeSnapshot};
use cc_ooxml::TAG_ELEMENT_ID;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const TAG_PART: &str = "CC_PART";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Part {
    Title,
    Tracker,
    Sticker,
    Heading,
    Callout,
    TakeawayBox,
    TakeawayColumn,
    Source,
    Subtitle,
    Marker,
    Frame,
    Oval,
    /// These four come with a new slide only.
    Card,
    Row,
    Arrow,
    KeyFigure,
}

/// How the ribbon button ends, the name in the menu, and the text of a new one.
pub(crate) const PARTS: [(Part, &str, &str, &str); 12] = [
    (Part::Title, "Title", "Title", "Say the conclusion of this slide in one full sentence"),
    (Part::Tracker, "Tracker", "Tracker", "Section: topic"),
    (Part::Sticker, "Sticker", "Sticker", "Preliminary"),
    (Part::Heading, "Heading", "Heading", "What is shown, unit"),
    (Part::Callout, "Callout", "Callout", "Explain this point"),
    (Part::TakeawayBox, "TakeawayBox", "Takeaway Box", "The one thing to remember"),
    (Part::TakeawayColumn, "TakeawayColumn", "Takeaway Column", "+25%\rThe one number to remember\rFirst driver\t+14\rSecond driver\t+8\rThird driver\t+3"),
    (Part::Source, "Source", "Source and Notes", "Note: What the reader must know\rSource: Where the numbers come from"),
    (Part::Subtitle, "Subtitle", "Second Line", "What is shown, which market, which years"),
    (Part::Marker, "Marker", "Number Circle", "1"),
    // A space: an empty text has no font to set.
    (Part::Frame, "Frame", "Frame", " "),
    (Part::Oval, "Oval", "Oval", " "),
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct PartTag {
    pub(crate) part: Part,
    pub(crate) look: Look,
    /// Makes room for the other takeaway on the slide.
    #[serde(default)]
    pub(crate) is_short: bool,
    /// The color of the slide it was painted for, where that is not the one of the theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ground: Option<u32>,
}

/// How a part or a box looks. `None` where PowerPoint finds both in one text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Paint {
    pub(crate) at: RectPt,
    pub(crate) fill: Option<u32>,
    pub(crate) line: Option<(u32, f64)>,
    pub(crate) font: String,
    pub(crate) size_pt: f64,
    pub(crate) text_rgb: u32,
    pub(crate) is_bold: Option<bool>,
    pub(crate) is_underlined: Option<bool>,
    pub(crate) is_centered: Option<bool>,
}

/// The fonts of the deck's own theme.
const DECK_TITLES: &str = "+mj-lt";
const DECK_TEXTS: &str = "+mn-lt";
pub(crate) const MARGIN: f64 = 44.0;
const COLUMN_WIDTH: f64 = 252.0;
/// Room beside the text of a takeaway.
const TILE_MARGIN: f64 = 24.0;
pub(crate) const MSO_SHAPE_ROUNDED: i32 = 5;
const MSO_SHAPE_ROUNDED_CALLOUT: i32 = 106;
const MSO_SHAPE_OVAL: i32 = 9;
const MSO_SHAPE_RIGHT_ARROW: i32 = 33;
const MSO_LINE_DASH: i32 = 4;
/// Between what is selected and the frame or oval around it.
const AIR: f64 = 8.0;
const MSO_FILL_SOLID: i32 = 1;
const MSO_TEXT_ORIENTATION_HORIZONTAL: i32 = 1;
const MSO_TAB_RIGHT: i32 = 3;
const MSO_TRISTATE_MIXED: i32 = -2;

/// On a slide of 960 x 540 pt.
fn paint(tag: PartTag) -> Paint {
    let s = tag.look.style();
    let at = |left, top, width, height| RectPt { left, top, width, height };
    let (right, width) = (960.0 - MARGIN, 960.0 - 2.0 * MARGIN);
    let room = if tag.is_short { COLUMN_WIDTH + 12.0 } else { 0.0 };
    let plain = |at, size_pt, text_rgb| Paint {
        at,
        fill: None,
        line: None,
        font: s.font.clone(),
        size_pt,
        text_rgb,
        is_bold: Some(false),
        is_underlined: Some(false),
        is_centered: Some(false),
    };
    // A theme without a strong cut of its font gets bold.
    let strong = |font: &String, p: Paint| Paint { font: font.clone(), is_bold: Some(*font == s.font), ..p };
    let [tile, on_tile, ..] = s.tile;
    match tag.part {
        Part::Title => strong(&s.font_title, plain(at(MARGIN, 50.0, width, 76.0), s.title_pt, s.ink)),
        Part::Tracker => plain(at(MARGIN, 24.0, width - 140.0, 16.0), 11.0, s.soft),
        Part::Sticker => {
            let new = plain(at(right - 110.0, 22.0, 110.0, 20.0), 10.0, s.pill.1);
            Paint { fill: Some(s.pill.0), is_centered: Some(true), ..strong(&s.font_strong, new) }
        }
        Part::Heading => strong(&s.font_strong, plain(at(MARGIN, 142.0, (width - 24.0) / 2.0, 22.0), 13.0, s.ink)),
        Part::Callout => Paint { fill: Some(s.pill.0), is_centered: Some(true), ..plain(at(380.0, 242.0, 200.0, 56.0), 12.0, s.pill.1) },
        Part::TakeawayBox => {
            let new = plain(at(MARGIN, 440.0, width - room, 48.0), 16.0, on_tile);
            Paint { fill: Some(tile), ..strong(&s.font_strong, new) }
        }
        Part::TakeawayColumn => {
            let spot = at(right - COLUMN_WIDTH, 148.0, COLUMN_WIDTH, if tag.is_short { 280.0 } else { 340.0 });
            Paint { fill: Some(tile), ..plain(spot, 14.0, on_tile) }
        }
        Part::Source => plain(at(MARGIN, 496.0, width - 80.0, 28.0), 10.0, s.soft),
        Part::Subtitle => plain(at(MARGIN, 126.0, width, 16.0), 13.0, s.soft),
        Part::Marker => {
            let new = plain(at(470.0, 260.0, 22.0, 22.0), 11.0, s.ground);
            Paint { fill: Some(s.accent), is_centered: Some(true), ..strong(&s.font_strong, new) }
        }
        Part::Frame | Part::Oval => Paint { line: Some((s.accent, 1.5)), ..plain(at(380.0, 220.0, 200.0, 100.0), 12.0, s.ink) },
        // A new slide says where these stand.
        Part::Card | Part::Row => Paint { fill: Some(s.card), ..plain(at(MARGIN, 140.0, width, 346.0), 14.0, s.ink) },
        Part::Arrow => Paint { fill: Some(s.accent), ..plain(at(472.0, 300.0, 16.0, 16.0), 10.0, s.ground) },
        Part::KeyFigure => Paint { fill: Some(s.card), is_centered: Some(true), ..plain(at(MARGIN, 170.0, width, 250.0), 14.0, s.ink) },
    }
}

/// In the size of these slides.
pub(crate) fn paint_on(tag: PartTag, slide: (f64, f64)) -> Paint {
    let mut new = paint(tag);
    let (x, y) = (slide.0 / 960.0, slide.1 / 540.0);
    new.at = RectPt { left: new.at.left * x, top: new.at.top * y, width: new.at.width * x, height: new.at.height * y };
    if tag.part == Part::Marker {
        // A circle on slides of any shape.
        new.at.width = new.at.height;
    }
    new.size_pt = (new.size_pt * y).round();
    new
}

/// The four kinds of text in the takeaway column: the large number, what it says, a name, and the number of that name.
pub(crate) fn column_texts(s: &Style) -> [(f64, u32, &str); 4] {
    let [_, text, soft, big] = s.tile;
    // A font that needs a larger title needs a larger number too.
    let size = 52.0 + 1.5 * (s.title_pt - 32.0).max(0.0);
    [(size, big, &s.font_numbers), (14.0, text, &s.font), (13.0, soft, &s.font), (17.0, text, &s.font_numbers)]
}

pub(crate) fn is_near(a: &RectPt, b: &RectPt) -> bool {
    [(a.left, b.left), (a.top, b.top), (a.width, b.width), (a.height, b.height)].iter().all(|(a, b)| (a - b).abs() < 1.0)
}

/// What the part gets in its new look. Whatever is not as the old look had it was changed by hand, and stays.
pub(crate) fn repaint(live: &Paint, was: &Paint, now: &Paint) -> Paint {
    fn pick<T: PartialEq + Clone>(live: &T, was: &T, now: &T) -> T {
        if live == was { now.clone() } else { live.clone() }
    }
    Paint {
        at: if is_near(&live.at, &was.at) { now.at } else { live.at },
        fill: pick(&live.fill, &was.fill, &now.fill),
        line: pick(&live.line, &was.line, &now.line),
        font: pick(&live.font, &was.font, &now.font),
        size_pt: pick(&live.size_pt, &was.size_pt, &now.size_pt),
        // On a fill made by hand, another color of text might not be readable.
        text_rgb: if live.fill == was.fill { pick(&live.text_rgb, &was.text_rgb, &now.text_rgb) } else { live.text_rgb },
        is_bold: pick(&live.is_bold, &was.is_bold, &now.is_bold),
        is_underlined: pick(&live.is_underlined, &was.is_underlined, &now.is_underlined),
        is_centered: pick(&live.is_centered, &was.is_centered, &now.is_centered),
    }
}

impl MacPowerPointHost {
    fn part_tag(&self, shape: &ComDispatch) -> Option<PartTag> {
        serde_json::from_str(&self.tag_on(shape, TAG_PART)?).ok()
    }

    fn write_part_tag(&self, shape: &ComDispatch, tag: PartTag) -> Result<(), HostError> {
        self.set_tag(shape, TAG_PART, &serde_json::to_string(&tag).map_err(|e| HostError::Internal(e.to_string()))?)
    }

    pub(crate) fn parts_on(&self, slide: &ComDispatch) -> Result<Vec<(ComDispatch, PartTag)>, HostError> {
        let shapes = self.items(&slide.get_dispatch("Shapes")?)?;
        Ok(shapes.into_iter().filter_map(|shape| self.part_tag(&shape).map(|tag| (shape, tag))).collect())
    }

    /// In the size of this deck's slides.
    pub(crate) fn paint_here(&self, tag: PartTag) -> Result<Paint, HostError> {
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        Ok(paint_on(tag, (setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?)))
    }

    fn deck_font(&self, font: &str) -> Result<String, HostError> {
        let fonts = self.active_presentation()?.get_dispatch("SlideMaster")?.get_dispatch("Theme")?.get_dispatch("ThemeFontScheme")?;
        let fonts = fonts.get_dispatch(if font == DECK_TITLES { "MajorFont" } else { "MinorFont" })?;
        dispatch(fonts.call_get_with_args("Item", &[ComVariant::from_i32(1, self.app.ops())])?, "ThemeFonts.Item")?.get_string("Name")
    }

    pub(crate) fn read_paint(&self, shape: &ComDispatch) -> Result<Paint, HostError> {
        let color = |part: &ComDispatch, name| Ok::<u32, HostError>(ole_color_to_rgb(part.get_dispatch(name)?.get_u32("RGB")?));
        let visible = |part: &ComDispatch| part.get_i32("Visible").map(|v| v != 0);
        let (fill, line) = (shape.get_dispatch("Fill")?, shape.get_dispatch("Line")?);
        let text = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let font = text.get_dispatch("Font")?;
        let on = |name| font.get_i32(name).map(|v| (v != MSO_TRISTATE_MIXED).then_some(v != 0));
        let at = |name| shape.get_f64(name);
        Ok(Paint {
            at: RectPt { left: at("Left")?, top: at("Top")?, width: at("Width")?, height: at("Height")? },
            fill: if visible(&fill)? { Some(color(&fill, "ForeColor")?) } else { None },
            line: if visible(&line)? { Some((color(&line, "ForeColor")?, line.get_f64("Weight")?)) } else { None },
            font: font.get_string("Name")?,
            size_pt: font.get_f64("Size")?,
            text_rgb: color(&font, "Color")?,
            is_bold: on("Bold")?,
            is_underlined: on("Underline")?,
            // None as well for a text on the right, which nobody gets from us.
            is_centered: match text.get_dispatch("ParagraphFormat")?.get_i32("Alignment")? {
                1 => Some(false),
                2 => Some(true),
                _ => None,
            },
        })
    }

    /// Keeps the corners as round as they are, however large the shape is.
    pub(crate) fn round_corners(&self, shape: &ComDispatch, radius: f64, width: f64, height: f64) -> Result<(), HostError> {
        let share = (radius / width.min(height).max(1.0)).min(0.5);
        shape.get_dispatch("Adjustments")?.put_item(1, ComVariant::from_f32(share as f32, self.app.ops()))
    }

    /// For a shape just made. A text color that only happens to be the default of the deck would change with the deck.
    pub(crate) fn paint_new(&self, shape: &ComDispatch, new: &Paint) -> Result<(), HostError> {
        self.write_paint(shape, &Paint { text_rgb: u32::MAX, ..self.read_paint(shape)? }, new)
    }

    pub(crate) fn write_paint(&self, shape: &ComDispatch, live: &Paint, new: &Paint) -> Result<(), HostError> {
        let ops = self.app.ops();
        self.put_bounds(shape, &new.at)?;
        if (live.fill, live.line.map(|l| l.0)) != (new.fill, new.line.map(|l| l.0)) {
            self.set_fill_and_line(shape, new.fill, new.line.map(|l| l.0))?;
        }
        if let Some((_, weight)) = new.line.filter(|l| live.line.map(|l| l.1) != Some(l.1)) {
            shape.get_dispatch("Line")?.put_prop("Weight", ComVariant::from_f32(weight as f32, ops))?;
        }
        let text = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let font = text.get_dispatch("Font")?;
        if live.font != new.font {
            // By its place in the theme, so that it follows when the deck gets other fonts.
            let of_deck = [DECK_TEXTS, DECK_TITLES].into_iter().find(|f| self.deck_font(f).is_ok_and(|name| name == new.font));
            font.put_prop("Name", ComVariant::from_str(of_deck.unwrap_or(&new.font), ops))?;
        }
        if live.size_pt != new.size_pt && new.size_pt.is_finite() {
            font.put_prop("Size", ComVariant::from_f32(new.size_pt as f32, ops))?;
        }
        if live.text_rgb != new.text_rgb {
            font.get_dispatch("Color")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(new.text_rgb), ops))?;
        }
        for (name, live, new) in [("Bold", live.is_bold, new.is_bold), ("Underline", live.is_underlined, new.is_underlined)] {
            if let Some(new) = new.filter(|_| live != new) {
                font.put_prop(name, ComVariant::from_i32(-i32::from(new), ops))?;
            }
        }
        if let Some(is_centered) = new.is_centered.filter(|_| live.is_centered != new.is_centered) {
            text.get_dispatch("ParagraphFormat")?.put_prop("Alignment", ComVariant::from_i32(1 + i32::from(is_centered), ops))?;
        }
        Ok(())
    }

    /// Adds a part to the active slide in the look of the deck, with its text marked, ready to be typed over.
    pub(crate) fn insert_part(&self, part: Part) -> Result<(), HostError> {
        let slide = self.active_slide()?;
        self.show_slide_pane()?;
        let there = self.parts_on(&slide)?;
        let find = |part: Part| there.iter().find(|(_, tag)| tag.part == part);
        // These stand somewhere on the slide and hold no text to type over.
        let is_mark = matches!(part, Part::Marker | Part::Frame | Part::Oval);
        let can_repeat = is_mark || matches!(part, Part::Heading | Part::Callout);
        if let Some((shape, _)) = find(part).filter(|_| !can_repeat) {
            shape.call_method("Select", &[])?;
            note("This slide has one already. It is selected now.");
            return Ok(());
        }
        let is_short = match part {
            Part::TakeawayBox => find(Part::TakeawayColumn).is_some(),
            Part::TakeawayColumn => find(Part::TakeawayBox).is_some(),
            _ => false,
        };
        let tag = PartTag { part, look: self.deck_look(), is_short, ground: None };
        let mut new = self.paint_here(tag)?;
        let slide_size = self.active_slide_transform()?.slide_size_pt;
        match part {
            Part::TakeawayBox => if let Some((column, _)) = find(Part::TakeawayColumn) {
                new.at.width = box_width(new.at, column.get_f64("Left")?);
            },
            // Right under the text of the title, however many lines that has.
            Part::Subtitle => if let Some((title, _)) = find(Part::Title) {
                let text = title.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
                new.at.top = title.get_f64("Top")? + text.get_f64("BoundHeight")?;
            },
            Part::Heading => new.at = self.place_of_heading(new.at)?,
            Part::Callout => new.at = self.free_spot(new.at.width, new.at.height)?,
            Part::Source => new.at = above_small_texts(new.at, &self.selection_snapshot()?.shapes),
            _ if is_mark => new.at = match around(part, new.at, &self.picked_places(Some(part))?, slide_size) {
                Some(at) => at,
                None => self.free_spot(new.at.width, new.at.height)?,
            },
            _ => {}
        }
        let number = if part == Part::Marker {
            let shapes = self.items(&slide.get_dispatch("Shapes")?)?;
            let grouped: Vec<ComDispatch> = shapes.iter().filter_map(|s| self.items(&s.get_dispatch("GroupItems").ok()?).ok()).flatten().collect();
            let text = |shape: &ComDispatch| shape.get_dispatch("TextFrame").ok()?.get_dispatch("TextRange").ok()?.get_string("Text").ok()?.trim().parse().ok();
            let markers = shapes.iter().chain(&grouped).filter(|s| self.part_tag(s).is_some_and(|t| t.part == Part::Marker));
            Some(next_free(&markers.filter_map(text).collect::<Vec<_>>()).to_string())
        } else {
            None
        };
        self.edit_step(|| {
            let shape = self.add_part(&slide, tag, &new, number.as_deref())?;
            if part == Part::TakeawayBox {
                self.make_room(&slide, new.at)?;
            }
            if is_mark {
                shape.call_method("Select", &[])?;
            } else {
                shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.call_method("Select", &[])?;
            }
            Ok(())
        })?;
        crate::take_over::forget_looks();
        Ok(())
    }

    /// After a click in the slide list, what is typed would go there and not into what is new on the slide.
    pub(crate) fn show_slide_pane(&self) -> Result<(), HostError> {
        if !self.is_slide_active() {
            if let Some(slide_pane) = self.items(&self.active_window()?.get_dispatch("Panes")?)?.get(1) {
                slide_pane.call_method("Activate", &[])?;
            }
        }
        Ok(())
    }

    /// Without shapes that are the part `own`.
    fn picked_places(&self, own: Option<Part>) -> Result<Vec<RectPt>, HostError> {
        let snap = self.selection_snapshot()?;
        let ids = own.map_or_else(|| snap.selected_shape_ids.clone(), |part| others(&snap.shapes, &snap.selected_shape_ids, part));
        let charts = if ids.is_empty() { Vec::new() } else { self.chart_bounds_on_slide(snap.active_slide_id)? };
        Ok(picked(&snap.shapes, &ids, &charts))
    }

    /// What is behind the shapes of a slide, if that is one color.
    pub(crate) fn slide_rgb(&self, slide: &ComDispatch) -> Option<u32> {
        self.section_rgb(slide).or_else(|| self.background_rgb(slide))
    }

    pub(crate) fn background_rgb(&self, slide: &ComDispatch) -> Option<u32> {
        let fill = slide.get_dispatch("Background").ok()?.get_dispatch("Fill").ok()?;
        fill.get_i32("Type").ok().filter(|kind| *kind == MSO_FILL_SOLID)?;
        Some(ole_color_to_rgb(fill.get_dispatch("ForeColor").ok()?.get_u32("RGB").ok()?))
    }

    /// Our charts, tables, diagrams and tiles that reach under a takeaway box get lower. Shapes of the user stay as they are.
    fn make_room(&self, slide: &ComDispatch, under: RectPt) -> Result<(), HostError> {
        // What was moved by hand is told in the tags first, or its move would count twice.
        self.tidy_boxes()?;
        let is_in_way = |r: &RectPt| r.left < under.left + under.width && under.left < r.left + r.width && r.top < under.top;
        let mut pieces = Vec::new();
        for shape in self.items(&slide.get_dispatch("Shapes")?)? {
            let cell = self.tag_on(&shape, TAG_CELL).and_then(|json| Cell::read(&json));
            // A header is as high as its text needs.
            let cell = cell.filter(|c| c.slot.is_none() && (c.kind != GridKind::Table || c.place[1] > 0));
            let tile = self.part_tag(&shape).map(|t| t.part).filter(|p| matches!(p, Part::Card | Part::Row | Part::Arrow | Part::KeyFigure));
            if cell.is_some() || tile.is_some() {
                let [left, top, width, height] = ["Left", "Top", "Width", "Height"].map(|side| shape.get_f64(side));
                let at = RectPt { left: left?, top: top?, width: width?, height: height? };
                if is_in_way(&at) {
                    pieces.push((shape, cell, tile, at));
                }
            }
        }
        let mut charts = self.chart_bounds_on_slide(slide.get_u32("SlideID")?)?;
        charts.retain(|(_, at)| is_in_way(at));
        let places: Vec<RectPt> = pieces.iter().map(|p| p.3).chain(charts.iter().map(|c| c.1)).collect();
        let new = squeeze(&places, under.top - 12.0);
        if new == places {
            return Ok(());
        }
        let has_cells = pieces.iter().any(|p| p.1.is_some());
        let (of_shapes, of_charts) = new.split_at(pieces.len());
        for ((shape, cell, tile, was), at) in pieces.into_iter().zip(of_shapes) {
            self.put_bounds(&shape, at)?;
            if tile != Some(Part::Arrow) {
                self.round_corners(&shape, TILE_RADIUS, at.width, at.height)?;
            }
            // Told in its tag, or the next look takes it for a change by hand.
            if let Some(cell) = cell {
                let cell = lowered(cell, was, at);
                self.set_tag(&shape, TAG_CELL, &serde_json::to_string(&cell).map_err(|e| HostError::Internal(e.to_string()))?)?;
            }
        }
        for ((element_id, _), at) in charts.into_iter().zip(of_charts) {
            self.handle_chart_shape_op(&ShapeOp::ResizeChartBounds { element_id, bounds_pt: *at })?;
        }
        if has_cells {
            self.tidy_boxes()?;
        }
        Ok(())
    }

    /// Above the selection and as wide, else in the left half of the slide, else in the right one.
    fn place_of_heading(&self, first: RectPt) -> Result<RectPt, HostError> {
        let taken: Vec<RectPt> = self.selection_snapshot()?.shapes.iter().map(|s| s.bounds_pt).collect();
        Ok(heading_place(first, &self.picked_places(None)?, &taken))
    }

    /// `text` is what it says, else that of a new one. A title that is there keeps its own.
    pub(crate) fn add_part(&self, slide: &ComDispatch, tag: PartTag, new: &Paint, text: Option<&str>) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        let shapes = slide.get_dispatch("Shapes")?;
        let tag = PartTag { ground: self.slide_rgb(slide), ..tag };
        let new = &on_ground(new.clone(), tag.look.style(), tag.ground);
        // On this slide, which is not always the one in view.
        let add = |method: &str, kind: i32| {
            let place = [new.at.left, new.at.top, new.at.width, new.at.height].map(|v| ComVariant::from_f32(v as f32, ops));
            let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(kind, ops)).chain(place).collect();
            dispatch(shapes.call_method(method, &args)?, method)
        };
        // The title of the slide itself, so that outline, links and screen readers know it. Some layouts have none.
        let own_title = || shapes.get_dispatch("Title").or_else(|_| dispatch(shapes.call_method("AddTitle", &[])?, "Shapes.AddTitle")).ok();
        let own_title = if tag.part == Part::Title { own_title() } else { None };
        let shape = match (tag.part, &own_title) {
            (_, Some(title)) => title.clone(),
            (Part::Sticker | Part::TakeawayBox | Part::TakeawayColumn | Part::Card | Part::Row | Part::Frame | Part::KeyFigure, _) => add("AddShape", MSO_SHAPE_ROUNDED)?,
            (Part::Marker | Part::Oval, _) => add("AddShape", MSO_SHAPE_OVAL)?,
            (Part::Arrow, _) => add("AddShape", MSO_SHAPE_RIGHT_ARROW)?,
            (Part::Callout, _) => add("AddShape", MSO_SHAPE_ROUNDED_CALLOUT)?,
            _ => add("AddTextbox", MSO_TEXT_ORIENTATION_HORIZONTAL)?,
        };
        self.write_part_tag(&shape, tag)?;
        let (label, sample) = match tag.part {
            Part::Card | Part::Row => ("Text Tile", " "),
            Part::Arrow => ("Arrow", " "),
            Part::KeyFigure => ("Key Figure", " "),
            part => PARTS.iter().find(|p| p.0 == part).map_or(("Part", " "), |p| (p.2, p.3)),
        };
        if own_title.is_none() {
            shape.put_prop("Name", ComVariant::from_str(&format!("{label} {}", shape.get_u32("Id")?), ops))?;
        }
        if let Some(text) = text.or_else(|| own_title.is_none().then_some(sample)) {
            self.set_shape_text(&shape, text)?;
        }
        self.lay_text(&shape, tag.part)?;
        self.paint_new(&shape, new)?;
        match tag.part {
            // A pointer long enough to be seen.
            Part::Callout => shape.get_dispatch("Adjustments")?.put_item(2, ComVariant::from_f32(1.0, ops))?,
            Part::Frame | Part::Oval => shape.get_dispatch("Line")?.put_prop("DashStyle", ComVariant::from_i32(MSO_LINE_DASH, ops))?,
            _ => {}
        }
        match tag.part {
            Part::Sticker | Part::TakeawayBox | Part::TakeawayColumn | Part::Card | Part::Row | Part::Frame | Part::KeyFigure => {
                let radius = if tag.part == Part::Sticker { new.at.height } else { TILE_RADIUS };
                self.round_corners(&shape, radius, new.at.width, new.at.height)?;
            }
            _ => {}
        }
        match tag.part {
            Part::TakeawayColumn => self.lay_column(&shape, tag.look.style(), new.size_pt / 14.0, text.unwrap_or(sample))?,
            Part::Tracker => self.follow_section(&shape, slide.get_u32("SlideID")?)?,
            Part::Card | Part::Row | Part::KeyFigure => self.lay_card(&shape, tag.part, tag.look.style(), new.size_pt / 14.0)?,
            _ => {}
        }
        Ok(shape)
    }

    /// Where the text stands in its box, the same in every look.
    fn lay_text(&self, shape: &ComDispatch, part: Part) -> Result<(), HostError> {
        let ops = self.app.ops();
        let (beside, above, anchor) = text_place(part);
        let frame = shape.get_dispatch("TextFrame")?;
        frame.put_prop("WordWrap", ComVariant::from_i32(-1, ops))?;
        shape.get_dispatch("TextFrame2")?.put_prop("AutoSize", ComVariant::from_i32(0, ops))?;
        for (margin, size) in [("MarginLeft", beside), ("MarginRight", beside), ("MarginTop", above), ("MarginBottom", above)] {
            frame.put_prop(margin, ComVariant::from_f32(size as f32, ops))?;
        }
        frame.put_prop("VerticalAnchor", ComVariant::from_i32(anchor, ops))
    }

    /// The large number, what it says, and three names with a number on the right.
    fn lay_column(&self, shape: &ComDispatch, style: &Style, scale: f64, says: &str) -> Result<(), HostError> {
        let ops = self.app.ops();
        let text = shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
        let part = |of: &ComDispatch, what: &str, first: usize, count: usize| {
            let args = [first, count].map(|v| ComVariant::from_i32(v as i32, ops));
            dispatch(of.call_get_with_args(what, &args)?, what)
        };
        let write = |range: &ComDispatch, role: usize| {
            let (size, rgb, font) = column_texts(style)[role];
            let to = range.get_dispatch("Font")?;
            to.put_prop("Name", ComVariant::from_str(font, ops))?;
            to.put_prop("Size", ComVariant::from_f32((size * scale) as f32, ops))?;
            to.get_dispatch("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))
        };
        for (i, line) in says.split('\r').enumerate() {
            let paragraph = part(&text, "Paragraphs", i + 1, 1)?;
            write(&paragraph, i.min(2))?;
            if let Some((name, number)) = line.split_once('\t') {
                // PowerPoint counts as UTF-16 does.
                let units = |s: &str| s.encode_utf16().count();
                write(&part(&paragraph, "Characters", units(name) + 2, units(number))?, 3)?;
            }
            let format = paragraph.get_dispatch("ParagraphFormat")?;
            let after = [0.0, 26.0, 12.0][i.min(2)] * scale;
            format.put_prop("SpaceAfter", ComVariant::from_f32(after as f32, ops))?;
            if i > 1 {
                let at = shape.get_f64("Width")? - 2.0 * TILE_MARGIN;
                format.get_dispatch("TabStops")?.call_method("Add", &[ComVariant::from_i32(MSO_TAB_RIGHT, ops), ComVariant::from_f32(at as f32, ops)])?;
            }
        }
        part(&text, "Paragraphs", 1, 1)?.get_dispatch("Font")?.put_prop("Spacing", ComVariant::from_f32(-1.5, ops))
    }

    /// The first paragraph is the heading, the rest the text below.
    fn lay_card(&self, shape: &ComDispatch, part: Part, style: &Style, scale: f64) -> Result<(), HostError> {
        let ops = self.app.ops();
        let text = shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
        for (i, (size, rgb, font)) in card_texts(part, style).into_iter().enumerate() {
            let args = [i + 1, 1].map(|v| ComVariant::from_i32(v as i32, ops));
            let paragraph = dispatch(text.call_get_with_args("Paragraphs", &args)?, "Paragraphs")?;
            let to = paragraph.get_dispatch("Font")?;
            to.put_prop("Name", ComVariant::from_str(font, ops))?;
            to.put_prop("Size", ComVariant::from_f32((size * scale) as f32, ops))?;
            // A theme without a strong cut of its font gets bold.
            to.put_prop("Bold", ComVariant::from_i32(-i32::from(i == 0 && *font == style.font), ops))?;
            to.get_dispatch("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
            if i == 0 {
                paragraph.get_dispatch("ParagraphFormat")?.put_prop("SpaceAfter", ComVariant::from_f32((8.0 * scale) as f32, ops))?;
            }
        }
        Ok(())
    }

    /// Every piece of text in a takeaway column or a text tile that still is as the old theme made it.
    fn repaint_texts(&self, shape: &ComDispatch, part: Part, was: &'static Style, now: &'static Style, scale: f64) -> Result<(), HostError> {
        let ops = self.app.ops();
        let texts = |s: &'static Style| if part == Part::TakeawayColumn { column_texts(s).to_vec() } else { card_texts(part, s).to_vec() };
        let (old, new) = (texts(was), texts(now));
        let text = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let runs = |args: &[ComVariant]| dispatch(text.call_get_with_args("Runs", args)?, "Runs");
        let count = runs(&[])?.get_i32("Count")?;
        // All of them first: two pieces that look the same afterwards become one.
        let all = (1..=count).map(|i| runs(&[ComVariant::from_i32(i, ops)])).collect::<Result<Vec<_>, _>>()?;
        for run in all {
            let font = run.get_dispatch("Font")?;
            let color = font.get_dispatch("Color")?;
            let (role, rgb, name) = run_repaint(&old, &new, font.get_f64("Size")? / scale, ole_color_to_rgb(color.get_u32("RGB")?), &font.get_string("Name")?);
            if let Some(name) = name {
                if part != Part::TakeawayColumn && role == 0 && (font.get_i32("Bold")? != 0) == (old[0].2 == was.font) {
                    font.put_prop("Bold", ComVariant::from_i32(-i32::from(name == now.font), ops))?;
                }
                font.put_prop("Name", ComVariant::from_str(name, ops))?;
            }
            if let Some(rgb) = rgb {
                color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
            }
        }
        Ok(())
    }

    /// Paints the parts of the deck in another look, or only these shapes of the active slide. Returns how many changed.
    pub(crate) fn restyle_parts(&self, look: Look, only: Option<&BTreeSet<u32>>) -> Result<usize, HostError> {
        let slides = match only {
            Some(_) => vec![self.active_slide()?],
            None => self.slides()?.into_iter().map(|(_, slide)| slide).collect(),
        };
        let mut changed = 0;
        for slide in slides {
            let parts = self.parts_on(&slide)?;
            let ground = self.slide_rgb(&slide);
            for (shape, tag) in &parts {
                let now = PartTag { look, ground, ..*tag };
                let is_meant = only.is_none_or(|ids| shape.get_u32("Id").is_ok_and(|id| ids.contains(&id)));
                // A part in a theme that is not here cannot be told from one changed by hand.
                if !is_meant || *tag == now || !tag.look.is_known() {
                    continue;
                }
                changed += 1;
                let live = self.read_paint(shape)?;
                let was = on_ground(self.paint_here(*tag)?, tag.look.style(), tag.ground);
                let mut new = repaint(&live, &was, &on_ground(self.paint_here(now)?, look.style(), ground));
                if matches!(tag.part, Part::TakeawayColumn | Part::Card | Part::Row | Part::KeyFigure) {
                    if live.fill == was.fill {
                        self.repaint_texts(shape, tag.part, tag.look.style(), look.style(), was.size_pt / 14.0)?;
                    }
                    new = Paint { font: live.font.clone(), size_pt: live.size_pt, text_rgb: live.text_rgb, is_bold: live.is_bold, ..new };
                }
                self.write_paint(shape, &live, &new)?;
                self.write_part_tag(shape, now)?;
            }
        }
        Ok(changed)
    }
}

/// The places of the selected shapes. A click on a chart selects one piece of it, and stands for the whole.
fn picked(shapes: &[ShapeSnapshot], ids: &[u32], charts: &[(String, RectPt)]) -> Vec<RectPt> {
    let chart = |s: &ShapeSnapshot| tag(s, TAG_ELEMENT_ID).and_then(|el| charts.iter().find(|(id, _)| id == el));
    shapes.iter().filter(|s| ids.contains(&s.shape_id)).map(|s| chart(s).map_or(s.bounds_pt, |(_, at)| *at)).collect()
}

fn apart(a: &RectPt, b: &RectPt) -> bool {
    a.left + a.width <= b.left || b.left + b.width <= a.left || a.top + a.height <= b.top || b.top + b.height <= a.top
}

fn next_free(taken: &[u32]) -> u32 {
    (1..).find(|n| !taken.contains(n)).unwrap_or(1)
}

/// A frame or an oval goes around the selected shapes, a marker to their upper left corner. All stay on the slide.
fn around(part: Part, new: RectPt, selected: &[RectPt], slide: (f64, f64)) -> Option<RectPt> {
    if selected.is_empty() {
        return None;
    }
    let all = union(selected);
    let (width, height) = (all.width + 2.0 * AIR, all.height + 2.0 * AIR);
    Some(match part {
        Part::Marker => RectPt { left: (all.left - new.width / 2.0).max(0.0), top: (all.top - new.height / 2.0).max(0.0), ..new },
        // Larger by the diagonal, so that it goes around the corners and not through them.
        Part::Oval => {
            let (width, height) = ((width * std::f64::consts::SQRT_2).min(slide.0), (height * std::f64::consts::SQRT_2).min(slide.1));
            let at = |middle: f64, size: f64, room: f64| (middle - size / 2.0).clamp(0.0, room - size);
            RectPt { left: at(all.left + all.width / 2.0, width, slide.0), top: at(all.top + all.height / 2.0, height, slide.1), width, height }
        }
        _ => {
            let (left, top) = ((all.left - AIR).max(0.0), (all.top - AIR).max(0.0));
            RectPt { left, top, width: (all.left - AIR + width).min(slide.0) - left, height: (all.top - AIR + height).min(slide.1) - top }
        }
    })
}

/// The heading of a text column, the statement of a wide tile or a large number, and the text below.
pub(crate) fn card_texts(part: Part, s: &Style) -> [(f64, u32, &str); 2] {
    match part {
        Part::KeyFigure => [(54.0, s.accent, &s.font_numbers), (16.0, s.ink, &s.font)],
        Part::Row => [(18.0, s.ink, &s.font_strong), (14.0, s.soft, &s.font)],
        _ => [(20.0, s.ink, &s.font_strong), (14.0, s.ink, &s.font)],
    }
}

/// The margins beside and above the text of a part, and whether it stands at the top (1), in the middle (3) or at the
/// bottom (4) of its box.
pub(crate) fn text_place(part: Part) -> (f64, f64, i32) {
    const TOP: i32 = 1;
    const MIDDLE: i32 = 3;
    const BOTTOM: i32 = 4;
    match part {
        Part::Heading | Part::Source => (0.0, 0.0, BOTTOM),
        Part::Title | Part::Tracker => (0.0, 0.0, TOP),
        Part::Sticker => (4.0, 0.0, MIDDLE),
        Part::Callout => (8.0, 4.0, MIDDLE),
        Part::TakeawayBox => (TILE_MARGIN, 4.0, MIDDLE),
        Part::TakeawayColumn => (TILE_MARGIN, 20.0, TOP),
        Part::Subtitle => (0.0, 0.0, TOP),
        Part::Marker | Part::Frame | Part::Oval | Part::Arrow => (0.0, 0.0, MIDDLE),
        Part::Card => (TILE_MARGIN, 20.0, TOP),
        Part::Row => (TILE_MARGIN, 6.0, MIDDLE),
        Part::KeyFigure => (TILE_MARGIN, 20.0, MIDDLE),
    }
}

/// A source line or a footer of the user at the lower edge stays readable: the new line goes above it.
fn above_small_texts(mut at: RectPt, shapes: &[ShapeSnapshot]) -> RectPt {
    // The labels of a chart of ours reach down there, too, and are no footer.
    let is_theirs = |s: &ShapeSnapshot| s.tags.iter().all(|(key, _)| key == crate::review::TAG_CITE);
    let small = shapes.iter().filter(|s| s.has_text && is_theirs(s) && s.bounds_pt.height <= 2.0 * at.height);
    let mut texts: Vec<RectPt> = small.map(|s| s.bounds_pt).collect();
    // From the lowest one up, as the line may meet the next one on its way.
    texts.sort_by(|a, b| b.top.total_cmp(&a.top));
    for text in texts {
        let is_beside = text.left >= at.left + at.width || at.left >= text.left + text.width;
        if !is_beside && text.top < at.top + at.height && at.top < text.top + text.height {
            at.top = text.top - at.height;
        }
    }
    at
}

/// Which text of a tile a piece is, told by its color, else its font, else its size, and what of the new theme it gets:
/// only what is still as the old one had it.
fn run_repaint<'a>(was: &[(f64, u32, &str)], now: &[(f64, u32, &'a str)], size_pt: f64, rgb: u32, font: &str) -> (usize, Option<u32>, Option<&'a str>) {
    let miss = |i: usize| (was[i].1 != rgb, was[i].2 != font, (was[i].0 - size_pt).abs());
    let role = (0..was.len()).min_by(|a, b| miss(*a).partial_cmp(&miss(*b)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
    (role, (was[role].1 == rgb).then_some(now[role].1), (was[role].2 == font).then_some(now[role].2))
}

/// On the slide as it really is, which in a deck without a theme of ours, or in a template, has another color: a tile
/// does not vanish in it, and a text without a fill can be read on it.
pub(crate) fn on_ground(new: Paint, s: &Style, ground: Option<u32>) -> Paint {
    let ground = ground.unwrap_or(s.ground);
    Paint {
        fill: new.fill.map(|fill| if fill == s.card && fill == ground { s.ground } else { fill }),
        text_rgb: if new.fill.is_none() { readable_on(new.text_rgb, ground) } else { new.text_rgb },
        ..new
    }
}

/// The selected shapes that are not this part: a new mark does not go around the one just made.
fn others(shapes: &[ShapeSnapshot], ids: &[u32], part: Part) -> Vec<u32> {
    let part_of = |id| shapes.iter().find(|s| s.shape_id == id).and_then(|s| serde_json::from_str::<PartTag>(tag(s, TAG_PART)?).ok()).map(|t| t.part);
    ids.iter().copied().filter(|id| part_of(*id) != Some(part)).collect()
}

/// A takeaway box ends before the column, unless that was moved to the left.
fn box_width(new: RectPt, column_left: f64) -> f64 {
    if column_left > new.left + new.width / 2.0 { column_left - 12.0 - new.left } else { new.width }
}

/// What the tag of a box says once it went from `was` to `now`.
fn lowered(mut cell: Cell, was: RectPt, now: &RectPt) -> Cell {
    cell.want[1] *= now.height / was.height;
    cell.at[1] = (now.top, now.height);
    cell
}

/// Lower, so that they end at `limit`: all by the same share, with the gaps between them as they are.
fn squeeze(rects: &[RectPt], limit: f64) -> Vec<RectPt> {
    let top = rects.iter().map(|r| r.top).fold(f64::INFINITY, f64::min);
    let bottom = rects.iter().map(|r| r.top + r.height).fold(f64::NEG_INFINITY, f64::max);
    // Not if less than half of it would be left.
    if bottom <= limit || limit - top < (bottom - top) / 2.0 {
        return rects.to_vec();
    }
    let mut spans: Vec<(f64, f64)> = rects.iter().map(|r| (r.top, r.top + r.height)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    // How much of the way down to `y` is covered by one of them.
    let covered = |y: f64| spans.iter().fold((top, 0.0), |(end, sum), s| (end.max(s.1.min(y)), sum + (s.1.min(y) - s.0.max(end)).max(0.0))).1;
    let share = (bottom - limit) / covered(bottom);
    let moved = |y: f64| y - share * covered(y);
    rects.iter().map(|r| RectPt { top: moved(r.top), height: moved(r.top + r.height) - moved(r.top), ..*r }).collect()
}

/// See `place_of_heading`. `taken` are all shapes of the slide.
fn heading_place(first: RectPt, selected: &[RectPt], taken: &[RectPt]) -> RectPt {
    let all = union(selected);
    let top = all.top - first.height - 4.0;
    if !selected.is_empty() && top >= 0.0 {
        return RectPt { top, height: first.height, ..all };
    }
    let second = RectPt { left: first.left + first.width + 24.0, ..first };
    let is_free = |spot: &RectPt| taken.iter().all(|r| apart(spot, r));
    if !is_free(&first) && is_free(&second) { second } else { first }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_charts::palette::contrast_ratio;

    fn part_tag(part: Part, look: Look) -> PartTag {
        PartTag { part, look, is_short: false, ground: None }
    }

    fn all(look: Look) -> Vec<(Part, Paint)> {
        PARTS.iter().map(|p| (p.0, paint(PartTag { is_short: true, ..part_tag(p.0, look) }))).collect()
    }

    #[test]
    fn every_part_stays_on_the_slide_and_clear_of_the_others() {
        for look in Look::ALL {
            let parts = all(look);
            for (i, (part, p)) in parts.iter().enumerate() {
                let r = &p.at;
                assert!(r.left >= 20.0 && r.top >= 6.0 && r.left + r.width <= 940.0 && r.top + r.height <= 532.0, "{look:?} {part:?}: {r:?}");
                // These point at something in the middle of the slide.
                let points = |p: &Part| matches!(p, Part::Callout | Part::Marker | Part::Frame | Part::Oval);
                for (other, q) in parts[i + 1..].iter().filter(|(o, _)| !points(o) && !points(part)) {
                    assert!(apart(r, &q.at), "{look:?}: {part:?} {r:?} on {other:?} {:?}", q.at);
                }
            }
        }
    }

    #[test]
    fn every_text_can_be_read() {
        for look in Look::ALL {
            let s = look.style();
            for (part, p) in all(look) {
                assert!(p.size_pt >= 10.0, "{look:?} {part:?}");
                let contrast = contrast_ratio(p.text_rgb, p.fill.unwrap_or(s.ground));
                assert!(contrast >= 4.5, "{look:?} {part:?}: {contrast:.1}");
                let sample = PARTS.iter().find(|s| s.0 == part).unwrap().3;
                assert!(sample.split('\r').count() as f64 * p.size_pt * 1.2 <= p.at.height + 0.1, "{look:?} {part:?} is too low");
            }
            for (size, rgb, _) in column_texts(s) {
                assert!(size >= 13.0 && contrast_ratio(rgb, s.tile[0]) >= 4.4, "{look:?}: {rgb:06X} in the takeaway column");
            }
        }
    }

    /// See the approved drawings of the themes.
    #[test]
    fn a_slide_is_drawn_as_approved() {
        let of = |part, look| paint(part_tag(part, look));
        let title = of(Part::Title, Look::GARNET);
        assert_eq!((title.font.as_str(), title.size_pt, title.at.left, title.line), ("Bell MT", 36.0, 44.0, None));
        let column = of(Part::TakeawayColumn, Look::HOUSE);
        assert_eq!((column.at, column.fill), (RectPt { left: 664.0, top: 148.0, width: 252.0, height: 340.0 }, Some(0x12263F)));
        assert_eq!(column_texts(Look::HOUSE.style())[0], (52.0, 0x4FE0CB, "Aptos SemiBold"));
        assert_eq!(column_texts(Look::GARNET.style())[0], (58.0, 0x6E1030, "Bell MT"));
        assert_eq!(of(Part::Sticker, Look::FOREST).fill, Some(0xCDF564));
    }

    #[test]
    fn every_text_of_the_column_is_found_again_and_keeps_only_what_was_changed_by_hand() {
        let slate = column_texts(Look::SLATE.style());
        for s in Look::ALL.map(Look::style) {
            let texts = column_texts(s);
            for (i, (size, rgb, font)) in texts.into_iter().enumerate() {
                let (_, new_rgb, new_font) = slate[i];
                assert_eq!(run_repaint(&texts, &slate, size, rgb, font), (i, Some(new_rgb), Some(new_font)), "{}", s.name);
                // The tile under it changes too: a size or a font of one's own must not keep the old color.
                // Two that had one color and one font cannot be told apart then.
                let alike: Vec<u32> = (0..4).filter(|j| (texts[*j].1, texts[*j].2) == (rgb, font)).map(|j| slate[j].1).collect();
                assert!(run_repaint(&texts, &slate, size * 1.5, rgb, font).1.is_some_and(|new| alike.contains(&new)), "{} {i}", s.name);
                assert_eq!(run_repaint(&texts, &slate, size, rgb, "Comic Sans MS"), (i, Some(new_rgb), None), "{}", s.name);
                assert_eq!(run_repaint(&texts, &slate, size, rgb ^ 0x101010, font), (i, None, Some(new_font)), "{}", s.name);
            }
        }
    }

    #[test]
    fn a_change_of_look_keeps_what_was_changed_by_hand() {
        let of = |look| paint(part_tag(Part::TakeawayBox, look));
        let (was, now) = (of(Look::DEEP_BLUE), of(Look::CRIMSON));
        assert_eq!(repaint(&was, &was, &now), now, "nothing was touched");

        // PowerPoint stores places a little differently.
        let stored = Paint { at: RectPt { left: was.at.left + 0.03, ..was.at }, ..was.clone() };
        assert_eq!(repaint(&stored, &was, &now), now);

        let moved = RectPt { top: 300.0, ..was.at };
        let live = Paint { at: moved, fill: Some(0x123456), ..was.clone() };
        // The color of the text goes with the fill, or it could not be read any more.
        assert_eq!(repaint(&live, &was, &now), Paint { at: moved, fill: Some(0x123456), text_rgb: was.text_rgb, ..now.clone() });

        // Two fonts and two sizes in one box: PowerPoint names neither.
        let mixed = Paint { font: String::new(), size_pt: f64::NAN, ..was.clone() };
        let new = repaint(&mixed, &was, &now);
        assert!(new.font.is_empty() && new.size_pt.is_nan() && new.fill == now.fill);
    }

    #[test]
    fn a_heading_goes_above_the_selection_or_into_a_free_half() {
        let at = |left, top, width, height| RectPt { left, top, width, height };
        let first = paint(part_tag(Part::Heading, Look::CRIMSON)).at;
        let picked = [at(100.0, 200.0, 50.0, 80.0), at(300.0, 180.0, 60.0, 40.0)];
        assert_eq!(heading_place(first, &picked, &picked), at(100.0, 180.0 - first.height - 4.0, 260.0, first.height));
        assert_eq!(heading_place(first, &[at(100.0, 10.0, 50.0, 80.0)], &[]), first, "no room above");
        assert_eq!(heading_place(first, &[], &picked), first);
        let second = heading_place(first, &[], &[first]);
        assert!(apart(&first, &second) && second.left + second.width <= 936.0, "{second:?}");
        assert_eq!(heading_place(first, &[], &[at(36.0, 134.0, 432.0, 360.0)]), second, "a chart with a title of its own");
        assert_eq!(heading_place(first, &[], &[at(0.0, 0.0, 960.0, 540.0)]), first, "a picture behind everything");
    }

    #[test]
    fn a_new_marker_takes_the_next_free_number() {
        assert_eq!([next_free(&[]), next_free(&[1, 2]), next_free(&[2, 3]), next_free(&[3, 1])], [1, 3, 1, 2]);
    }

    #[test]
    fn a_frame_and_an_oval_go_around_the_selection_and_a_marker_to_its_corner() {
        let at = |left, top, width, height| RectPt { left, top, width, height };
        let picked = [at(100.0, 200.0, 50.0, 80.0), at(300.0, 180.0, 60.0, 40.0)];
        let new = at(0.0, 0.0, 22.0, 22.0);
        let around = |part, picked: &[RectPt]| around(part, new, picked, (960.0, 540.0));
        assert_eq!(around(Part::Frame, &picked), Some(at(92.0, 172.0, 276.0, 116.0)));
        assert_eq!(around(Part::Marker, &picked), Some(at(89.0, 169.0, 22.0, 22.0)));
        assert_eq!(around(Part::Marker, &[at(0.0, 0.0, 50.0, 50.0)]), Some(new), "not off the slide");
        assert_eq!(around(Part::Frame, &[]), None);
    }

    #[test]
    fn a_frame_and_an_oval_are_dashed_in_the_accent_color_with_nothing_inside() {
        for (look, part) in Look::ALL.into_iter().flat_map(|l| [Part::Frame, Part::Oval].map(|p| (l, p))) {
            let p = paint(part_tag(part, look));
            assert_eq!((p.fill, p.line.map(|l| l.0)), (None, Some(look.style().accent)), "{look:?} {part:?}");
        }
        for look in Look::ALL {
            assert_eq!(paint(part_tag(Part::Marker, look)).fill, Some(look.style().accent));
        }
    }

    #[test]
    fn every_text_of_a_card_can_be_read_and_is_found_again_in_every_theme() {
        for (look, part) in Look::ALL.into_iter().flat_map(|l| [Part::Card, Part::Row, Part::KeyFigure].map(|p| (l, p))) {
            let (s, p) = (look.style(), paint(part_tag(part, look)));
            assert_eq!(p.fill, Some(s.card), "{look:?} {part:?}");
            let texts = card_texts(part, s);
            for (i, (size, rgb, font)) in texts.into_iter().enumerate() {
                assert!(size >= 13.0 && contrast_ratio(rgb, s.card) >= 4.5, "{look:?} {part:?}: {rgb:06X}");
                assert_eq!(run_repaint(&texts, &texts, size, rgb, font), (i, Some(rgb), Some(font)), "{look:?} {part:?}");
                assert_eq!(run_repaint(&texts, &texts, size * 1.6, rgb, font).1, Some(rgb));
            }
        }
    }

    #[test]
    fn on_a_slide_of_another_color_tiles_and_texts_stay_visible_and_are_still_known_as_ours() {
        const WHITE: u32 = 0xFFFFFF;
        let of = |part, look: Look, ground| on_ground(paint(part_tag(part, look)), look.style(), ground);
        for look in [Look::HOUSE, Look::FOREST] {
            assert_eq!((look.style().card, of(Part::Card, look, Some(WHITE)).fill), (WHITE, Some(look.style().ground)), "{look:?}");
        }
        assert_eq!(of(Part::Card, Look::SLATE, Some(WHITE)).fill, Some(Look::SLATE.style().card));
        for (part, look) in [Part::Title, Part::Source, Part::Subtitle, Part::Heading].into_iter().flat_map(|p| Look::ALL.map(|l| (p, l))) {
            assert!(contrast_ratio(of(part, look, Some(WHITE)).text_rgb, WHITE) >= 4.5, "{look:?} {part:?}");
            assert_eq!(of(part, look, None), paint(part_tag(part, look)), "{look:?} {part:?}");
        }
        for part in [Part::Card, Part::Title] {
            let (was, now) = (of(part, Look::HOUSE, Some(WHITE)), of(part, Look::SLATE, Some(WHITE)));
            assert_eq!(repaint(&was, &was, &now), now, "{part:?}");
        }
    }

    #[test]
    fn a_new_mark_does_not_take_one_of_its_own_kind_as_its_target() {
        let shape = |shape_id: u32, tags: Vec<(String, String)>| ShapeSnapshot { shape_id, tags: tags.into_iter().collect(), ..snapshot() };
        let mark = |part| vec![(TAG_PART.to_string(), serde_json::to_string(&part_tag(part, Look::HOUSE)).unwrap())];
        let shapes = [shape(1, mark(Part::Frame)), shape(2, mark(Part::Marker)), shape(3, Vec::new())];
        assert_eq!(others(&shapes, &[1, 2, 3], Part::Frame), [2, 3]);
        assert!(others(&shapes, &[2], Part::Marker).is_empty());
    }

    #[test]
    fn a_new_source_line_goes_above_the_small_texts_at_the_edge() {
        let line = RectPt { left: 40.0, top: 496.0, width: 880.0, height: 28.0 };
        let text = |left, top, width, height| ShapeSnapshot { has_text: true, bounds_pt: RectPt { left, top, width, height }, ..snapshot() };
        let top = |shapes: &[ShapeSnapshot]| above_small_texts(line, shapes).top;
        assert_eq!(top(&[]), 496.0);
        assert_eq!(top(&[text(60.0, 500.0, 600.0, 22.0)]), 472.0);
        assert_eq!(top(&[text(60.0, 460.0, 600.0, 22.0), text(60.0, 500.0, 600.0, 22.0)]), 432.0, "also above the next one");
        assert_eq!(top(&[text(921.0, 500.0, 30.0, 22.0)]), 496.0, "the number of the slide is beside it");
        assert_eq!(top(&[text(60.0, 140.0, 600.0, 370.0)]), 496.0, "a large text ends there, it is no footer");
        let tagged = |key: &str| ShapeSnapshot { tags: vec![(key.into(), "1".into())], ..text(60.0, 500.0, 600.0, 22.0) };
        assert_eq!([top(&[tagged("CC_SHAPE_ID")]), top(&[tagged("CC_CITE")])], [496.0, 472.0], "a label of a chart, and a cited footer");
        assert_eq!(top(&[ShapeSnapshot { has_text: false, ..text(60.0, 500.0, 600.0, 22.0) }]), 496.0);
    }

    #[test]
    fn a_frame_stays_on_the_slide_and_an_oval_goes_around_and_not_through() {
        let at = |left, top, width, height| RectPt { left, top, width, height };
        let new = at(0.0, 0.0, 22.0, 22.0);
        let around = |part, picked| around(part, new, &[picked], (960.0, 540.0)).unwrap();
        assert_eq!(around(Part::Frame, at(0.0, 500.0, 960.0, 40.0)), at(0.0, 492.0, 960.0, 48.0));
        let oval = around(Part::Oval, at(400.0, 200.0, 84.0, 34.0));
        assert!((oval.width - 141.0).abs() < 0.5 && (oval.height - 70.5).abs() < 0.5, "{oval:?}");
        assert!((oval.left + oval.width / 2.0 - 442.0).abs() < 0.01 && (oval.top + oval.height / 2.0 - 217.0).abs() < 0.01, "{oval:?}");
        let wide = around(Part::Oval, at(10.0, 10.0, 900.0, 500.0));
        assert_eq!(wide, at(0.0, 0.0, 960.0, 540.0));
    }

    #[test]
    fn a_takeaway_box_ends_before_a_column_and_our_pieces_make_room_for_it() {
        let at = |left, top, width, height| RectPt { left, top, width, height };
        let new = at(44.0, 440.0, 608.0, 48.0);
        assert_eq!(box_width(new, 916.0 - 274.0), 586.0);
        assert_eq!(box_width(new, 60.0), 608.0, "a column moved to the left");
        assert_eq!(squeeze(&[at(44.0, 140.0, 500.0, 346.0)], 428.0), [at(44.0, 140.0, 500.0, 288.0)]);
        // Three rows with 10 between them: the gaps stay, the rows get equally lower.
        let rows = squeeze(&[at(44.0, 140.0, 872.0, 100.0), at(44.0, 250.0, 872.0, 100.0), at(44.0, 360.0, 872.0, 100.0)], 400.0);
        assert_eq!(rows, [at(44.0, 140.0, 872.0, 80.0), at(44.0, 230.0, 872.0, 80.0), at(44.0, 320.0, 872.0, 80.0)]);
        // The cells of a table row lie over each other.
        let cells = squeeze(&[at(44.0, 140.0, 300.0, 100.0), at(300.0, 140.0, 300.0, 100.0)], 190.0);
        assert_eq!(cells, [at(44.0, 140.0, 300.0, 50.0), at(300.0, 140.0, 300.0, 50.0)]);
        let fits = [at(44.0, 140.0, 500.0, 200.0)];
        assert_eq!(squeeze(&fits, 428.0), fits);
        let cell = |json: &str| serde_json::from_str::<Cell>(json).unwrap();
        let row = cell(r#"{"grid":"g1","kind":"boxes","place":[0,0],"want":[90,80],"at":[[44,90],[200,80]]}"#);
        let lower = lowered(row, at(44.0, 200.0, 90.0, 80.0), &at(44.0, 190.0, 90.0, 40.0));
        assert_eq!((lower.want, lower.at), ([90.0, 40.0], [(44.0, 90.0), (190.0, 40.0)]));
        let low = [at(44.0, 420.0, 500.0, 66.0)];
        assert_eq!(squeeze(&low, 428.0), low, "nothing would be left of it");
    }

    fn snapshot() -> ShapeSnapshot {
        ShapeSnapshot {
            shape_id: 0,
            name: String::new(),
            bounds_pt: RectPt { left: 0.0, top: 0.0, width: 1.0, height: 1.0 },
            z_order: 0,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: false,
            text: None,
            tags: Default::default(),
        }
    }

    #[test]
    fn a_click_on_a_part_of_a_chart_stands_for_the_chart() {
        let shape = |shape_id: u32, tags: &[(&str, &str)]| ShapeSnapshot {
            shape_id,
            name: String::new(),
            bounds_pt: RectPt { left: 100.0 * f64::from(shape_id), top: 200.0, width: 50.0, height: 50.0 },
            z_order: 0,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: false,
            text: None,
            tags: tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        };
        let shapes = [shape(1, &[(TAG_ELEMENT_ID, "chart_1")]), shape(2, &[(TAG_ELEMENT_ID, "gone")]), shape(3, &[]), shape(4, &[])];
        let chart = RectPt { left: 60.0, top: 90.0, width: 600.0, height: 300.0 };
        assert_eq!(picked(&shapes, &[1, 2, 3], &[("chart_1".into(), chart)]), [chart, shapes[1].bounds_pt, shapes[2].bounds_pt]);
    }

    #[test]
    fn the_boxes_hide_what_is_behind_them() {
        for (look, part) in Look::ALL.into_iter().flat_map(|l| [Part::Callout, Part::TakeawayBox, Part::TakeawayColumn].map(|p| (l, p))) {
            assert!(paint(part_tag(part, look)).fill.is_some(), "{look:?} {part:?}");
        }
    }

    #[test]
    fn a_part_of_a_newer_version_is_left_alone() {
        let known = part_tag(Part::Source, Look::FOREST);
        let json = serde_json::to_string(&known).unwrap();
        assert_eq!(serde_json::from_str::<PartTag>(&json).unwrap(), known);
        for json in [r#"{"part":"legend","look":"forest"}"#, "rubbish"] {
            assert!(serde_json::from_str::<PartTag>(json).is_err(), "{json}");
        }
        let tag: PartTag = serde_json::from_str(r#"{"part":"source","look":"ocean"}"#).unwrap();
        assert!(!tag.look.is_known(), "a theme that is not here is not repainted");
    }
}
