//! The theme of a deck: which one it is, the color behind its charts, and the colors, fonts and places of its slide
//! master.

use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::parts::{is_near, paint_on, repaint, Paint, Part, PartTag, MARGIN};
use cc_charts::style::{Look, Style};
use cc_office_com::{HostError, RectPt};

/// The first accent of a new, blank deck, in the Office versions of the last years.
const BLANK_ACCENTS: [u32; 4] = [0x4472C4, 0x156082, 0x5B9BD5, 0x4F81BD];
const BLANK_FONTS: [&str; 5] = ["Aptos Display", "Aptos", "Calibri Light", "Calibri", "Arial"];

/// Dark 1, light 1, dark 2, light 2, six accents, link, visited link: the order PowerPoint counts them in.
pub(crate) fn theme_colors(style: &Style) -> [u32; 12] {
    let s = &style.series;
    [style.ink, style.ground, s[0], style.card, s[0], s[1], s[2], s[4], s[5], s[6], style.accent, style.soft]
}

/// Whether the colors of a deck may change with the theme: those of a blank one, and those we gave it. Never those of a
/// template somebody made.
fn may_paint(there: &[u32; 12], was: &Style) -> bool {
    let is_blank = there[..2] == [0, 0xFFFFFF] && BLANK_ACCENTS.contains(&there[4]);
    let ours = theme_colors(was);
    is_blank || (there[0], there[1], there[4]) == (ours[0], ours[1], ours[4])
}

/// The color of a slide, for a chart in this style. `None` for the color of the style itself, or when its texts could
/// not be read on that of the slide: then the chart brings a ground of its own.
fn ground_for(slide_rgb: u32, style: &Style) -> Option<u32> {
    (slide_rgb != style.ground && style.reads_on(slide_rgb)).then_some(slide_rgb)
}

/// Kinds of placeholder: the title, the text and the page number.
const TITLE: i32 = 1;
const TEXT: i32 = 2;
const NUMBER: i32 = 13;

/// The five levels of text, on a slide 540 pt high. Those of a blank deck are nearly as large as our titles.
const TEXT_SIZES: [f64; 5] = [20.0, 18.0, 16.0, 14.0, 14.0];

/// Where a blank deck of the last years has its title, its text and its page number, on a slide of 960 x 540 pt.
fn blank_place(kind: i32) -> Option<RectPt> {
    let at = |left, top, width, height| Some(RectPt { left, top, width, height });
    match kind {
        TITLE => at(66.0, 28.75, 828.0, 104.375),
        TEXT => at(66.0, 143.75, 828.0, 342.625),
        NUMBER => at(678.0, 500.5, 216.0, 28.75),
        _ => None,
    }
}

/// From a slide of 960 x 540 pt to one of this size.
fn on_slide(at: RectPt, slide: (f64, f64)) -> RectPt {
    let (x, y) = (slide.0 / 960.0, slide.1 / 540.0);
    RectPt { left: at.left * x, top: at.top * y, width: at.width * x, height: at.height * y }
}

/// How a placeholder of the slide master looks in the theme `now`. What somebody moved or changed there stays.
fn master_paint(kind: i32, live: &Paint, was: Look, now: Look, slide: (f64, f64)) -> Paint {
    let Some(blank) = blank_place(kind) else { return live.clone() };
    let of = |look| {
        let part = |part| paint_on(PartTag { part, look, is_short: false, ground: None }, slide);
        let at = |left, top, width, height| on_slide(RectPt { left, top, width, height }, slide);
        match kind {
            TITLE => {
                let title = part(Part::Title);
                Paint { at: title.at, size_pt: title.size_pt, is_bold: title.is_bold, ..live.clone() }
            }
            // As high as in the layouts with two columns.
            TEXT => Paint { at: at(MARGIN, 143.75, 960.0 - 2.0 * MARGIN, 342.625), ..live.clone() },
            // Beside the source line, in its size and color.
            _ => {
                let source = part(Part::Source);
                Paint { at: at(960.0 - MARGIN - 80.0, 496.0, 80.0, 28.0), size_pt: source.size_pt, text_rgb: source.text_rgb, ..live.clone() }
            }
        }
    };
    let is_blank = is_near(&live.at, &on_slide(blank, slide));
    repaint(live, &if is_blank { live.clone() } else { of(was) }, &of(now))
}

