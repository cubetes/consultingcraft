//! Keeps the second copy of the labels of each slide up to date, and puts the labels back after another program dropped
//! them. The form of the copy is in `cc_ooxml::spare`.

use super::MacPowerPointHost;
use crate::com::{ComDispatch, ComVariant};
use crate::write_log_line;
use cc_office_com::{HostError, OfficeHost};
use cc_ooxml::spare::{Place, Spare, Tags};
use cc_ooxml::{SHAPE_SLIDE_CONTAINER, TAG_PAYLOAD_PREFIX};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

/// The hidden shape that holds the copy where a slide has no data shape.
const SHAPE_SPARE: &str = "CC_SPARE";
/// On the shape with the copy, where one that has lost all its tags shows that the slide has; and on a deck with copies.
const TAG_SPARE: &str = "CC_SPARE";
const MSO_PLACEHOLDER: i32 = 14;

/// What is known of a deck that was looked at for lost labels.
#[derive(Default)]
struct Looked {
    /// The deck had `TAG_SPARE` the last time. Without it now, another program saved it since.
    was_marked: bool,
    slides: BTreeSet<u32>,
}

thread_local! {
    static LOOKED: RefCell<BTreeMap<String, Looked>> = const { RefCell::new(BTreeMap::new()) };
}

/// Clears cached per-deck restore state when the add-in unloads.
pub(crate) fn reset() {
    LOOKED.with_borrow_mut(BTreeMap::clear);
}

impl MacPowerPointHost {
    /// The shapes of a slide, those in groups too, each with where it can be found again.
    fn places(&self, slide: &ComDispatch) -> Result<Vec<(Place, usize, ComDispatch)>, HostError> {
        let mut shapes = self.items(&slide.get_dispatch("Shapes")?)?;
        let grouped: Vec<ComDispatch> = shapes.iter().filter_map(|s| self.items(&s.get_dispatch("GroupItems").ok()?).ok()).flatten().collect();
        shapes.extend(grouped);
        let mut turns = BTreeMap::<Place, usize>::new();
        let place = |shape: ComDispatch| {
            let place = if shape.get_i32("Type").ok() == Some(MSO_PLACEHOLDER) {
                Place::Placeholder(shape.get_dispatch("PlaceholderFormat")?.get_i32("Type")?)
            } else {
                Place::Name(shape.get_string("Name")?)
            };
            let turn = turns.entry(place.clone()).or_default();
            *turn += 1;
            Ok((place, *turn, shape))
        };
        shapes.into_iter().map(place).collect()
    }

    fn own_tags(&self, owner: &ComDispatch) -> Tags {
        let mut tags = self.read_tags_from_dispatch(owner);
        tags.retain(|(key, _)| key.starts_with("CC_"));
        tags
    }

    /// The settings of the deck. Not the story: its private notes would be repeated on every slide.
    fn deck_tags(&self, deck: &ComDispatch) -> Tags {
        let mut tags = self.own_tags(deck);
        tags.retain(|(key, _)| key != "CC_STORY");
        tags
    }

    /// The shape with the copy of a slide whose labels another program dropped, and the copy.
    fn lost_on(&self, slide: &ComDispatch) -> Option<(ComDispatch, Spare)> {
        let lost = |shape: ComDispatch| {
            if shape.get_dispatch("Tags").ok()?.get_i32("Count").ok()? != 0 {
                return None;
            }
            let copy = Spare::read(&shape.get_string("AlternativeText").ok()?)?;
            Some((shape, copy))
        };
        [SHAPE_SLIDE_CONTAINER, SHAPE_SPARE].into_iter().filter_map(|name| self.find_shape_by_name(slide, name)).find_map(lost)
    }

    /// Only what is not there: a tag is never written over.
    fn add_tags(&self, owner: &ComDispatch, tags: &Tags) -> Result<(), HostError> {
        for (key, value) in tags {
            if self.tag_on(owner, key).is_none() {
                self.set_tag(owner, key, value)?;
            }
        }
        Ok(())
    }

    fn put_back(&self, slide: &ComDispatch, holder: &ComDispatch, copy: &Spare) -> Result<(), HostError> {
        self.add_tags(slide, &copy.slide)?;
        let places = self.places(slide)?;
        for (place, turn, tags) in &copy.shapes {
            if let Some((.., shape)) = places.iter().find(|p| p.0 == *place && p.1 == *turn) {
                self.add_tags(shape, tags)?;
            }
        }
        self.set_tag(holder, TAG_SPARE, "1")
    }

