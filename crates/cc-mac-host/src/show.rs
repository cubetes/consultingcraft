//! While presenting, a line of the agenda leads to its section, and the number and the list of a section slide lead back.
//!
//! PowerPoint's own links do the same without the plugin, but only on the page of a line and the room before it: it
//! underlines what is a link. Here the whole line answers, and always with the slide that it names now.

use super::*;
use crate::elements::bounds;
use agenda::TOPICS;

/// What PowerPoint calls a show that is not over, paused or black.
const SHOW_RUNNING: i32 = 1;
/// The arrow, the hidden one, and the one that hides by itself. The pen, the eraser and the laser pointer keep their
/// clicks. On the Mac the last two are both 0, whatever Microsoft's list says.
const ARROWS: [i32; 3] = [1, 3, 4];
const PLACES_LAST: Duration = Duration::from_secs(1);
const LINKS: [Field; 3] = [Field::Number, Field::Agenda, Field::Siblings];

/// Where on the slide shown a click leads to which slide.
type Places = Vec<(RectPt, u32)>;

thread_local! {
    /// The pointer asks many times a second.
    static LAST: RefCell<Option<(u32, Instant, Places)>> = const { RefCell::new(None) };
}

/// A point of a show in points of the slide. `at` is how far it is to the right of the lower left corner of the slide,
/// and above it. `width` is how wide the slide is shown.
fn on_slide((right, up): (f64, f64), width: f64, slide: (f64, f64)) -> (f64, f64) {
    let scale = width / slide.0;
    (right / scale, slide.1 - up / scale)
}

/// The lines of a list, from the top of each to that of the next. `edges` ends with the bottom of the last one.
fn rows(list: RectPt, edges: &[f64]) -> Vec<RectPt> {
    edges.windows(2).map(|edge| RectPt { top: edge[0], height: edge[1] - edge[0], ..list }).collect()
}

