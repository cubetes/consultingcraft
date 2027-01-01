//! New slides from the files of `cc_charts::slides`: a title, their pieces and a source line.
//!
//! Every piece is what the ribbon inserts one by one, only put into its place.

use crate::com::{ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::parts::{card_texts, column_texts, on_ground, paint_on, text_place, Paint, Part, PartTag, PARTS};
use crate::smart::{box_paint, is_header, room_for_table};
use cc_charts::figure::{height_of, Colors, Frame, Hand, Outline, Paragraph, Side, Spot, Stand, Text};
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, SequenceChartModel};
pub(crate) use cc_charts::slides::SlideLayout;
use cc_charts::slides::{self, Piece, Slide};
use cc_charts::style::Look;
use cc_core::smartgrid::{GridKind, TILE_RADIUS};
use cc_office_com::{HostError, RectPt};
use cc_ooxml::persistence::RectPtBaseline;

const SOURCE: &str = "Source: Where the numbers come from";

/// One title, and nothing else but what stands at the foot or head of every slide.
fn is_title_only(placeholders: &[i32]) -> bool {
    const TITLE_AT_TOP: i32 = 1;
    // Number, header, footer and date.
    placeholders.iter().filter(|kind| **kind == TITLE_AT_TOP).count() == 1 && placeholders.iter().all(|kind| [TITLE_AT_TOP, 13, 14, 15, 16].contains(kind))
}

impl MacPowerPointHost {
    /// Adds these slides of the Library behind the active one, as one undo step. Gives the numbers of the first and the
    /// last.
    pub(crate) fn insert_layouts(&self, ids: &[String]) -> Result<(i32, i32), HostError> {
        // All of them are known before anything is added.
        if ids.is_empty() || ids.iter().any(|id| slides::slide(id).is_none()) {
            return Err(HostError::Unsupported("This slide is not known here.".into()));
        }
        let first = self.active_slide()?.get_i32("SlideIndex")? + 1;
        let last = first + ids.len() as i32 - 1;
        // Before a slide is added: PowerPoint goes down when the focus leaves its slide list before that has shown a new
        // slide. For the same reason nothing on a new slide gets selected.
        self.show_slide_pane()?;
        let done = self.edit_step(|| {
            for (at, id) in (first..).zip(ids) {
                let file = slides::slide(id).ok_or_else(|| HostError::Unsupported("This slide is not known here.".into()))?;
                self.insert_layout(file, at, &self.title_only_layout(&self.current_slide()?)?)?;
            }
            // The pages in the agenda move on, in the same undo step.
            self.write_deck()
        });
        crate::take_over::forget_looks();
        done.map(|()| (first, last))
    }

    /// Adds this slide at this place, with a title-only layout, and fills it. The undo step is the caller's, and so is
    /// `show_slide_pane`.
    pub(crate) fn insert_layout(&self, file: &Slide, at: i32, title_only: &ComDispatch) -> Result<(), HostError> {
        let ops = self.app.ops();
        let slides = self.active_presentation()?.get_dispatch("Slides")?;
        let args = [ComVariant::from_i32(at, ops), ComVariant::from_dispatch(title_only)];
        let slide = dispatch(slides.call_method("AddSlide", &args)?, "Slides.AddSlide")?;
        self.active_window()?.get_dispatch("View")?.call_method("GotoSlide", &[ComVariant::from_i32(at, ops)])?;
        self.fill_slide(&slide, file)
    }

    /// Width and height of a slide of the deck in front, in points.
    pub(crate) fn slide_size(&self) -> Result<(f64, f64), HostError> {
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        Ok((setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?))
    }

    /// Of the master of this slide, else the layout of the slide itself.
    pub(crate) fn title_only_layout(&self, slide: &ComDispatch) -> Result<ComDispatch, HostError> {
        let master = slide.get_dispatch("Design").and_then(|design| design.get_dispatch("SlideMaster"));
        let master = master.or_else(|_| self.active_presentation()?.get_dispatch("SlideMaster"))?;
        for layout in self.items(&master.get_dispatch("CustomLayouts")?)? {
            let shapes = layout.get_dispatch("Shapes")?;
            let kinds = self.items(&shapes.get_dispatch("Placeholders")?)?.iter().map(|p| p.get_dispatch("PlaceholderFormat")?.get_i32("Type")).collect::<Result<Vec<_>, _>>()?;
            // Our section slides have layouts of their own, with a drawing on them.
            if is_title_only(&kinds) && !self.items(&shapes)?.iter().any(|shape| self.tag_on(shape, "CC_SECTION").is_some()) {
                return Ok(layout);
            }
        }
        slide.get_dispatch("CustomLayout")
    }