/// Where a place of another layout goes when the master gets our margins.
fn in_layout(kind: i32, at: RectPt, now: Look, slide: (f64, f64)) -> RectPt {
    let is_like_master = |title: RectPt| (at.top - title.top).abs() < 1.0;
    if kind == TITLE && blank_place(TITLE).is_some_and(|title| is_like_master(on_slide(title, slide))) {
        return paint_on(PartTag { part: Part::Title, look: now, is_short: false, ground: None }, slide).at;
    }
    to_margins(at, slide)
}

fn to_margins(at: RectPt, slide: (f64, f64)) -> RectPt {
    let (margin, was) = (MARGIN * slide.0 / 960.0, 66.0 * slide.0 / 960.0);
    let grow = (slide.0 - 2.0 * margin) / (slide.0 - 2.0 * was);
    RectPt { left: margin + (at.left - was) * grow, width: at.width * grow, ..at }
}

impl MacPowerPointHost {
    /// The theme new charts and slide parts of this deck get.
    pub(crate) fn deck_look(&self) -> Look {
        // Decks from before the themes have a name in there that never was one.
        Some(Look::from_id(&self.settings().active_theme_id)).filter(|look| look.is_known()).unwrap_or_default()
    }

    pub(crate) fn ground_of(&self, slide: &ComDispatch, look: Look) -> Option<u32> {
        ground_for(self.slide_rgb(slide)?, look.style())
    }

    /// Gives the deck itself the colors and fonts of the theme, unless it is made from a template.
    pub(crate) fn paint_deck(&self, was: Look, now: Look) -> Result<(), HostError> {
        let ops = self.app.ops();
        let item = |of: &ComDispatch, method: &str, i: usize| dispatch(of.call_get_with_args(method, &[ComVariant::from_i32(i as i32, ops)])?, method);
        for design in self.items(&self.active_presentation()?.get_dispatch("Designs")?)? {
            let master = design.get_dispatch("SlideMaster")?;
            let theme = master.get_dispatch("Theme")?;
            let colors = theme.get_dispatch("ThemeColorScheme")?;
            let mut there = [0; 12];
            for (i, rgb) in there.iter_mut().enumerate() {
                *rgb = ole_color_to_rgb(item(&colors, "Colors", i + 1)?.get_u32("RGB")?);
            }
            if !may_paint(&there, was.style()) {
                continue;
            }
            for (i, rgb) in theme_colors(now.style()).into_iter().enumerate().filter(|(i, rgb)| there[*i] != *rgb) {
                item(&colors, "Colors", i + 1)?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
            }
            let fonts = theme.get_dispatch("ThemeFontScheme")?;
            let (old, new) = (was.style(), now.style());
            for (kind, was, now) in [("MajorFont", &old.font_title, &new.font_title), ("MinorFont", &old.font, &new.font)] {
                let latin = item(&fonts.get_dispatch(kind)?, "Item", 1)?;
                let there = latin.get_string("Name")?;
                if there != *now && (there == *was || BLANK_FONTS.contains(&there.as_str())) {
                    latin.put_prop("Name", ComVariant::from_str(now, ops))?;
                }
            }
            if self.place_master(&master, was, now)? {
                self.number_slides(&design)?;
            }
        }
        Ok(())
    }