impl Deck {
    /// The slides that a list or number leads to, in the order of its lines.
    fn leads_to(&self, spot: &Spot) -> Vec<u32> {
        match spot.field {
            Field::Contents if !spot.look.starts_with(TOPICS) => self.slides.iter().filter(|(_, chapter)| chapter.is_some()).map(|(id, _)| *id).collect(),
            field if LINKS.contains(&field) => self.agendas.first().copied().into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Whether PowerPoint's links on a slide with these lists are right. There may be others among them.
    fn leads_right(&self, spots: &[Spot], links: &[u32]) -> bool {
        let mut links = links.iter();
        spots.iter().flat_map(|spot| self.leads_to(spot)).all(|to| links.any(|link| *link == to))
    }
}

impl MacPowerPointHost {
    /// Whether a point of a running show leads somewhere, see `on_slide`. A click goes there.
    // lean: while the presenter has zoomed into a slide, a line answers where it stood before. PowerPoint does not say
    // that it is zoomed.
    pub(crate) fn show_link(&self, at: (f64, f64), width: f64, is_click: bool) -> Result<bool, HostError> {
        let ops = self.app.ops();
        let shows = self.app.get_dispatch("SlideShowWindows")?;
        if shows.get_i32("Count")? == 0 {
            return Ok(false);
        }
        let show = dispatch(shows.call_method("Item", &[ComVariant::from_i32(1, ops)])?, "SlideShowWindows.Item")?;
        let screen = show.get_dispatch("View")?;
        let is_arrow = || screen.get_i32("PointerType").is_ok_and(|pointer| ARROWS.contains(&pointer));
        if screen.get_i32("State")? != SHOW_RUNNING || !is_arrow() || show.get_dispatch("Presentation")?.get_string("FullName")? != self.deck_path()? {
            return Ok(false);
        }
        let slide = screen.get_dispatch("Slide")?;
        let id = slide.get_u32("SlideID")?;
        let known = LAST.take().filter(|(of, since, _)| !is_click && *of == id && since.elapsed() < PLACES_LAST);
        let known = known.map_or_else(|| Ok((id, Instant::now(), self.show_places(id, &slide)?)), Ok::<_, HostError>)?;
        let setup = self.active_presentation()?.get_dispatch("PageSetup")?;
        let (x, y) = on_slide(at, width, (setup.get_f64("SlideWidth")?, setup.get_f64("SlideHeight")?));
        let to = known.2.iter().find(|(place, _)| place.contains(x, y)).map(|(_, to)| *to);
        LAST.set(Some(known));
        let Some(to) = to else { return Ok(false) };
        if is_click {
            let index = self.find_slide_by_id(to)?.get_i32("SlideIndex")?;
            screen.call_method("GotoSlide", &[ComVariant::from_i32(index, ops)])?;
        }
        Ok(true)
    }

    fn show_places(&self, id: u32, slide: &ComDispatch) -> Result<Places, HostError> {
        let ops = self.app.ops();
        let spots = self.spots_on(id, slide)?;
        let mut places = Places::new();
        if !spots.iter().any(|(spot, _)| spot.field == Field::Contents || LINKS.contains(&spot.field)) {
            return Ok(places);
        }
        let deck = self.read_deck()?;
        for (spot, shape) in spots {
            let to = deck.leads_to(&spot);
            let place = bounds(&shape)?;
            if spot.field != Field::Contents {
                places.extend(to.into_iter().map(|to| (place, to)));
                continue;
            }
            // An undone list can have fewer lines than there are sections.
            if to.len() != spot.text.split('\r').count() {
                continue;
            }
            let text = shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
            let line = |i: usize| dispatch(text.call_get_with_args("Paragraphs", &[i as i32, 1].map(|v| ComVariant::from_i32(v, ops)))?, "Paragraphs");
            let mut edges = (1..=to.len()).map(|i| line(i)?.get_f64("BoundTop")).collect::<Result<Vec<f64>, _>>()?;
            edges.push(line(to.len())?.get_f64("BoundTop")? + line(to.len())?.get_f64("BoundHeight")?);
            places.extend(rows(place, &edges).into_iter().zip(to));
        }
        Ok(places)
    }

    /// Undo brings a link back with the slide that stands at its old place by then.
    pub(super) fn mend_links(&self, deck: &Deck, slide: &ComDispatch, spots: Vec<(Spot, ComDispatch)>) -> Result<(), HostError> {
        let (spots, shapes): (Vec<Spot>, Vec<ComDispatch>) = spots.into_iter().unzip();
        let links = self.items(&slide.get_dispatch("Hyperlinks")?)?;
        // The id of the slide comes first.
        let links: Vec<u32> = links.iter().filter_map(|link| link.get_string("SubAddress").ok()?.split(',').next()?.parse().ok()).collect();
        if deck.leads_right(&spots, &links) {
            return Ok(());
        }
        match spots.iter().position(|spot| spot.field == Field::Contents) {
            Some(i) => self.link_lines(deck, &shapes[i], self.slide_rgb(slide).unwrap_or_else(|| self.deck_look().style().ground)),
            None => self.link_back(deck, slide),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::deck;
    use super::*;

    #[test]
    fn a_click_is_found_on_a_slide_of_any_size() {
        let slide = (960.0, 540.0);
        assert_eq!(on_slide((0.0, 1080.0), 1920.0, slide), (0.0, 0.0));
        assert_eq!(on_slide((720.0, 405.0), 1440.0, slide), (480.0, 270.0), "subtitles take room from the slide");
        assert_eq!(on_slide((1440.0, 0.0), 1440.0, (720.0, 540.0)), (720.0, 540.0));
        assert_eq!(on_slide((480.0, -20.0), 960.0, slide), (480.0, 560.0), "below the slide");
    }

    #[test]
    fn a_line_answers_as_wide_as_the_list_and_down_to_the_next_one() {
        let list = RectPt { left: 336.0, top: 56.0, width: 580.0, height: 430.0 };
        let rows = rows(list, &[60.0, 100.0, 130.0, 160.0]);
        assert_eq!(rows.len(), 3);
        let hit = |x, y| rows.iter().position(|row| row.contains(x, y));
        assert_eq!((hit(340.0, 61.0), hit(900.0, 99.0), hit(500.0, 145.0)), (Some(0), Some(0), Some(2)));
        assert_eq!((hit(500.0, 161.0), hit(330.0, 61.0), hit(500.0, 59.0)), (None, None, None), "next to the lines the show goes on");
    }

    #[test]
    fn links_that_an_undo_has_moved_are_found() {
        let deck = Deck { agendas: vec![6], ..deck() };
        let on = |field, look: &str| Spot { slide: 6, shape: 9, field, look: look.into(), text: String::new() };
        let agenda = [on(Field::Contents, "010 24 slate 9c3f")];
        assert!(deck.leads_right(&agenda, &[2, 3, 5]));
        assert!(deck.leads_right(&agenda, &[99, 2, 3, 77, 5]), "the user has links too");
        assert!(!deck.leads_right(&agenda, &[279, 2, 3]), "each one is that of the line above");
        assert!(!deck.leads_right(&agenda, &[]));
        assert!(deck.leads_right(&[on(Field::Contents, "- 24 slate 9c3f")], &[]), "typed topics lead nowhere");
        let divider = [on(Field::Number, "6"), on(Field::Agenda, "0*10")];
        assert!(deck.leads_right(&divider, &[6, 6]) && !deck.leads_right(&divider, &[6, 1]));
        assert!(Deck { agendas: Vec::new(), ..deck }.leads_right(&divider, &[]), "there is nowhere to lead back to");
    }
}