    fn fill_slide(&self, slide: &ComDispatch, file: &Slide) -> Result<(), HostError> {
        let look = self.deck_look();
        let add = |part, at: Option<RectPt>, text: Option<&str>| {
            let tag = PartTag { part, look, is_short: false, ground: None };
            let mut new = self.paint_here(tag)?;
            new.at = at.unwrap_or(new.at);
            self.add_part(slide, tag, &new, text)
        };
        add(Part::Title, None, Some(&file.title))?;
        for (piece, at) in file.slots(self.slide_size()?) {
            let RectPtBaseline { left, top, width, height } = at;
            let rect = RectPt { left, top, width, height };
            match piece {
                Piece::Table { columns, texts } => self.add_grid(GridKind::Table, Some((rect, columns)), &[], &texts.iter().map(String::as_str).collect::<Vec<_>>())?,
                Piece::Chart { chart, heading, data } => {
                    self.insert_chart(*chart, Some((at, heading)), |model| {
                        slides::settle(model);
                        if data.is_empty() {
                            starter_datasheet(&model.chart_id, *chart)
                        } else {
                            slides::datasheet(&model.chart_id, *chart, data)
                        }
                    })?;
                }
                Piece::TakeawayColumn { text } => {
                    add(Part::TakeawayColumn, Some(rect), text.as_deref())?;
                }
                Piece::TakeawayBox { text } => {
                    add(Part::TakeawayBox, Some(rect), Some(text))?;
                }
                Piece::KeyFigure { text } => {
                    add(Part::KeyFigure, Some(rect), Some(text))?;
                }
                Piece::Diagram(figure) => self.add_figure_at(slide, figure.clone(), rect)?,
                Piece::Heading { text } => {
                    add(Part::Heading, Some(rect), Some(text))?;
                }
                Piece::Card { text } => {
                    add(Part::Card, Some(rect), Some(text))?;
                }
                Piece::Row { text } => {
                    add(Part::Row, Some(rect), Some(text))?;
                }
                Piece::Arrow => {
                    add(Part::Arrow, Some(rect), None)?;
                }
            }
        }
        add(Part::Source, None, Some(SOURCE))?;
        Ok(())
    }
}

/// A whole slide as shapes, for its picture in the Library. Nothing of it needs PowerPoint. In the order of the
/// slide: the title, the pieces, the source line.
// lean: text is measured by our own estimate and drawn in one font; PowerPoint can break a line elsewhere. Compare the
// pictures with real slides once the panel shows them.
pub(crate) fn picture(file: &Slide, look: Look, size: (f64, f64)) -> Vec<Spot> {
    let style = look.style();
    let mut spots = Vec::new();
    part_spots(&mut spots, Part::Title, look, size, None, &file.title);
    for (piece, at) in file.slots(size) {
        let RectPtBaseline { left, top, width, height } = at;
        let rect = RectPt { left, top, width, height };
        match piece {
            Piece::Table { columns, texts } => {
                let rows = texts.len() / columns.len().max(1);
                for (i, cell) in room_for_table(look, rect, size, columns, rows).iter().enumerate() {
                    let [(x, w), (y, h)] = cell.at;
                    let paint = box_paint(cell, style, RectPt { left: x, top: y, width: w, height: h }, None);
                    let paint = Paint { fill: paint.fill.filter(|_| !is_header(cell)), ..paint };
                    let anchor = if is_header(cell) { 4 } else { 3 };
                    let paragraphs = texts.get(i).map(|t| vec![paragraph(t, paint.size_pt, paint.text_rgb, is_strong(&paint, style))]).unwrap_or_default();
                    spots.push(boxed(format!("cell {i}"), &paint, TILE_RADIUS, cell.margins(), anchor, paragraphs));
                }
            }
            Piece::Chart { chart, heading, data } => {
                let mut model = SequenceChartModel::new("chart", *chart, at);
                model.start_in(look);
                model.title = heading.clone();
                slides::settle(&mut model);
                let sheet = slides::datasheet("chart", *chart, data);
                let drawn = compile_sequence_chart(&model, &extract_series_from_datasheet(&sheet), None);
                spots.extend(slides::chart_spots(drawn.fallback_geometry_shapes.iter().chain(&drawn.overlay_shapes), style.ink));
            }
            Piece::Diagram(figure) => {
                let area = Frame { x: left, y: top, width, height };
                spots.extend(figure.by_hand(area, Colors { style, ground: style.ground }, Hand::of(look.id())));
            }
            Piece::TakeawayColumn { text } => part_spots(&mut spots, Part::TakeawayColumn, look, size, Some(rect), text.as_deref().unwrap_or(sample(Part::TakeawayColumn))),
            Piece::TakeawayBox { text } => part_spots(&mut spots, Part::TakeawayBox, look, size, Some(rect), text),
            Piece::KeyFigure { text } => part_spots(&mut spots, Part::KeyFigure, look, size, Some(rect), text),
            Piece::Heading { text } => part_spots(&mut spots, Part::Heading, look, size, Some(rect), text),
            Piece::Card { text } => part_spots(&mut spots, Part::Card, look, size, Some(rect), text),
            Piece::Row { text } => part_spots(&mut spots, Part::Row, look, size, Some(rect), text),
            Piece::Arrow => part_spots(&mut spots, Part::Arrow, look, size, Some(rect), ""),
        }
    }
    part_spots(&mut spots, Part::Source, look, size, None, SOURCE);
    spots
}