    /// Gives a slide master the title, the margins and the page number of the theme. Tells whether it had none of ours yet.
    fn place_master(&self, master: &ComDispatch, was: Look, now: Look) -> Result<bool, HostError> {
        let ops = self.app.ops();
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        let slide = (setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?);
        let kind = |shape: &ComDispatch| shape.get_dispatch("PlaceholderFormat")?.get_i32("Type");
        let places = |of: &ComDispatch| self.items(&of.get_dispatch("Shapes")?.get_dispatch("Placeholders")?);
        let at = |shape: &ComDispatch| {
            let side = |name| shape.get_f64(name);
            Ok::<RectPt, HostError>(RectPt { left: side("Left")?, top: side("Top")?, width: side("Width")?, height: side("Height")? })
        };
        let (ours, mut others): (Vec<_>, Vec<_>) = places(master)?.into_iter().partition(|shape| kind(shape).is_ok_and(|kind| blank_place(kind).is_some()));
        for layout in self.items(&master.get_dispatch("CustomLayouts")?)?.iter().filter(|layout| self.section_of(layout).is_none()) {
            others.extend(places(layout)?);
        }
        let others = others.into_iter().map(|shape| at(&shape).map(|at| (shape, at))).collect::<Result<Vec<_>, _>>()?;
        let (mut has_margins, mut has_number) = (false, false);
        for shape in ours {
            let kind = kind(&shape)?;
            let live = self.read_paint(&shape)?;
            let new = master_paint(kind, &live, was, now, slide);
            self.write_paint(&shape, &live, &new)?;
            if is_near(&live.at, &new.at) {
                continue;
            }
            let frame = shape.get_dispatch("TextFrame")?;
            // A text right under a title, as in some layouts, needs the little room it has above.
            for margin in ["MarginLeft", "MarginRight", "MarginTop", "MarginBottom"].iter().take(if kind == TEXT { 2 } else { 4 }) {
                frame.put_prop(margin, ComVariant::from_f32(0.0, ops))?;
            }
            const TOP: i32 = 1;
            const BOTTOM: i32 = 4;
            frame.put_prop("VerticalAnchor", ComVariant::from_i32(if kind == NUMBER { BOTTOM } else { TOP }, ops))?;
            has_number |= kind == NUMBER;
            if kind == TEXT {
                has_margins = true;
                for (i, size) in TEXT_SIZES.into_iter().enumerate() {
                    let level = dispatch(frame.get_dispatch("TextRange")?.call_get_with_args("Paragraphs", &[ComVariant::from_i32(i as i32 + 1, ops)])?, "Paragraphs")?;
                    level.get_dispatch("Font")?.put_prop("Size", ComVariant::from_f32((size * slide.1 / 540.0).round() as f32, ops))?;
                }
            }
        }
        if has_margins {
            for (shape, was) in others {
                // Most places in a layout follow those of the master by themselves.
                if is_near(&at(&shape)?, &was) {
                    self.put_bounds(&shape, &in_layout(kind(&shape)?, was, now, slide))?;
                }
            }
        }
        Ok(has_number)
    }