    /// Gives slides their labels back after a save in another program, as one step to undo. A slide is looked at once, so
    /// that an Undo stays undone; all of them again when the deck has lost its own mark, as slide numbers can repeat. `true`
    /// when something was put back.
    pub(crate) fn restore_spares(&self) -> Result<bool, HostError> {
        let deck = self.deck_path()?;
        let is_marked = self.tag_on(&self.active_presentation()?, TAG_SPARE).is_some();
        let slides = self.slides()?;
        let new: Vec<ComDispatch> = LOOKED.with_borrow_mut(|looked| {
            let seen = looked.entry(deck).or_default();
            if std::mem::replace(&mut seen.was_marked, is_marked) && !is_marked {
                seen.slides.clear();
            }
            slides.into_iter().filter(|(id, _)| seen.slides.insert(*id)).map(|(_, slide)| slide).collect()
        });
        let lost: Vec<_> = new.into_iter().filter_map(|slide| self.lost_on(&slide).map(|(holder, copy)| (slide, holder, copy))).collect();
        if lost.is_empty() {
            return Ok(false);
        }
        self.with_undo_transaction("ConsultingCraft Restore", || {
            // The settings of the deck, from the newest copy, unless it has some.
            let pres = self.active_presentation()?;
            if self.deck_tags(&pres).is_empty() {
                let newest = lost.iter().map(|(.., copy)| copy).max_by_key(|copy| copy.at);
                for (key, value) in newest.iter().flat_map(|copy| &copy.deck) {
                    self.write_presentation_tag(key, value)?;
                }
            }
            for (slide, holder, copy) in &lost {
                if let Err(err) = self.put_back(slide, holder, copy) {
                    write_log_line(&format!("event=put_back_err err=\"{err}\""));
                }
            }
            crate::note("Another program had dropped what ConsultingCraft knows about this deck. It is back: charts and agendas can be edited again.");
            Ok(true)
        })
    }

    /// Refreshes the copy on the current slide, and on those that got a tag since the last time. With the first copy in
    /// a deck, on all others too: what was labelled before would be lost without it.
    pub(crate) fn keep_spares(&self) {
        let touched = self.tagged.take();
        let is_marked = || self.active_presentation().is_ok_and(|deck| self.tag_on(&deck, TAG_SPARE).is_some());
        let was_marked = is_marked();
        if touched.is_empty() && was_marked {
            return;
        }
        // A tag is on a slide or on a shape, whose parent is the slide. What is on a master has no copy.
        let slides = self.current_slide().ok().into_iter().chain(touched).filter_map(|owner| {
            let slide = if owner.get_u32("SlideID").is_ok() { owner } else { owner.get_dispatch("Parent").ok()? };
            Some((slide.get_u32("SlideID").ok()?, slide))
        });
        let slides: BTreeMap<u32, ComDispatch> = slides.collect();
        let keep = |id: &u32, slide: &ComDispatch| {
            if let Err(err) = self.keep_spare(slide) {
                write_log_line(&format!("event=keep_spare_err slide={id} err=\"{err}\""));
            }
        };
        slides.iter().for_each(|(id, slide)| keep(id, slide));
        if !was_marked && is_marked() {
            let others = self.slides().unwrap_or_default();
            others.iter().filter(|(id, _)| !slides.contains_key(id)).for_each(|(id, slide)| keep(id, slide));
        }
        // What was tagged just now is for the copy itself.
        self.tagged.take();
    }