fn sample(part: Part) -> &'static str {
    PARTS.iter().find(|p| p.0 == part).map_or("", |p| p.3)
}

/// A theme without a strong cut of its font says bold; one with it names the font.
pub(crate) fn is_strong(paint: &Paint, style: &cc_charts::style::Style) -> bool {
    paint.is_bold == Some(true) || (paint.font == style.font_strong && style.font_strong != style.font)
}

pub(crate) fn paragraph(text: &str, size_pt: f64, rgb: u32, is_strong: bool) -> Paragraph {
    Paragraph { text: text.into(), size_pt, rgb, is_strong, source: None }
}

/// A shape with its text inside the margins. `anchor` as in `text_place`.
pub(crate) fn boxed(name: String, paint: &Paint, radius: f64, (beside, above): (f64, f64), anchor: i32, paragraphs: Vec<Paragraph>) -> Spot {
    let at = paint.at;
    let room = Frame { x: at.left + beside, y: at.top + above, width: at.width - 2.0 * beside, height: at.height - 2.0 * above };
    let side = if paint.is_centered == Some(true) { Side::Middle } else { Side::Left };
    let stand = match anchor {
        3 => Stand::Middle,
        4 => Stand::Bottom,
        _ => Stand::Top,
    };
    Spot {
        name,
        row: None,
        role: Default::default(),
        own: paint.fill.unwrap_or(paint.text_rgb),
        state: Default::default(),
        outline: Outline::Rounded { frame: Frame { x: at.left, y: at.top, width: at.width, height: at.height }, radius: if paint.fill.is_some() { radius } else { 0.0 } },
        fill: paint.fill,
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: (!paragraphs.is_empty()).then_some(Text { paragraphs, room, side, stand }),
    }
}