    /// Shows the page number on every slide of a design, now and in future, but not on a title or section slide.
    fn number_slides(&self, design: &ComDispatch) -> Result<(), HostError> {
        let show = |on: &ComDispatch| on.get_dispatch("HeadersFooters")?.get_dispatch("SlideNumber")?.put_prop("Visible", ComVariant::from_i32(-1, self.app.ops()));
        show(&design.get_dispatch("SlideMaster")?)?;
        const TITLE_SLIDE: i32 = 1;
        let index = design.get_i32("Index")?;
        for (_, slide) in self.slides()? {
            let is_of_design = slide.get_dispatch("Design")?.get_i32("Index")? == index;
            if is_of_design && slide.get_i32("Layout")? != TITLE_SLIDE && self.section_of(&slide.get_dispatch("CustomLayout")?).is_none() {
                // A layout may have no place for it.
                let _ = show(&slide);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_keeps_its_colors_and_a_blank_deck_gets_those_of_the_theme() {
        let mut blank = [0; 12];
        (blank[1], blank[4]) = (0xFFFFFF, 0x156082);
        let (house, slate) = (Look::HOUSE.style(), Look::SLATE.style());
        assert!(may_paint(&blank, house));
        assert!(may_paint(&theme_colors(slate), slate), "we painted it");
        assert!(!may_paint(&theme_colors(slate), house), "someone else did");
        let mut client = blank;
        client[4] = 0xE30613;
        assert!(!may_paint(&client, house));
        let mut touched = theme_colors(slate);
        touched[9] = 0x123456;
        assert!(may_paint(&touched, slate), "one color changed by hand does not make it a template");
    }

    #[test]
    fn a_chart_takes_the_color_of_its_slide_where_it_can_be_read() {
        let (house, slate) = (Look::HOUSE.style(), Look::SLATE.style());
        assert_eq!(ground_for(0xFFFFFF, house), Some(0xFFFFFF));
        assert_eq!(ground_for(house.ground, house), None);
        assert_eq!(ground_for(0x101010, house), None, "dark text on a dark slide");
        assert_eq!((ground_for(0xFFFFFF, slate), ground_for(0, slate)), (None, Some(0)));
    }

    const SLIDES: [(f64, f64); 3] = [(960.0, 540.0), (720.0, 540.0), (720.0, 405.0)];

    fn paint(at: RectPt, size_pt: f64, text_rgb: u32) -> Paint {
        let no = Some(false);
        Paint { at, fill: None, line: None, font: "Aptos".into(), size_pt, text_rgb, is_bold: no, is_underlined: no, is_centered: no }
    }

    fn blank(kind: i32, slide: (f64, f64)) -> Paint {
        paint(on_slide(blank_place(kind).unwrap(), slide), 44.0, 0)
    }

    #[test]
    fn the_places_of_a_blank_deck_go_to_those_of_the_theme() {
        for slide in SLIDES {
            for look in Look::ALL {
                let of = |kind| master_paint(kind, &blank(kind, slide), Look::HOUSE, look, slide);
                let part = |part| paint_on(PartTag { part, look, is_short: false, ground: None }, slide);
                let (title, text, number) = (of(TITLE), of(TEXT), of(NUMBER));
                assert_eq!((title.at, title.size_pt, title.is_bold), (part(Part::Title).at, part(Part::Title).size_pt, part(Part::Title).is_bold));
                assert!(text.at.top >= title.at.top + title.at.height && text.at.left == title.at.left && text.at.width == title.at.width);
                let source = part(Part::Source).at;
                assert!(number.at.top >= text.at.top + text.at.height && number.at.left >= source.left + source.width - 0.01, "{look:?} {slide:?}");
                assert!((number.at.left + number.at.width - title.at.left - title.at.width).abs() < 0.01, "both end on the right margin");
                assert_eq!(number.text_rgb, look.style().soft);
            }
        }
    }

    #[test]
    fn a_place_somebody_moved_stays_and_one_of_ours_gets_the_next_theme() {
        let slide = SLIDES[0];
        let moved = paint(RectPt { left: 30.0, top: 20.0, width: 900.0, height: 60.0 }, 26.0, 0);
        assert_eq!(master_paint(TITLE, &moved, Look::HOUSE, Look::SLATE, slide), moved);
        let ours = master_paint(TITLE, &blank(TITLE, slide), Look::HOUSE, Look::HOUSE, slide);
        assert_eq!(master_paint(TITLE, &ours, Look::HOUSE, Look::SLATE, slide).size_pt, Look::SLATE.style().title_pt);
        let larger = Paint { size_pt: 40.0, ..ours };
        assert_eq!(master_paint(TITLE, &larger, Look::HOUSE, Look::SLATE, slide).size_pt, 40.0, "changed by hand");
        let date = paint(RectPt { left: 66.0, top: 500.5, width: 216.0, height: 28.75 }, 12.0, 0);
        assert_eq!(master_paint(16, &date, Look::HOUSE, Look::SLATE, slide), date);
    }

    #[test]
    fn the_columns_of_other_layouts_move_to_the_new_margins() {
        for slide in SLIDES {
            let on = |left, top, width, height| on_slide(RectPt { left, top, width, height }, slide);
            let [left, right] = [on(66.0, 143.75, 407.0, 342.6), on(487.0, 143.75, 407.0, 342.6)].map(|at| to_margins(at, slide));
            let title = paint_on(PartTag { part: Part::Title, look: Look::HOUSE, is_short: false, ground: None }, slide).at;
            assert!((left.left - title.left).abs() < 0.01 && (right.left + right.width - title.left - title.width).abs() < 0.01);
            assert!(right.left > left.left + left.width);
            // The layout "Comparison" has a title of its own, a little beside that of the master.
            assert_eq!(in_layout(TITLE, on(67.25, 28.75, 828.0, 104.4), Look::HOUSE, slide), title);
            assert_eq!(in_layout(TITLE, on(66.0, 36.0, 309.6, 126.0), Look::HOUSE, slide).top, 36.0 * slide.1 / 540.0);
        }
    }
}
