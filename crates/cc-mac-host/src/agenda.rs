//! The agenda slide: every section and sub-section with the page it starts on. What the list says comes from the deck,
//! this is how it looks.

use super::*;
use crate::parts::{Part, PartTag};
use cc_charts::palette::readable_on;

/// What an agenda says before there are sections: topics to type over.
pub(super) const SAMPLE: &str = "First topic\rSecond topic\rThird topic";
/// In the tag of a list with topics that are not sections, in place of their levels.
pub(super) const TOPICS: &str = "-";
const MSO_TAB_RIGHT: i32 = 3;
const PP_BULLET_NUMBERED: i32 = 2;
/// 1, 2, 3 without a dot.
const PP_BULLET_ARABIC_PLAIN: i32 = 13;

/// The name in a line of a list, without the page behind it.
fn name_in(line: &str) -> String {
    let name = line.rsplit_once('\t').filter(|(_, page)| page.trim().chars().all(|c| c.is_ascii_digit())).map_or(line, |(name, _)| name);
    name.replace('\u{b}', " ").trim().to_string()
}

pub(super) fn names_in(list: &str) -> Vec<String> {
    list.split('\r').map(name_in).collect()
}

/// Where the title and the list stand on a slide of this size.
fn places((width, height): (f64, f64)) -> [RectPt; 2] {
    let (x, y) = (width / 960.0, height / 540.0);
    [(44.0, 50.0, 268.0, 76.0), (336.0, 56.0, 580.0, 430.0)].map(|(l, t, w, h)| RectPt { left: l * x, top: t * y, width: w * x, height: h * y })
}

/// How large the text of a line is in a list where sections have this size.
fn text_size(size: f64, level: u8) -> f64 {
    if level == 0 { size } else { (size * 0.75).round() }
}

/// Room for the numbers on the left, and for the pages on the right.
fn indent(size: f64) -> f64 {
    2.0 * size
}

/// Sub-sections stand close to their section.
fn space_after(size: f64, next: Option<u8>) -> f64 {
    size * next.map_or(0.0, |level| if level == 0 { 0.8 } else { 0.35 })
}

/// How high the list gets. `lines` are the levels and how many letters the names have.
fn list_height(lines: &[(u8, usize)], size: f64, width: f64) -> f64 {
    let nexts = lines.iter().skip(1).map(|line| Some(line.0)).chain([None]);
    let height = |((level, letters), next): (&(u8, usize), Option<u8>)| {
        let text = text_size(size, *level);
        let rows = (*letters as f64 * text * 0.55 / (width - 2.0 * indent(size))).ceil().max(1.0);
        rows * text * 1.2 + space_after(size, next)
    };
    lines.iter().zip(nexts).map(height).sum()
}

/// The largest size of the sections, from `most` down, that lets the whole list stand in its box.
// lean: never under 8 pt, which is enough for about 27 sections; more run out of the box.
fn list_size(lines: &[(u8, usize)], width: f64, height: f64, most: f64) -> f64 {
    let sizes = (16..=(most * 2.0) as i32).rev().map(|half| f64::from(half) / 2.0);
    sizes.into_iter().find(|size| list_height(lines, *size, width) <= height).unwrap_or(8.0)
}

/// The look of a piece of text. `None` where PowerPoint finds two in it, or where nothing is to be changed.
#[derive(Debug, Clone, Default, PartialEq)]
struct Ink {
    font: Option<String>,
    size: Option<f64>,
    rgb: Option<u32>,
    is_bold: Option<bool>,
}

/// The name and the page of a line, on a slide of this color.
fn inks(s: &Style, level: u8, size: f64, ground: u32) -> [Ink; 2] {
    let (font, rgb) = if level == 0 { (&s.font_strong, s.ink) } else { (&s.font, s.soft) };
    [(font, rgb, level == 0 && *font == s.font), (&s.font_numbers, s.soft, false)].map(|(font, rgb, is_bold)| Ink {
        font: Some(font.clone()),
        size: Some(text_size(size, level)),
        rgb: Some(readable_on(rgb, ground)),
        is_bold: Some(is_bold),
    })
}

/// What a piece gets: the new look where it was as we had painted it. What was changed by hand stays.
fn next_ink(live: &Ink, was: &Ink, now: &Ink, is_same_text: bool) -> Ink {
    // A new text takes one look for all of it, so what somebody chose has to be written once more.
    fn next<T: Clone + PartialEq>(live: &Option<T>, was: &Option<T>, now: &Option<T>, is_same_text: bool) -> Option<T> {
        match live {
            _ if live == was => now.clone(),
            _ if is_same_text => None,
            None => now.clone(),
            _ => live.clone(),
        }
    }
    Ink {
        font: next(&live.font, &was.font, &now.font, is_same_text),
        size: next(&live.size, &was.size, &now.size, is_same_text),
        rgb: next(&live.rgb, &was.rgb, &now.rgb, is_same_text),
        is_bold: next(&live.is_bold, &was.is_bold, &now.is_bold, is_same_text),
    }
}