/// One slide part, painted and laid out as `add_part` does it.
fn part_spots(spots: &mut Vec<Spot>, part: Part, look: Look, size: (f64, f64), at: Option<RectPt>, says: &str) {
    let style = look.style();
    let mut paint = paint_on(PartTag { part, look, is_short: false, ground: None }, size);
    if let Some(at) = at {
        paint.at = at;
    }
    let paint = on_ground(paint, style, None);
    let at = paint.at;
    let (beside, above, anchor) = text_place(part);
    let radius = if matches!(part, Part::Card | Part::Row | Part::TakeawayBox | Part::TakeawayColumn | Part::KeyFigure) { TILE_RADIUS } else { 0.0 };
    let name = format!("{part:?} {}", spots.len());
    let lines: Vec<&str> = says.split('\r').collect();
    match part {
        Part::Arrow => {
            let (x, y, w, h) = (at.left, at.top, at.width, at.height);
            let head = 0.5 * w.min(h);
            let corners = [(x, y + h / 4.0), (x + w - head, y + h / 4.0), (x + w - head, y), (x + w, y + h / 2.0), (x + w - head, y + h), (x + w - head, y + 0.75 * h), (x, y + 0.75 * h)];
            let mut arrow = boxed(name, &paint, 0.0, (0.0, 0.0), anchor, Vec::new());
            arrow.outline = Outline::Path { steps: corners.iter().map(|p| [*p; 3]).collect(), is_closed: true };
            spots.push(arrow);
        }
        Part::Card | Part::Row | Part::KeyFigure => {
            let scale = paint.size_pt / 14.0;
            let [head, body] = card_texts(part, style);
            let said = |i: usize, line: &str| {
                // `lay_card` sets two paragraphs; what follows keeps what the tile was painted with.
                if i > 1 {
                    return paragraph(line, paint.size_pt, paint.text_rgb, is_strong(&paint, style));
                }
                let (size, rgb, font) = if i == 0 { head } else { body };
                paragraph(line, size * scale, rgb, font == style.font_strong && (i == 0 || style.font_strong != style.font))
            };
            let mut paragraphs: Vec<Paragraph> = lines.iter().enumerate().map(|(i, line)| said(i, line)).collect();
            // The space after the first paragraph, as an empty line of that height.
            paragraphs.insert(1.min(paragraphs.len()), paragraph("", 8.0 * scale / 1.2, body.1, false));
            spots.push(boxed(name, &paint, radius, (beside, above), anchor, paragraphs));
        }
        Part::TakeawayColumn => {
            let scale = paint.size_pt / 14.0;
            let roles = column_texts(style);
            spots.push(boxed(name, &paint, radius, (beside, above), anchor, Vec::new()));
            let (x, width) = (at.left + beside, at.width - 2.0 * beside);
            let mut y = at.top + above;
            for (i, line) in lines.iter().enumerate() {
                let (words, number) = line.split_once('\t').map_or((*line, None), |(w, n)| (w, Some(n)));
                let write = |role: usize, text: &str| {
                    let (size, rgb, font) = roles[role];
                    paragraph(text, size * scale, rgb, font == style.font_strong && style.font_strong != style.font)
                };
                let left = write(i.min(2), words);
                let right = number.map(|n| write(3, n));
                let height = height_of(std::slice::from_ref(&left), width).max(right.iter().map(|p| p.size_pt * 1.2).sum());
                for (p, side) in [(Some(left), Side::Left), (right, Side::Right)] {
                    let Some(p) = p else { continue };
                    let mut words = boxed(format!("takeaway {i} {side:?}"), &Paint { fill: None, ..paint.clone() }, 0.0, (0.0, 0.0), 1, vec![p]);
                    words.outline = Outline::Rounded { frame: Frame { x, y, width, height }, radius: 0.0 };
                    if let Some(text) = &mut words.text {
                        (text.room, text.side, text.stand) = (Frame { x, y, width, height }, side, Stand::Bottom);
                    }
                    spots.push(words);
                }
                y += height + [0.0, 26.0, 12.0][i.min(2)] * scale;
            }
        }
        _ => {
            let strong = is_strong(&paint, style);
            let paragraphs = lines.iter().map(|line| paragraph(line, paint.size_pt, paint.text_rgb, strong)).collect();
            spots.push(boxed(name, &paint, radius, (beside, above), anchor, paragraphs));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::paint_on;
    use cc_charts::style::Look;

    /// For looking at every slide without PowerPoint: writes `slides.html` into the folder of `CC_PICTURES`.
    #[test]
    #[ignore = "writes a page to look at"]
    fn draw_every_slide() {
        let folder = std::path::PathBuf::from(std::env::var_os("CC_PICTURES").expect("CC_PICTURES names the folder"));
        let mut page = String::from("<!doctype html><meta charset=\"utf-8\"><title>The Library: every slide</title>\n<style>body{margin:24px;background:#888;font:14px system-ui}main{display:grid;grid-template-columns:repeat(auto-fill,minmax(440px,1fr));gap:20px}figure{margin:0}svg{display:block;width:100%;height:auto}figcaption{margin-top:6px;color:#fff}h2{color:#fff}</style>\n");
        for look in [Look::HOUSE, Look::SLATE] {
            let style = look.style();
            page += &format!("<h2>{}</h2>\n<main>\n", look.id());
            for file in slides::SLIDES.iter() {
                let drawing = cc_charts::figure::svg(&picture(file, look, (960.0, 540.0)), style.ground, &style.font);
                // The ids of gradients would meet on one page.
                let drawing = drawing.replace("id=\"run", &format!("id=\"{}-{}-run", look.id(), file.id)).replace("url(#run", &format!("url(#{}-{}-run", look.id(), file.id));
                page += &format!("<figure>{drawing}<figcaption>{} · {}</figcaption></figure>\n", file.group, file.name);
            }
            page += "</main>\n";
        }
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("slides.html"), page).unwrap();
    }

    #[test]
    fn a_third_line_of_a_tile_looks_as_powerpoint_leaves_it() {
        let mut spots = Vec::new();
        for part in [Part::Row, Part::KeyFigure] {
            part_spots(&mut spots, part, Look::HOUSE, (960.0, 540.0), None, "Head\rText\rMore");
        }
        // `lay_card` sets the first two; the rest keeps what the tile was painted with.
        for spot in &spots {
            let last = spot.text.as_ref().unwrap().paragraphs.last().unwrap();
            assert_eq!((last.size_pt, last.rgb), (14.0, Look::HOUSE.style().ink), "{}", spot.name);
        }
    }

    #[test]
    fn every_picture_stays_on_its_slide_and_its_text_in_its_box() {
        // Each also with a takeaway of one's own, as the Storyline writes it.
        // lean: those only on 960 x 540. On slides 720 wide 21 of them are too small for their words with the box; give
        // them a size of their own once somebody writes a story in such a deck.
        let takeaway = "Move a third of the field effort to the two markets that already pay, before the spring.";
        let all: Vec<(bool, Slide)> = slides::SLIDES.iter().flat_map(|f| [(false, f.clone()), (true, f.with_words("", takeaway))]).collect();
        for ((is_own, file), (look, size)) in all.iter().flat_map(|f| Look::ALL.into_iter().flat_map(move |l| [(960.0, 540.0), (720.0, 405.0), (720.0, 540.0)].map(|s| (f, (l, s))))) {
            if size.0 < 960.0 && *is_own {
                continue;
            }
            let spots = picture(file, look, size);
            assert!(spots.len() > 2, "{}", file.id);
            for spot in &spots {
                let f = cc_charts::figure::frame_of(&spot.outline);
                let what = format!("{} {look:?} {size:?} {}: {f:?}", file.id, spot.name);
                assert!(f.x >= -0.5 && f.y >= -0.5 && f.x + f.width <= size.0 + 0.5 && f.y + f.height <= size.1 + 0.5, "{what}");
                // Labels of charts have their own room, checked with the charts.
                if let Some(text) = spot.text.as_ref().filter(|_| spot.row.is_some() || spot.name.contains(' ')) {
                    let high = height_of(&text.paragraphs, text.room.width);
                    // A title may run on below its box, as long as it ends above the pieces.
                    let room = if spot.name.starts_with("Title") { 140.0 * size.1 / 540.0 - f.y } else { text.room.height };
                    assert!(high <= room + 1.0, "{what}: {high:.1} in {room:.1} {:?}", text.paragraphs.iter().map(|p| &p.text).collect::<Vec<_>>());
                    // A large number broken in two is none.
                    if spot.name.starts_with("KeyFigure") || spot.name.starts_with("takeaway 0") {
                        let number = &text.paragraphs[0];
                        assert!(height_of(&text.paragraphs[..1], text.room.width) <= number.size_pt * 1.2 + 0.1, "{what}: {} breaks", number.text);
                    }
                }
            }
        }
    }

    #[test]
    fn a_layout_with_nothing_but_a_title_is_known_by_its_places() {
        // 1 title, 3 centered title, 7 content, 13 to 16 number, header, footer and date.
        assert!(is_title_only(&[1]) && is_title_only(&[16, 1, 15, 13]));
        for types in [&[][..], &[13, 15], &[1, 7], &[3], &[1, 1]] {
            assert!(!is_title_only(types), "{types:?}");
        }
    }

    #[test]
    fn every_slide_stays_clear_of_its_title_and_source_in_every_theme() {
        for size in [(960.0, 540.0), (720.0, 540.0), (720.0, 405.0)] {
            for (look, file) in Look::ALL.into_iter().flat_map(|l| slides::SLIDES.iter().map(move |s| (l, s))) {
                let of = |part| paint_on(PartTag { part, look, is_short: false, ground: None }, size).at;
                let (title, source) = (of(Part::Title), of(Part::Source));
                assert!(source.top + source.height <= size.1 && title.left + title.width <= size.0, "{look:?} {size:?}");
                for (piece, at) in file.slots(size) {
                    assert!(at.top >= title.top + title.height && at.top + at.height <= source.top, "{look:?} {} {size:?} {piece:?}: {at:?}", file.id);
                }
            }
        }
    }
}