    fn keep_spare(&self, slide: &ComDispatch) -> Result<(), HostError> {
        // Until its labels are back, the copy is all there is of them.
        if self.lost_on(slide).is_some() {
            return Ok(());
        }
        let places = self.places(slide)?;
        let named = |name: &str| places.iter().find(|p| matches!(&p.0, Place::Name(n) if n == name)).map(|p| p.2.clone());
        let shapes: Vec<_> = places
            .iter()
            .filter(|p| !matches!(&p.0, Place::Name(n) if n == SHAPE_SPARE))
            .map(|(place, turn, shape)| {
                let mut tags = self.own_tags(shape);
                // The frame of a chart repeats what the slide container holds.
                tags.retain(|(key, _)| !key.starts_with(TAG_PAYLOAD_PREFIX) || matches!(place, Place::Name(n) if n == SHAPE_SLIDE_CONTAINER));
                (place.clone(), *turn, tags)
            })
            .filter(|(.., tags)| !tags.is_empty())
            .collect();
        let tags = self.own_tags(slide);
        let own = named(SHAPE_SPARE);
        if shapes.is_empty() && tags.is_empty() {
            return own.map_or(Ok(()), |own| own.call_method("Delete", &[]).map(drop));
        }
        let holder = match (named(SHAPE_SLIDE_CONTAINER), own) {
            (Some(data), own) => {
                if let Some(own) = own {
                    own.call_method("Delete", &[])?;
                }
                data
            }
            (None, Some(own)) => own,
            (None, None) => self.hidden_shape(slide, SHAPE_SPARE)?,
        };
        if self.tag_on(&holder, TAG_SPARE).as_deref() != Some("1") {
            self.set_tag(&holder, TAG_SPARE, "1")?;
        }
        if self.active_presentation().ok().and_then(|deck| self.tag_on(&deck, TAG_SPARE)).as_deref() != Some("1") {
            self.write_presentation_tag(TAG_SPARE, "1")?;
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let copy = Spare { at, deck: self.deck_tags(&self.active_presentation()?), slide: tags, shapes };
        let existing = holder.get_string("AlternativeText").ok().and_then(|alt| Spare::read(&alt));
        if existing.as_ref().is_some_and(|old| old.deck == copy.deck && old.slide == copy.slide && old.shapes == copy.shapes) {
            return Ok(());
        }
        let text = copy.write().map_err(|e| HostError::Internal(e.to_string()))?;
        holder.put_prop("AlternativeText", ComVariant::from_str(&text, self.app.ops()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! Against a PowerPoint that holds a deck: just what the second copy and the citations ask of it.

    use crate::com::tests::{mock_alloc_bstr, mock_bstr_len, mock_free_bstr, mock_variant_clear};
    use crate::com::{ComDispatch, DispParams, ExcepInfo, IDispatchVtbl, RawVariant, VariantOps, DISPATCH_PROPERTYPUT, VT_BSTR, VT_DISPATCH, VT_I4, VT_R4};
    use crate::frameworks::PowerPointFrameworks;
    use crate::MacPowerPointHost;
    use cc_ooxml::persistence::{decode_payload_chunks, encode_payload_chunks, SlideContainerPackage, SlideModel, DEFAULT_TAG_CHUNK_SIZE};
    use cc_ooxml::spare::{Spare, Tags, MARK};
    use cc_ooxml::xlsx::{XlsxSheet, XlsxWorkbook};
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;

    #[derive(Clone, Default, Debug, PartialEq)]
    pub(crate) struct Shape {
        pub(crate) key: u32,
        pub(crate) name: String,
        pub(crate) placeholder: Option<i32>,
        pub(crate) tags: Tags,
        pub(crate) alt: String,
        pub(crate) group: Vec<Shape>,
        /// Each UTF-16 unit with its look: '^' raised, '_' in italics, ' ' plain.
        pub(crate) text: Vec<(u16, char)>,
        /// Left, top, width and height; 10 each until it is put somewhere.
        pub(crate) at: Option<[f64; 4]>,
        pub(crate) is_hidden: bool,
    }

    #[derive(Clone, Default, Debug, PartialEq)]
    pub(crate) struct Slide {
        pub(crate) id: u32,
        pub(crate) tags: Tags,
        pub(crate) shapes: Vec<Shape>,
    }

    /// "x^2^ is _new_" with its raised and slanted pieces.
    pub(crate) fn styled(text: &str) -> Vec<(u16, char)> {
        let mut look = ' ';
        let mut out = Vec::new();
        for c in text.chars() {
            match c {
                '^' | '_' => look = if look == c { ' ' } else { c },
                _ => out.extend(c.encode_utf16(&mut [0; 2]).iter().map(|unit| (*unit, look))),
            }
        }
        out
    }

    /// The same the other way round.
    pub(crate) fn written(text: &[(u16, char)]) -> String {
        let runs = text.chunk_by(|a, b| a.1 == b.1).map(|run| {
            let words = String::from_utf16(&run.iter().map(|unit| unit.0).collect::<Vec<_>>()).unwrap();
            if run[0].1 == ' ' { words } else { format!("{0}{words}{0}", run[0].1) }
        });
        runs.collect()
    }

    impl Slide {
        pub(crate) fn shape(&mut self, key: u32) -> Option<&mut Shape> {
            self.shapes.iter_mut().flat_map(|s| if s.key == key { std::slice::from_mut(s).iter_mut() } else { s.group.iter_mut() }).find(|s| s.key == key)
        }

        fn named(&self, name: &str) -> Option<&Shape> {
            self.shapes.iter().find(|s| s.name == name)
        }

        /// What its hidden copy holds.
        pub(crate) fn spare(&self) -> Option<Spare> {
            Spare::read(&self.named("CC_SPARE")?.alt)
        }
    }

    #[derive(Clone, Default, Debug, PartialEq)]
    pub(crate) struct Deck {
        pub(crate) path: String,
        pub(crate) tags: Tags,
        pub(crate) slides: Vec<Slide>,
        /// Which slide is in front, counting from 0.
        pub(crate) front: usize,
        /// The shape with the cursor, where in its text it is, and how much is marked.
        pub(crate) cursor: (u32, usize, usize),
        /// The selected shapes; without any, the cursor is in a text.
        pub(crate) selected: Vec<u32>,
    }

    impl Deck {
        fn tags_of(&mut self, owner: Owner) -> &mut Tags {
            match owner {
                Owner::Deck => &mut self.tags,
                Owner::Slide(i) => &mut self.slides[i].tags,
                Owner::Shape(i, key) => &mut self.slides[i].shape(key).unwrap().tags,
            }
        }
    }

    thread_local! {
        pub(crate) static DECK: RefCell<Deck> = RefCell::default();
        /// The deck before each step that can be undone. Every macro opens one.
        pub(crate) static STEPS: RefCell<Vec<Deck>> = RefCell::default();
        /// A member that PowerPoint refuses from now on. With the name of a shape behind it, only for the tags of that one.
        pub(crate) static REFUSED: Cell<&'static str> = const { Cell::new("") };
        static NAMES: RefCell<Vec<String>> = RefCell::default();
    }

    #[derive(Clone, Copy)]
    enum Owner {
        Deck,
        Slide(usize),
        Shape(usize, u32),
    }

    #[derive(Clone, Copy)]
    enum What {
        App,
        Bars,
        Window,
        View,
        Deck,
        Slides,
        Slide(usize),
        Shapes(usize),
        Shape(usize, u32),
        Group(usize, u32),
        Placeholder(i32),
        Selection,
        /// So much of a text, from a place that counts from 0.
        Range(usize, u32, usize, usize),
        Runs(usize, u32),
        Font(usize, u32, usize, usize),
        Tags(Owner),
        Other,
    }

    enum Value {
        Object(What),
        Number(i32),
        Points(f64),
        Text(String),
        Nothing,
    }

    fn answer(deck: &mut Deck, what: What, member: &str, args: &[Value], is_put: bool) -> Option<Value> {
        use Value::{Nothing, Number, Object, Points, Text};
        let tagged = match what {
            What::Tags(Owner::Shape(i, key)) => deck.slides[i].shape(key).map(|s| format!("{member} {}", s.name)),
            _ => None,
        };
        if member == REFUSED.get() || tagged.as_deref() == Some(REFUSED.get()) {
            return None;
        }
        let points = |i: usize| match args.get(i) {
            Some(Points(at)) => *at,
            _ => 0.0,
        };
        let number = |i: usize| match args.get(i) {
            Some(Number(n)) => *n as usize,
            _ => 0,
        };
        let text = |i: usize| match args.get(i) {
            Some(Text(t)) => t.clone(),
            _ => String::new(),
        };
        Some(match (what, member) {
            (What::App, "ActivePresentation") => Object(What::Deck),
            (What::App, "ActiveWindow") => Object(What::Window),
            (What::App, "Run") => {
                STEPS.with_borrow_mut(|steps| steps.push(deck.clone()));
                Nothing
            }
            (What::App, "CommandBars") => Object(What::Bars),
            (What::Bars, "ExecuteMso") if text(0) == "Undo" => {
                *deck = STEPS.with_borrow_mut(Vec::pop)?;
                Nothing
            }
            (What::Window, "View") => Object(What::View),
            (What::Window, "Selection") => Object(What::Selection),
            (What::View, "Slide") => Object(What::Slide(deck.front)),
            (What::View, "GotoSlide") => {
                deck.front = number(0) - 1;
                Nothing
            }
            (What::Selection, "Type") => Number(if deck.selected.is_empty() { 3 } else { 2 }),
            (What::Selection, "ShapeRange") => Object(What::Selection),
            (What::Selection, "Count") if !deck.selected.is_empty() => Number(deck.selected.len() as i32),
            (What::Selection, "Item") if !deck.selected.is_empty() => Object(What::Shape(deck.front, deck.selected[number(0) - 1])),
            (What::Selection, "Item") => Object(What::Shape(deck.front, deck.cursor.0)),
            (What::Selection, "TextRange") => Object(What::Range(deck.front, deck.cursor.0, deck.cursor.1 - 1, deck.cursor.2)),
            (What::Deck, "FullName") => Text(deck.path.clone()),
            (What::Deck, "Slides") => Object(What::Slides),
            (What::Deck, "PageSetup") => Object(What::Other),
            (What::Deck, "Tags") => Object(What::Tags(Owner::Deck)),
            (What::Slides, "Count") => Number(deck.slides.len() as i32),
            (What::Slides, "Item") => Object(What::Slide(number(0) - 1)),
            (What::Slide(i), "SlideID") => Number(deck.slides[i].id as i32),
            (What::Slide(i), "SlideIndex") => Number(i as i32 + 1),
            (What::Slide(i), "Tags") => Object(What::Tags(Owner::Slide(i))),
            (What::Slide(i), "Shapes") => Object(What::Shapes(i)),
            (What::Shapes(i), "Count") => Number(deck.slides[i].shapes.len() as i32),
            (What::Shapes(i), "Item") => Object(What::Shape(i, deck.slides[i].shapes[number(0) - 1].key)),
            (What::Shapes(i), "AddShape" | "AddTextbox" | "AddLine") => {
                let key = (1000..).find(|key| deck.slides[i].shapes.iter().all(|s| s.key != *key))?;
                let mut at = [1, 2, 3, 4].map(points);
                if member == "AddLine" {
                    let [x, y, right, bottom] = [0, 1, 2, 3].map(points);
                    at = [x.min(right), y.min(bottom), (right - x).abs(), (bottom - y).abs()];
                }
                deck.slides[i].shapes.push(Shape { key, name: "Rectangle new".into(), at: Some(at), ..Default::default() });
                Object(What::Shape(i, key))
            }
            (What::Shape(i, key), "Delete") => {
                deck.slides[i].shapes.retain(|s| s.key != key);
                deck.selected.retain(|s| *s != key);
                Nothing
            }
            (What::Shape(_, key), "Select") => {
                if number(0) as i32 != 0 || args.is_empty() {
                    deck.selected.clear();
                }
                deck.selected.push(key);
                Nothing
            }
            (What::Shape(i, key), "ZOrder") => {
                let from = deck.slides[i].shapes.iter().position(|s| s.key == key)?;
                let lifted = deck.slides[i].shapes.remove(from);
                deck.slides[i].shapes.push(lifted);
                Nothing
            }
            (What::Shape(i, key), "ZOrderPosition") => Number(deck.slides[i].shapes.iter().position(|s| s.key == key)? as i32 + 1),
            (What::Shape(i, _), "Parent") => Object(What::Slide(i)),
            (What::Shape(..), "Fill" | "Line") => Object(What::Other),
            (What::Other, _) => Nothing,
            (What::Shape(i, key), _) => {
                let shape = deck.slides[i].shape(key)?;
                match member {
                    "Name" if is_put => {
                        shape.name = text(0);
                        Nothing
                    }
                    "AlternativeText" if is_put => {
                        shape.alt = text(0);
                        Nothing
                    }
                    "Name" => Text(shape.name.clone()),
                    "AlternativeText" => Text(shape.alt.clone()),
                    "Id" => Number(key as i32),
                    "Visible" if is_put => {
                        shape.is_hidden = number(0) == 0;
                        Nothing
                    }
                    "Visible" => Number(i32::from(!shape.is_hidden)),
                    "Left" | "Top" | "Width" | "Height" => {
                        let side = ["Left", "Top", "Width", "Height"].iter().position(|name| *name == member)?;
                        if is_put {
                            shape.at.get_or_insert([10.0; 4])[side] = points(0);
                            return Some(Nothing);
                        }
                        Points(shape.at.map_or(10.0, |at| at[side]))
                    }
                    "HorizontalFlip" | "VerticalFlip" => Number(0),
                    "Flip" => Nothing,
                    "HasTextFrame" => Number(-i32::from(!shape.text.is_empty())),
                    "TextFrame" => Object(What::Range(i, key, 0, shape.text.len())),
                    "Type" if !shape.group.is_empty() => Number(6),
                    "Type" => Number(if shape.placeholder.is_some() { 14 } else { 1 }),
                    "PlaceholderFormat" => Object(What::Placeholder(shape.placeholder?)),
                    "GroupItems" if !shape.group.is_empty() => Object(What::Group(i, key)),
                    "Tags" => Object(What::Tags(Owner::Shape(i, key))),
                    _ => return None,
                }
            }
            (What::Group(i, key), "Count") => Number(deck.slides[i].shape(key)?.group.len() as i32),
            (What::Group(i, key), "Item") => Object(What::Shape(i, deck.slides[i].shape(key)?.group[number(0) - 1].key)),
            (What::Placeholder(kind), "Type") => Number(kind),
            (What::Runs(i, key), "Count") => Number(deck.slides[i].shape(key)?.text.chunk_by(|a, b| a.1 == b.1).count() as i32),
            (What::Font(..), "Name" | "Size" | "Bold") if is_put => Nothing,
            (What::Font(..), "Color") => Object(What::Other),
            (What::Font(i, key, from, length), "Superscript") => {
                let run = &mut deck.slides[i].shape(key)?.text[from..from + length];
                if is_put {
                    let on = number(0) as i32 != 0;
                    run.iter_mut().filter(|unit| on || unit.1 == '^').for_each(|unit| unit.1 = if on { '^' } else { ' ' });
                    return Some(Nothing);
                }
                let raised = run.iter().filter(|unit| unit.1 == '^').count();
                Number(if raised == 0 { 0 } else if raised == length { -1 } else { -2 })
            }
            (What::Range(i, key, from, length), _) => {
                let all = &mut deck.slides[i].shape(key)?.text;
                let (from, end) = (from.min(all.len()), (from + length).min(all.len()));
                // What is typed looks like the first letter it replaces, or like the letter it stands behind.
                let like = |at: usize| all.get(at).map_or(' ', |unit| unit.1);
                let new = |look: char| text(0).encode_utf16().map(|unit| (unit, look)).collect::<Vec<_>>();
                match member {
                    "TextRange" => Object(what),
                    "Text" if is_put => {
                        let new = new(like(from));
                        all.splice(from..end, new);
                        Nothing
                    }
                    "Text" => Text(String::from_utf16_lossy(&all[from..end].iter().map(|unit| unit.0).collect::<Vec<_>>())),
                    "InsertAfter" => {
                        let new = new(like(end.max(1) - 1));
                        let length = new.len();
                        all.splice(end..end, new);
                        Object(What::Range(i, key, end, length))
                    }
                    "Characters" => Object(What::Range(i, key, from + number(0) - 1, number(1))),
                    "Start" => Number(from as i32 + 1),
                    "Length" => Number(length as i32),
                    "Runs" if args.is_empty() => Object(What::Runs(i, key)),
                    "Runs" => {
                        let runs: Vec<usize> = all.chunk_by(|a, b| a.1 == b.1).map(<[_]>::len).collect();
                        let nth = number(0) - 1;
                        Object(What::Range(i, key, runs[..nth].iter().sum(), runs[nth]))
                    }
                    "Font" => Object(What::Font(i, key, from, end - from)),
                    "BoundLeft" | "BoundTop" | "BoundWidth" | "BoundHeight" => Number(10),
                    _ => return None,
                }
            }
            (What::Tags(owner), _) => {
                let tags = deck.tags_of(owner);
                match member {
                    "Count" => Number(tags.len() as i32),
                    "Name" => Text(tags[number(0) - 1].0.clone()),
                    "Value" => Text(tags[number(0) - 1].1.clone()),
                    "Item" => Text(tags.iter().find(|t| t.0 == text(0)).map_or_else(String::new, |t| t.1.clone())),
                    "Add" => {
                        tags.retain(|t| t.0 != text(0));
                        tags.push((text(0), text(1)));
                        Nothing
                    }
                    "Delete" => {
                        tags.retain(|t| t.0 != text(0));
                        Nothing
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    #[repr(C)]
    struct Object {
        vtbl: &'static IDispatchVtbl,
        what: What,
    }

    fn object(what: What) -> *mut c_void {
        static VTBL: IDispatchVtbl = IDispatchVtbl { query_interface: query, add_ref: one, release: one, get_type_info_count: no_info_count, get_type_info: no_info, get_ids_of_names: id_of, invoke };
        Box::into_raw(Box::new(Object { vtbl: &VTBL, what })).cast()
    }

    unsafe extern "C" fn query(this: *mut c_void, _: *const [u8; 16], to: *mut *mut c_void) -> i32 {
        *to = this;
        0
    }
    unsafe extern "C" fn one(_: *mut c_void) -> u32 {
        1
    }
    unsafe extern "C" fn no_info_count(_: *mut c_void, _: *mut u32) -> i32 {
        -1
    }
    unsafe extern "C" fn no_info(_: *mut c_void, _: u32, _: u32, _: *mut *mut c_void) -> i32 {
        -1
    }
    unsafe extern "C" fn id_of(_: *mut c_void, _: *const [u8; 16], names: *const *const u16, _: u32, _: u32, id: *mut i32) -> i32 {
        let units: Vec<u16> = (0..).map(|i| *(*names).add(i)).take_while(|unit| *unit != 0).collect();
        NAMES.with_borrow_mut(|names| {
            names.push(String::from_utf16(&units).unwrap());
            *id = names.len() as i32 - 1;
        });
        0
    }
    #[allow(clippy::too_many_arguments)]
    unsafe extern "C" fn invoke(this: *mut c_void, id: i32, _: *const [u8; 16], _: u32, flags: u16, params: *mut DispParams, to: *mut RawVariant, _: *mut ExcepInfo, _: *mut u32) -> i32 {
        let args: Vec<Value> = (0..(*params).c_args as usize)
            .rev()
            .map(|i| {
                let arg = *(*params).rgvarg.add(i);
                if arg.vt == VT_R4 {
                    return Value::Points(f32::from_bits(arg.data[0] as u32).into());
                }
                if arg.vt != VT_BSTR {
                    return Value::Number(arg.data[0] as u32 as i32);
                }
                let bstr = arg.data[0] as usize as *mut u16;
                Value::Text(String::from_utf16(std::slice::from_raw_parts(bstr, mock_bstr_len(bstr) as usize)).unwrap())
            })
            .collect();
        let member = NAMES.with_borrow(|names| names[id as usize].clone());
        let what = (*this.cast::<Object>()).what;
        let Some(value) = DECK.with_borrow_mut(|deck| answer(deck, what, &member, &args, flags == DISPATCH_PROPERTYPUT)) else { return -2147467259 };
        if !to.is_null() {
            match value {
                Value::Object(what) => {
                    (*to).vt = VT_DISPATCH;
                    (*to).data[0] = object(what) as usize as u64;
                }
                Value::Number(n) => {
                    (*to).vt = VT_I4;
                    (*to).data[0] = u64::from(n as u32);
                }
                Value::Points(at) => {
                    (*to).vt = VT_R4;
                    (*to).data[0] = u64::from((at as f32).to_bits());
                }
                Value::Text(text) => {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    (*to).vt = VT_BSTR;
                    (*to).data[0] = mock_alloc_bstr(units.as_ptr(), units.len() as u32) as usize as u64;
                }
                Value::Nothing => {}
            }
        }
        0
    }

    pub(crate) fn host() -> MacPowerPointHost {
        let ops = VariantOps {
            sys_alloc_string_len: mock_alloc_bstr,
            sys_free_string: mock_free_bstr,
            sys_string_len: mock_bstr_len,
            variant_clear: mock_variant_clear,
            safe_array_create_vector: None,
            safe_array_create: None,
            safe_array_put_element: None,
            safe_array_destroy: None,
        };
        let app = unsafe { ComDispatch::acquire_from_borrowed(object(What::App), ops) }.unwrap();
        MacPowerPointHost::new(app, PowerPointFrameworks { loaded_names: Vec::new(), com_base: None, ole: None, ole_auto: None, type_libs: Vec::new() })
    }

    pub(crate) fn tags(list: &[(&str, &str)]) -> Tags {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn package() -> SlideContainerPackage {
        SlideContainerPackage {
            model: SlideModel { format_version: 1, container_id: "c".into(), objects: Vec::new() },
            datasheet: XlsxWorkbook { sheets: vec![XlsxSheet::new("Sheet1")], names: Vec::new() },
            meta: Default::default(),
        }
    }

    /// A chart slide in front, a slide of an agenda, and a plain one.
    pub(crate) fn open_a_deck() {
        let shape = |key, name: &str, of: &[(&str, &str)]| Shape { key, name: name.into(), tags: tags(of), ..Default::default() };
        let mut data = shape(1, "CC_SLIDE_CONTAINER", &[("CC_CONTAINER_FORMAT", "cc_cfb_v3")]);
        data.tags.extend(encode_payload_chunks(&package().encode_cfb().unwrap(), DEFAULT_TAG_CHUNK_SIZE));
        let mut group = shape(3, "Group 4", &[]);
        group.group = vec![shape(4, "Oval 5", &[("CC_INDICATOR", "{}")]), shape(5, "Pie 6", &[])];
        let title = Shape { placeholder: Some(1), ..shape(6, "Title 1", &[("CC_FIELD", "{\"field\":\"title\"}")]) };
        let chart = Slide { id: 256, tags: tags(&[("CC_CHAPTER", "{\"name\":\"Zahlen\"}")]), shapes: vec![data, shape(2, "Rectangle 3", &[("CC_SHAPE_ID", "cc_bar_1")]), group, title] };
        // Two shapes of one name: the second is labelled.
        let agenda = Slide { id: 257, tags: tags(&[("CC_SECTION", "a")]), shapes: vec![shape(1, "TextBox", &[]), shape(2, "TextBox", &[("CC_SAME_WIDTH", "w")])] };
        let plain = Slide { id: 258, tags: Vec::new(), shapes: vec![shape(1, "Logo", &[])] };
        DECK.set(Deck { path: "before".into(), tags: tags(&[("CC_PRES_SETTINGS", "{\"decimal_separator\":\",\"}")]), slides: vec![chart, agenda, plain], ..Default::default() });
    }

    /// What Impress does to it: every tag goes, titles get other names, slides get other numbers. Then it is opened again.
    fn save_in_impress() {
        DECK.with_borrow_mut(|deck| {
            deck.path += " after Impress";
            deck.tags.clear();
            for slide in &mut deck.slides {
                slide.id += 100;
                slide.tags.clear();
                for shape in &mut slide.shapes {
                    shape.tags.clear();
                    shape.group.iter_mut().for_each(|s| s.tags.clear());
                    if shape.placeholder.is_some() {
                        shape.name = "PlaceHolder 1".into();
                    }
                }
            }
        });
    }

    /// The labels, in an order that does not matter, the chart data as what it says.
    fn labels(deck: &Deck) -> Vec<String> {
        let sorted = |of: &Tags| {
            let mut list: Tags = of.iter().filter(|t| !t.0.starts_with("CC_PAYLOAD_") && t.0 != "CC_SPARE").cloned().collect();
            list.sort();
            let data = decode_payload_chunks(of).unwrap().map(|raw| SlideContainerPackage::decode_auto(&raw).unwrap());
            format!("{list:?} {data:?}")
        };
        let slides = deck.slides.iter().flat_map(|slide| {
            let all = slide.shapes.iter().flat_map(|s| std::iter::once(s).chain(&s.group));
            std::iter::once(sorted(&slide.tags)).chain(all.map(move |s| format!("{} {:?} {}", s.key, s.placeholder, sorted(&s.tags))))
        });
        std::iter::once(sorted(&deck.tags)).chain(slides).collect()
    }

    fn without_mark(of: &Tags) -> Tags {
        of.iter().filter(|t| t.0 != "CC_SPARE").cloned().collect()
    }

    pub(crate) fn deck() -> Deck {
        DECK.with_borrow(Clone::clone)
    }

    /// An edit of ours that puts one label on the agenda slide, while the chart slide is in front.
    fn edit(host: &MacPowerPointHost) {
        let slide = host.slides().unwrap().remove(1).1;
        host.with_undo_transaction("Test", || host.set_tag(&slide, "CC_CHAPTER", "agenda")).unwrap();
    }

    #[test]
    fn an_edit_writes_a_copy_on_the_slides_it_touched_and_nowhere_else() {
        open_a_deck();
        let before = deck();
        edit(&host());
        let now = deck();
        let copy = Spare::read(&now.slides[0].named("CC_SLIDE_CONTAINER").unwrap().alt).expect("on the data shape");
        assert_eq!(without_mark(&copy.deck), before.tags);
        assert_eq!(copy.slide, before.slides[0].tags);
        assert!(now.slides[0].named("CC_SPARE").is_none(), "a chart slide needs no other shape");
        let own = now.slides[1].named("CC_SPARE").expect("a shape of its own on a slide without data");
        assert!(own.alt.starts_with(MARK) && !own.tags.is_empty());
        assert_eq!(now.slides[2], before.slides[2], "nothing is added to a slide without labels");

        // Once its labels are gone, so is the shape.
        DECK.with_borrow_mut(|deck| {
            deck.slides[1].tags.clear();
            deck.slides[1].shapes[1].tags.clear();
        });
        let host = host();
        let slide = host.slides().unwrap().remove(1).1;
        host.with_undo_transaction("Test", || host.set_tag(&slide, "OTHER", "1")).unwrap();
        assert!(deck().slides[1].named("CC_SPARE").is_none());
    }

    #[test]
    fn the_story_of_the_deck_is_in_no_copy_on_a_slide() {
        open_a_deck();
        DECK.with_borrow_mut(|deck| deck.tags.push(("CC_STORY".into(), "private".into())));
        let host = host();
        edit(&host);
        let now = deck();
        let copy = Spare::read(&now.slides[0].named("CC_SLIDE_CONTAINER").unwrap().alt).unwrap();
        assert!(!copy.deck.is_empty() && copy.deck.iter().all(|tag| tag.0 != "CC_STORY"), "{:?}", copy.deck);
    }

    #[test]
    fn the_first_copy_of_a_deck_covers_the_slides_labelled_before() {
        open_a_deck();
        let host = host();
        let front = host.slides().unwrap().remove(0).1;
        let relabel = || host.with_undo_transaction("Test", || host.set_tag(&front, "CC_CHAPTER", "x")).unwrap();
        relabel();
        assert!(deck().slides[1].named("CC_SPARE").is_some(), "nobody has touched it since it was labelled");
        assert!(deck().slides[2].named("CC_SPARE").is_none());
        // Only the first time: later edits look at what they touched.
        DECK.with_borrow_mut(|deck| deck.slides[1].shapes.retain(|s| s.name != "CC_SPARE"));
        relabel();
        assert!(deck().slides[1].named("CC_SPARE").is_none());
    }

    #[test]
    fn labels_that_impress_dropped_come_back_when_the_deck_is_opened() {
        open_a_deck();
        let host = host();
        edit(&host);
        let edited = deck();
        save_in_impress();
        assert_ne!(labels(&deck()), labels(&edited));
        assert!(host.restore_spares().unwrap(), "the watcher is told to start again");
        assert_eq!(labels(&deck()), labels(&edited));
        assert!(!host.restore_spares().unwrap());
        assert_eq!(deck().slides[2], { let mut plain = edited.slides[2].clone(); plain.id += 100; plain });

        // Each slide is looked at once, so an Undo of this stays undone.
        DECK.with_borrow_mut(|deck| deck.slides[1].shapes.iter_mut().for_each(|s| s.tags.clear()));
        host.restore_spares().unwrap();
        assert!(deck().slides[1].shapes.iter().all(|s| s.tags.is_empty()));
    }

    #[test]
    fn a_deck_that_comes_back_under_the_same_name_and_numbers_is_looked_at_again() {
        open_a_deck();
        let host = host();
        edit(&host);
        host.restore_spares().unwrap();
        let edited = deck();
        // Impress counts the slides from 256 again, and PowerPoint was not quit in between.
        save_in_impress();
        DECK.with_borrow_mut(|deck| {
            deck.path = edited.path.clone();
            deck.slides.iter_mut().for_each(|slide| slide.id -= 100);
        });
        host.restore_spares().unwrap();
        assert_eq!(labels(&deck()), labels(&edited));
    }

    #[test]
    fn an_edit_first_brings_the_labels_back_and_never_writes_over_what_is_there() {
        open_a_deck();
        let host = host();
        edit(&host);
        let edited = deck();
        save_in_impress();
        // Settings that the deck has got since stay.
        DECK.with_borrow_mut(|deck| deck.tags = tags(&[("CC_PRES_SETTINGS", "newer")]));
        edit(&host);
        assert_eq!(without_mark(&deck().tags), tags(&[("CC_PRES_SETTINGS", "newer")]));
        DECK.with_borrow_mut(|deck| deck.tags = edited.tags.clone());
        assert_eq!(labels(&deck()), labels(&edited));
    }

    #[test]
    fn a_slide_that_has_lost_its_labels_keeps_its_copy() {
        open_a_deck();
        let first = host();
        edit(&first);
        save_in_impress();
        let lost = deck();
        // The agenda slide has nothing to copy any more, which would take its shape away.
        let slide = first.slides().unwrap().remove(1).1;
        first.set_tag(&slide, "OTHER", "1").unwrap();
        first.keep_spares();
        assert_eq!(deck().slides[1].shapes, lost.slides[1].shapes);
    }
}