/// Where the name and the page stand in a line, as PowerPoint counts letters: the first one and how many.
fn pieces_of(line: &str) -> [(usize, usize); 2] {
    let letters = |text: &str| text.encode_utf16().count();
    let name = line.rsplit_once('\t').map_or(line, |(name, _)| name);
    [(1, letters(name)), (letters(name) + 1, letters(line) - letters(name))]
}

/// The number of a section in the list. PowerPoint starts again at 1 after every sub-section.
fn number_of(lines: &[(u8, usize)], line: usize) -> i32 {
    lines[..=line].iter().filter(|(level, _)| *level == 0).count() as i32
}

fn level_at(levels: &str, line: usize) -> u8 {
    levels.as_bytes().get(line).map_or(0, |level| level.saturating_sub(b'0'))
}

impl MacPowerPointHost {
    /// Puts the agenda behind the active slide, or shows the one that is there: it is always up to date, and every section
    /// slide has the list too.
    pub(crate) fn insert_agenda(&self) -> Result<(), HostError> {
        self.show_slide_pane()?;
        let deck = self.read_deck()?;
        if let Some(there) = deck.agendas.first() {
            self.go_to_slide(*there)?;
            let slide = self.find_slide_by_id(*there)?;
            let has_topics = self.spots_on(*there, &slide)?.iter().any(|(spot, _)| spot.field == Field::Contents && spot.look.starts_with(TOPICS) && spot.text != SAMPLE);
            note(if has_topics && deck.slides.iter().any(|(_, chapter)| chapter.is_some()) {
                "This agenda has topics you typed. Delete the slide and press Agenda again for one that follows your sections."
            } else {
                "This is your agenda. It follows your sections by itself."
            });
            return Ok(());
        }
        let active = self.active_slide()?;
        let ops = self.app.ops();
        self.edit_step(|| {
            self.settle_deck()?;
            let look = self.deck_look();
            let at = active.get_i32("SlideIndex")? + 1;
            let args = [ComVariant::from_i32(at, ops), ComVariant::from_dispatch(&self.title_only_layout(&active)?)];
            let slide = dispatch(self.active_presentation()?.get_dispatch("Slides")?.call_method("AddSlide", &args)?, "Slides.AddSlide")?;
            let id = slide.get_u32("SlideID")?;
            self.set_tag(&slide, TAG_CHAPTER, AGENDA_SLIDE)?;
            let [title_at, list_at] = places(self.active_slide_transform()?.slide_size_pt);
            let tag = PartTag { part: Part::Title, look, is_short: false, ground: None };
            self.add_part(&slide, tag, &Paint { at: title_at, ..self.paint_here(tag)? }, Some("Agenda"))?;
            let list = self.add_field(&slide, Field::Contents)?;
            self.lay_box(&list, MSO_ANCHOR_TOP)?;
            self.put_bounds(&list, &list_at)?;
            let deck = self.read_deck()?;
            let (text, levels) = deck.text(Field::Contents, id).unwrap_or_default();
            self.write_contents(&deck, &slide, &list, "", &text, &levels, look)?;
            // The sections now have an agenda to lead back to.
            self.write_deck()?;
            self.go_to_slide(id)
        })?;
        self.look_at_deck(&self.selection_snapshot()?)?;
        Ok(())
    }

    /// Writes the list of the agenda slide in this theme. `was` is its look in the tag, empty for a new one.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn write_contents(&self, deck: &Deck, slide: &ComDispatch, list: &ComDispatch, was: &str, text: &str, levels: &str, look: Look) -> Result<(), HostError> {
        let ops = self.app.ops();
        let piece = |of: &ComDispatch, what: &str, from: usize, count: usize| dispatch(of.call_get_with_args(what, &[from, count].map(|v| ComVariant::from_i32(v as i32, ops)))?, what);
        // In the older TextFrame what is written to one paragraph can land in another one, or nowhere.
        let whole = || list.get_dispatch("TextFrame2")?.get_dispatch("TextRange");
        let range = whole()?;
        let live = range.get_string("Text")?;
        let style = look.style();
        let ground = self.slide_rgb(slide).unwrap_or(style.ground);
        let mut old = was.split(' ');
        let old = old.next().zip(old.next().and_then(|size| size.parse::<f64>().ok())).zip(old.next().map(|id| Look::from_id(id).style()));
        let mut before = Vec::new();
        if let Some(((levels, size), style_was)) = old {
            // A slide in the color of the new theme had that of the old one before.
            let ground = if ground == style.ground { style_was.ground } else { ground };
            for (i, line) in live.split('\r').enumerate() {
                let paragraph = piece(&range, "Paragraphs", i + 1, 1)?;
                let read = |(from, count): (usize, usize)| if count > 0 { self.read_ink(&piece(&paragraph, "Characters", from, count)?) } else { Ok(Ink::default()) };
                let [name, page] = pieces_of(line);
                before.push((name_in(line), [read(name)?, read(page)?], inks(style_was, level_at(levels, i), size, ground)));
            }
        }
        let is_same_text = live == text;
        if !is_same_text {
            self.set_shape_text(list, text)?;
        }
        // A range from before the text changed can no longer be written to.
        let range = whole()?;
        let (width, height) = (list.get_f64("Width")?, list.get_f64("Height")?);
        let lines: Vec<(u8, usize)> = text.split('\r').enumerate().map(|(i, line)| (level_at(levels, i), name_in(line).chars().count())).collect();
        let size = list_size(&lines, width, height, 24.0 * self.active_slide_transform()?.slide_size_pt.1 / 540.0);
        for (i, line) in text.split('\r').enumerate() {
            let paragraph = piece(&range, "Paragraphs", i + 1, 1)?;
            let format = paragraph.get_dispatch("ParagraphFormat")?;
            let level = lines[i].0;
            let bullet = format.get_dispatch("Bullet")?;
            if !is_same_text || old.is_none_or(|((was, _), _)| was != levels) {
                format.put_prop("IndentLevel", ComVariant::from_i32(i32::from(level) + 1, ops))?;
                bullet.put_prop("Visible", ComVariant::from_i32(-i32::from(level == 0), ops))?;
                if level == 0 {
                    for (name, value) in [("Type", PP_BULLET_NUMBERED), ("Style", PP_BULLET_ARABIC_PLAIN), ("StartValue", number_of(&lines, i)), ("UseTextColor", 0), ("UseTextFont", 0)] {
                        bullet.put_prop(name, ComVariant::from_i32(value, ops))?;
                    }
                }
                let stops = format.get_dispatch("TabStops")?;
                if stops.get_i32("Count")? == 0 {
                    stops.call_method("Add", &[ComVariant::from_i32(MSO_TAB_RIGHT, ops), ComVariant::from_f32(width as f32, ops)])?;
                } else {
                    dispatch(stops.call_get_with_args("Item", &[ComVariant::from_i32(1, ops)])?, "TabStops.Item")?.put_prop("Position", ComVariant::from_f32(width as f32, ops))?;
                }
            }
            let first = if level == 0 { -indent(size) } else { 0.0 };
            for (name, value) in [("LeftIndent", indent(size)), ("FirstLineIndent", first), ("SpaceAfter", space_after(size, lines.get(i + 1).map(|line| line.0)))] {
                format.put_prop(name, ComVariant::from_f32(value as f32, ops))?;
            }
            if level == 0 && bullet.get_i32("Visible")? != 0 {
                let font = bullet.get_dispatch("Font")?;
                font.put_prop("Name", ComVariant::from_str(&style.font_numbers, ops))?;
                font.get_dispatch("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(readable_on(style.accent, ground)), ops))?;
            }
            let same_line = before.get(i).filter(|_| before.len() == lines.len());
            let before = before.iter().find(|(name, ..)| *name == name_in(line)).or(same_line);
            for (part, now) in inks(style, level, size, ground).iter().enumerate() {
                let (from, count) = pieces_of(line)[part];
                if count > 0 {
                    let (live, was) = before.map(|(_, live, was)| (live[part].clone(), was[part].clone())).unwrap_or_default();
                    self.write_ink(&piece(&paragraph, "Characters", from, count)?, &next_ink(&live, &was, now, is_same_text))?;
                }
            }
        }
        if levels != TOPICS {
            self.link_lines(deck, list, ground)?;
        }
        self.set_tag(list, TAG_FIELD, &write_tag(Field::Contents, &format!("{levels} {size} {} {}", look.id(), deck.links())))
    }

    /// Leads each line of an agenda to its section slide. Only the page and the room before it are the link: PowerPoint
    /// underlines every link in a text, so the line gets the color of the slide, and that would cut a "g" in two.
    pub(super) fn link_lines(&self, deck: &Deck, list: &ComDispatch, ground: u32) -> Result<(), HostError> {
        let ops = self.app.ops();
        let slides = (1..).zip(&deck.slides).filter_map(|(at, (id, chapter))| Some((id, at, &chapter.as_ref()?.name)));
        for (i, (id, at, name)) in (1..).zip(slides) {
            // Only the older TextFrame has links, and only the newer one has a color for the line.
            let page = |frame: &str| -> Result<ComDispatch, HostError> {
                let piece = |of: &ComDispatch, what: &str, from: usize, count: usize| dispatch(of.call_get_with_args(what, &[from, count].map(|v| ComVariant::from_i32(v as i32, ops)))?, what);
                let line = piece(&list.get_dispatch(frame)?.get_dispatch("TextRange")?, "Paragraphs", i, 1)?;
                let [_, (from, count)] = pieces_of(line.get_string("Text")?.trim_end_matches('\r'));
                piece(&line, "Characters", from, count)
            };
            let color = |of: &str| page("TextFrame2")?.get_dispatch("Font")?.get_dispatch(of);
            let ink = color("Fill")?.get_dispatch("ForeColor")?.get_u32("RGB")?;
            self.link(&page("TextFrame")?, Some((*id, at, name)))?;
            // A new link takes the color of links.
            color("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(ink, ops))?;
            color("UnderlineColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(ground), ops))?;
        }
        Ok(())
    }

    /// Leads the number and the list of a section slide back to the agenda, if there is one.
    pub(super) fn link_back(&self, deck: &Deck, slide: &ComDispatch) -> Result<(), HostError> {
        let agenda = deck.agendas.first().and_then(|id| Some((*id, deck.slides.iter().position(|(slide, _)| slide == id)? + 1, "Agenda")));
        for (spot, shape) in self.spots_on(0, slide)? {
            if matches!(spot.field, Field::Number | Field::Agenda | Field::Siblings) {
                self.link(&shape, agenda)?;
            }
        }
        Ok(())
    }

    /// Makes a shape or a text lead to a slide while presenting: its id, its place and its name. `None` takes the link away.
    fn link(&self, from: &ComDispatch, to: Option<(u32, usize, &str)>) -> Result<(), HostError> {
        let ops = self.app.ops();
        const ON_CLICK: i32 = 1;
        const NO_ACTION: i32 = 0;
        let click = dispatch(from.call_get_with_args("ActionSettings", &[ComVariant::from_i32(ON_CLICK, ops)])?, "ActionSettings")?;
        match to {
            Some((id, at, name)) => click.get_dispatch("Hyperlink")?.put_prop("SubAddress", ComVariant::from_str(&format!("{id},{at},{name}"), ops)),
            None if click.get_i32("Action")? != NO_ACTION => click.put_prop("Action", ComVariant::from_i32(NO_ACTION, ops)),
            None => Ok(()),
        }
    }

    fn read_ink(&self, text: &ComDispatch) -> Result<Ink, HostError> {
        let font = text.get_dispatch("Font")?;
        Ok(Ink {
            font: Some(font.get_string("Name")?).filter(|name| !name.is_empty()),
            size: Some(font.get_f64("Size")?).filter(|size| *size > 0.0),
            rgb: Some(ole_color_to_rgb(font.get_dispatch("Fill")?.get_dispatch("ForeColor")?.get_u32("RGB")?)),
            is_bold: Some(font.get_i32("Bold")?).filter(|on| [0, -1].contains(on)).map(|on| on != 0),
        })
    }

    fn write_ink(&self, text: &ComDispatch, ink: &Ink) -> Result<(), HostError> {
        let ops = self.app.ops();
        let font = text.get_dispatch("Font")?;
        if let Some(name) = &ink.font {
            font.put_prop("Name", ComVariant::from_str(name, ops))?;
        }
        if let Some(size) = ink.size {
            font.put_prop("Size", ComVariant::from_f32(size as f32, ops))?;
        }
        if let Some(rgb) = ink.rgb {
            font.get_dispatch("Fill")?.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
        }
        if let Some(is_bold) = ink.is_bold {
            font.put_prop("Bold", ComVariant::from_i32(-i32::from(is_bold), ops))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_charts::palette::contrast_ratio;

    const SLIDES: [(f64, f64); 3] = [(960.0, 540.0), (720.0, 405.0), (720.0, 540.0)];

    #[test]
    fn a_line_of_a_list_holds_a_name_and_maybe_a_page() {
        assert_eq!(name_in("Market\t12"), "Market");
        assert_eq!(name_in(" Where we\u{b}invest \t3"), "Where we invest");
        assert_eq!(name_in("Market"), "Market", "the page was deleted, or there never was one");
        assert_eq!(name_in("Plan\tB"), "Plan\tB", "that is no page");
    }

    #[test]
    fn numbers_go_on_after_sub_sections() {
        let lines = [(0, 5), (1, 5), (1, 5), (0, 5), (0, 5)];
        assert_eq!([0, 3, 4].map(|i| number_of(&lines, i)), [1, 2, 3]);
    }

    #[test]
    fn two_to_twelve_lines_stand_in_the_box_and_can_be_read_from_afar() {
        for slide in SLIDES {
            let [title, list] = places(slide);
            assert!(title.left + title.width < list.left && list.left + list.width <= slide.0 && list.top + list.height <= slide.1 - 40.0);
            let k = slide.1 / 540.0;
            for count in 2..=12 {
                for every in [1, 2, 4] {
                    // Every second or fourth one is a section, the others are sub-sections. Then a name so long that it wraps.
                    let mut lines: Vec<(u8, usize)> = (0..count).map(|i| (u8::from(i % every != 0), 24)).collect();
                    let size = list_size(&lines, list.width, list.height, 24.0 * k);
                    assert!(size >= 17.0 * k, "{count} lines on {slide:?}: {size}");
                    assert!(list_height(&lines, size, list.width) <= list.height);
                    lines[1].1 = 90;
                    let long = list_size(&lines, list.width, list.height, 24.0 * k);
                    assert!(long <= size && long >= 14.0 * k && list_height(&lines, long, list.width) <= list.height, "{count} lines on {slide:?}: {long}");
                }
            }
        }
        let [_, list] = places(SLIDES[0]);
        assert_eq!(list_size(&[(0, 9); 4], list.width, list.height, 24.0), 24.0, "a short one is not blown up");
        assert!(list_height(&[(0, 9), (0, 90)], 24.0, list.width) > list_height(&[(0, 9), (0, 9)], 24.0, list.width), "a long name takes two lines");
        let (near, far) = (space_after(20.0, Some(1)), space_after(20.0, Some(0)));
        assert!(0.0 < near && near < far && space_after(20.0, None) == 0.0, "sub-sections stand close to their section");
    }

    #[test]
    fn sections_stand_out_and_everything_can_be_read_in_every_theme() {
        for s in Look::ALL.map(Look::style) {
            for ground in [s.ground, 0xFFFFFF, 0x101010] {
                let ([name, page], [sub, sub_page]) = (inks(s, 0, 20.0, ground), inks(s, 1, 20.0, ground));
                for ink in [&name, &page, &sub, &sub_page] {
                    assert!(contrast_ratio(ink.rgb.unwrap(), ground) >= 4.5, "{} on {ground:06X}: {ink:?}", s.name);
                }
                assert_eq!((name.font.as_ref(), sub.font.as_ref()), (Some(&s.font_strong), Some(&s.font)));
                assert_eq!(name.is_bold, Some(s.font_strong == s.font), "a theme without a strong cut of its font gets bold");
                assert!(sub.size < name.size && page.font == Some(s.font_numbers.clone()));
            }
            assert_eq!((inks(s, 0, 20.0, s.ground)[0].rgb, inks(s, 1, 20.0, s.ground)[0].rgb), (Some(s.ink), Some(s.soft)));
        }
    }

    #[test]
    fn what_was_changed_by_hand_on_the_agenda_stays() {
        let (house, slate) = (Look::HOUSE.style(), Look::SLATE.style());
        let (was, now) = (&inks(house, 0, 24.0, house.ground)[0], &inks(slate, 0, 20.0, slate.ground)[0]);
        assert_eq!(&next_ink(was, was, now, true), now);
        assert_eq!(&next_ink(was, was, now, false), now);
        let red = Ink { rgb: Some(0xFF0000), ..was.clone() };
        assert_eq!(next_ink(&red, was, now, true), Ink { rgb: None, ..now.clone() }, "it is there already");
        assert_eq!(next_ink(&red, was, now, false), Ink { rgb: Some(0xFF0000), ..now.clone() }, "a new text would lose it");
        let half = Ink { font: None, ..was.clone() };
        assert_eq!(next_ink(&half, was, now, true).font, None, "one word has another font");
        assert_eq!(next_ink(&half, was, now, false).font, now.font);
        assert_eq!(&next_ink(&Ink::default(), &Ink::default(), now, false), now, "a new line");
    }
}
