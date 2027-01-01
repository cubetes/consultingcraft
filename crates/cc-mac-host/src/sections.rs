//! PowerPoint's own sections, the headings in its slide list: every section of ours has one with its name. In a deck with
//! a single one that somebody else made, all of them are left alone.
//!
//! The presentation has a tag with the ids of our headings, and a section slide has one with the id of its own. That tells
//! a heading the user took away from an undo of ours: Undo takes the tag off the slide together with the heading, the user
//! leaves it there. The tag on the presentation keeps the ids of the past, so it is right whether or not Undo reaches it.

use super::*;

const TAG_SLIDE_LIST: &str = "CC_SLIDE_LIST";
/// For the slides before the first section.
// lean: in English. PowerPoint names it in its own language where it adds it itself, which is nearly always.
const DEFAULT_NAME: &str = "Default Section";
/// How many headings that are gone stay known.
// lean: one that Undo brings back after more than that counts as somebody else's. Raise it if that ever happens.
const MOST_GONE: usize = 200;

thread_local! {
    /// The slide in view that PowerPoint's slide list does not know of, see [`MacPowerPointHost::mark_in_slide_list`].
    pub(super) static UNMARKED: Cell<Option<u32>> = const { Cell::new(None) };
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Section {
    /// PowerPoint's, which stays when the name changes. Empty in a deck where none is ours.
    pub id: String,
    pub name: String,
    /// The index of its first slide, unless it is empty.
    pub first: Option<usize>,
    pub is_ours: bool,
}

/// See [`Deck::homes`].
pub(super) type Homes = Vec<(u32, String)>;

/// Where a heading belongs.
struct Start {
    at: usize,
    name: String,
    /// The id of the one it had.
    own: Option<String>,
}

/// A change to the headings, by their index or that of a slide.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Rename(usize, String),
    /// Its slides go to the one before.
    Delete(usize),
    Add(usize, String),
}

/// The slides where a section starts: the index, the id and the name.
fn heads(slides: &[(u32, Option<Chapter>)]) -> impl Iterator<Item = (usize, u32, &str)> {
    slides.iter().enumerate().filter_map(|(at, (id, chapter))| Some((at, *id, chapter.as_ref().filter(|c| c.level == 0)?.name.as_str())))
}

/// `listed` is the tag on the presentation. A minus stands before the ids of those that we took away ourselves.
fn is_ours(listed: &str, id: &str) -> bool {
    !id.is_empty() && listed.split(' ').any(|known| known.trim_start_matches('-') == id)
}

/// That tag after a change. `there` are the ones in the deck and those that the user took away.
fn list_of(was: &str, there: &[&str]) -> String {
    let ids = was.split(' ').map(|id| id.trim_start_matches('-'));
    let gone: Vec<String> = ids.filter(|id| !id.is_empty() && !there.contains(id)).map(|id| format!("-{id}")).collect();
    let recent = gone[gone.len().saturating_sub(MOST_GONE)..].iter().map(String::as_str);
    recent.chain(there.iter().copied()).collect::<Vec<_>>().join(" ")
}

/// The section slides by index, each with the id of the heading that starts there.
fn owners<'a>(slides: &[(u32, Option<Chapter>)], sections: &'a [Section]) -> Vec<(usize, &'a str)> {
    let heading = |at: usize| sections.iter().find(|s| s.first == Some(at)).map(|s| s.id.as_str());
    heads(slides).filter_map(|(at, ..)| Some((at, heading(at)?))).collect()
}

/// `tag` reads the one on a slide, which is not needed where the right heading stands.
fn homes(slides: &[(u32, Option<Chapter>)], sections: &[Section], listed: &str, tag: impl Fn(usize) -> Option<String>) -> Homes {
    let is_right = |at: usize, name: &str| sections.iter().any(|s| s.first == Some(at) && s.name == name);
    let unsure = heads(slides).filter(|(at, _, name)| !listed.is_empty() && !is_right(*at, name));
    // A slide from another deck brings its tag along.
    unsure.filter_map(|(at, id, _)| Some((id, tag(at).filter(|home| is_ours(listed, home))?))).collect()
}

/// The fewest changes after which the headings stand at these places and nowhere else, in the order to make them.
fn steps(now: &[Section], starts: &[Start]) -> Vec<Step> {
    let (mut steps, mut right) = (Vec::new(), Vec::new());
    // From the end, so that the others keep their index.
    for (i, section) in now.iter().enumerate().rev() {
        // This one can only be renamed: no other one could take its slides.
        let is_first = section.first == Some(0) && !starts.is_empty();
        let start = section.first.and_then(|first| starts.iter().find(|s| s.at == first));
        // A link to a section keeps the id, so the heading of one section never becomes that of another.
        let is_own = |start: &&Start| start.name == section.name || starts.iter().all(|s| s.own.as_ref() != Some(&section.id) || s.at == start.at);
        let name = match start.filter(|start| is_first || is_own(start)) {
            Some(start) => {
                right.push(start.at);
                &start.name
            }
            None if is_first => DEFAULT_NAME,
            None => {
                steps.push(Step::Delete(i));
                continue;
            }
        };
        if name != section.name {
            steps.push(Step::Rename(i, name.into()));
        }
    }
    steps.extend(starts.iter().filter(|s| !right.contains(&s.at)).map(|s| Step::Add(s.at, s.name.clone())));
    steps
}

/// What lets all headings start at the same slide as before, once the slides `ids` are in the order `now_ids`.
// lean: an empty one is lost when PowerPoint moves a slide into it.
fn same_starts(was: &[Section], ids: &[u32], now: &[Section], now_ids: &[u32]) -> Vec<Step> {
    let start = |s: &Section| {
        let slide = ids.get(s.first?)?;
        Some(Start { at: now_ids.iter().position(|id| id == slide)?, name: s.name.clone(), own: Some(s.id.clone()) })
    };
    let mut steps = steps(now, &was.iter().filter_map(start).collect::<Vec<_>>());
    let was_empty = |s: &Section| s.first.is_none() && was.iter().any(|w| w.id == s.id && w.first.is_none());
    steps.retain(|step| !matches!(step, Step::Delete(i) if was_empty(&now[*i])));
    steps
}

impl Deck {
    pub(super) fn has_only_ours(&self) -> bool {
        self.sections.iter().all(|s| s.is_ours)
    }

    /// Whether nothing is wrong with the headings. One that is missing comes with the next change of ours, if at all: an
    /// older deck has none, and the user can take them away. `was` is the last calm look at this deck, if there was one.
    pub(super) fn are_headings_right(&self, was: Option<&Deck>) -> bool {
        self.section_steps(was).iter().all(|step| matches!(step, Step::Add(..)))
    }

    /// The sections whose heading the user renamed, with that name.
    pub(super) fn renamed_in_list(&self, was: Option<&Deck>) -> Option<Vec<(u32, Chapter)>> {
        let is_typed = |slide: &(u32, Option<Chapter>), section: &Section| match was {
            // Where the section got another name too, that was a change of ours or its undo.
            Some(was) => was.slides.contains(slide) && was.sections.iter().any(|s| s.id == section.id && s.name != section.name),
            // It was renamed before the deck was opened.
            None => self.homes.iter().any(|(id, home)| (id, home) == (&slide.0, &section.id)),
        };
        let renamed = self.sections.iter().filter_map(|section| {
            let slide = self.slides.get(section.first?)?;
            let chapter = slide.1.as_ref().filter(|c| c.level == 0)?;
            let name = one_line(&section.name);
            (!name.is_empty() && name != chapter.name && is_typed(slide, section)).then_some((slide.0, Chapter { name, level: 0 }))
        });
        let renamed: Vec<_> = renamed.filter(|_| self.has_only_ours()).collect();
        (!renamed.is_empty()).then_some(renamed)
    }

    fn section_steps(&self, was: Option<&Deck>) -> Vec<Step> {
        if !self.has_only_ours() {
            return Vec::new();
        }
        let own = |slide: u32| self.homes.iter().find(|(id, _)| *id == slide).map(|(_, home)| home.clone());
        let mut starts: Vec<Start> = heads(&self.slides).map(|(at, slide, name)| Start { at, name: name.into(), own: own(slide) }).collect();
        // The slides before the first section have a heading too, and its name is up to the user. Unless it was the one of
        // a section that starts later now, or is gone.
        let was_named = |s: &Section| was.is_some_and(|was| was.sections.iter().any(|w| w.id == s.id && heads(&was.slides).any(|(at, ..)| w.first == Some(at))));
        let is_free = |s: &&Section| s.first == Some(0) && !was_named(s) && starts.iter().all(|start| start.own.as_ref() != Some(&s.id));
        if let Some(first) = self.sections.iter().find(is_free).filter(|_| starts.first().is_some_and(|start| start.at > 0)) {
            starts.insert(0, Start { at: 0, name: first.name.clone(), own: None });
        }
        steps(&self.sections, &starts)
    }

    /// What a change of ours does to the headings.
    fn steps_to_write(&self, was: Option<&Deck>, listed: &str) -> Vec<Step> {
        let removed = self.removed(listed);
        // Either the user wants none, or an older deck was only just opened.
        if self.sections.is_empty() && (!removed.is_empty() || was.is_none()) {
            return Vec::new();
        }
        let mut steps = self.section_steps(was);
        steps.retain(|step| !matches!(step, Step::Add(at, _) if removed.iter().any(|(of, _)| of == at)));
        steps
    }

    /// The section slides whose heading the user took away, with its id: it is gone, and that was not us.
    fn removed(&self, listed: &str) -> Vec<(usize, &str)> {
        let is_removed = |home: &str| listed.split(' ').any(|id| id == home) && self.sections.iter().all(|s| s.id != home);
        let home = |slide: u32| self.homes.iter().find(|(id, _)| *id == slide).map(|(_, home)| home.as_str());
        heads(&self.slides).filter_map(|(at, slide, _)| Some((at, home(slide).filter(|home| is_removed(home))?))).collect()
    }
}

impl Seen {
    /// The last calm look, if it was at this deck.
    pub(super) fn calm_at(&self, path: &str) -> Option<&Deck> {
        self.calm.as_ref().map(|(was, _)| was).filter(|was| was.path == path)
    }
}

impl MacPowerPointHost {
    /// All headings, and [`Deck::homes`].
    pub(super) fn read_slide_list(&self, all: &[(u32, ComDispatch)], slides: &[(u32, Option<Chapter>)]) -> Result<(Vec<Section>, Homes), HostError> {
        let listed = self.read_presentation_tag(TAG_SLIDE_LIST)?.unwrap_or_default();
        let sections = self.read_sections(&listed, !listed.is_empty())?;
        let homes = homes(slides, &sections, &listed, |at| self.tag_on(&all[at].1, TAG_SLIDE_LIST));
        Ok((sections, homes))
    }

    fn read_sections(&self, listed: &str, has_ids: bool) -> Result<Vec<Section>, HostError> {
        let sections = self.active_presentation()?.get_dispatch("SectionProperties")?;
        let section = |i: i32| {
            let get = |name| sections.call_get_with_args(name, &[ComVariant::from_i32(i, self.app.ops())]);
            let id = if has_ids { get("SectionID")?.as_string().unwrap_or_default() } else { String::new() };
            // An empty one says -1.
            let first = get("FirstSlide")?.as_i32().and_then(|first| usize::try_from(first - 1).ok());
            Ok(Section { name: get("Name")?.as_string().unwrap_or_default(), first, is_ours: is_ours(listed, &id), id })
        };
        (1..=sections.get_i32("Count")?).map(section).collect()
    }

    /// Gives every section its heading, as the last thing in a change of ours.
    pub(super) fn write_sections(&self, deck: &Deck) -> Result<(), HostError> {
        if !deck.has_only_ours() {
            return Ok(());
        }
        let was = SEEN.with_borrow(|seen| seen.calm_at(&deck.path).cloned());
        let listed = self.read_presentation_tag(TAG_SLIDE_LIST)?.unwrap_or_default();
        let steps = deck.steps_to_write(was.as_ref(), &listed);
        let mut now = deck.sections.clone();
        if !steps.is_empty() {
            self.change_sections(&steps)?;
            if deck.sections.is_empty() {
                UNMARKED.set(self.active_slide_id());
            }
            // Also the one that PowerPoint added for the slides before the first section.
            now = self.read_sections(&listed, true)?;
            let slides = self.slides()?;
            for (at, id) in owners(&deck.slides, &now) {
                if self.tag_on(&slides[at].1, TAG_SLIDE_LIST).as_deref() != Some(id) {
                    self.set_tag(&slides[at].1, TAG_SLIDE_LIST, id)?;
                }
            }
        }
        let there = now.iter().map(|s| s.id.as_str()).chain(deck.removed(&listed).into_iter().map(|(_, id)| id));
        let list = list_of(&listed, &there.collect::<Vec<_>>());
        if list == listed { Ok(()) } else { self.write_presentation_tag(TAG_SLIDE_LIST, &list) }
    }

    /// For the first headings, PowerPoint builds its slide list anew once our call is over, and marks no slide in it. The
    /// next click there would mark a slide without showing it, and nothing puts that right. Its own Remove All Sections
    /// does the same.
    pub(super) fn mark_in_slide_list(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        if UNMARKED.take() != Some(snap.active_slide_id) {
            return Ok(());
        }
        let window = self.active_window()?;
        let is_in_text = snap.selection_kind == SelectionKind::Text;
        let cursor = if is_in_text { Some(window.get_dispatch("Selection")?.get_dispatch("TextRange")?) } else { None };
        let activate = |pane: i32| dispatch(window.call_get_with_args("Panes", &[ComVariant::from_i32(pane, self.app.ops())])?, "Panes")?.call_method("Activate", &[]);
        // Only the list itself takes the mark.
        activate(1)?;
        self.active_slide()?.call_method("Select", &[])?;
        if snap.selection_kind == SelectionKind::Slides {
            return Ok(());
        }
        // Back to the slide, or Delete would take all of it.
        activate(2)?;
        cursor.map_or_else(|| self.select_again(snap), |cursor| Ok(cursor.call_method("Select", &[]).map(drop)?))
    }

    fn change_sections(&self, steps: &[Step]) -> Result<(), HostError> {
        let ops = self.app.ops();
        let sections = self.active_presentation()?.get_dispatch("SectionProperties")?;
        let number = |i: usize| ComVariant::from_i32(i as i32 + 1, ops);
        for step in steps {
            let done = match step {
                Step::Rename(i, name) => sections.call_method("Rename", &[number(*i), ComVariant::from_str(name, ops)]),
                // 0 keeps the slides.
                Step::Delete(i) => sections.call_method("Delete", &[number(*i), ComVariant::from_i32(0, ops)]),
                Step::Add(at, name) => sections.call_method("AddBeforeSlide", &[number(*at), ComVariant::from_str(name, ops)]),
            };
            // The other steps do not need it, and the slides are right without it.
            if let Err(err) = done {
                crate::write_log_line(&format!("event=section_step_err err=\"{err}\""));
            }
        }
        Ok(())
    }

    /// Brings the slides into this order. PowerPoint puts a moved slide into the section it lands in, so those of somebody
    /// else are put back to their slides. Ours follow when the deck is written.
    pub(super) fn move_among_sections(&self, order: &[u32]) -> Result<(), HostError> {
        let deck = self.read_deck()?;
        if deck.has_only_ours() {
            return self.put_in_order(order, order);
        }
        let was = self.read_sections("", true)?;
        self.put_in_order(order, order)?;
        self.change_sections(&same_starts(&was, &deck.ids(), &self.read_sections("", true)?, &self.slide_ids()?))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{calm, chapter, deck, lists};
    use super::*;

    /// As much of PowerPoint's slide list as we use.
    #[derive(Clone)]
    struct SlideList {
        slides: Vec<(u32, Option<Chapter>)>,
        /// The id, the name and how many slides.
        sections: Vec<(String, String, usize)>,
        homes: Vec<(u32, String)>,
        listed: String,
        made: usize,
    }

    impl SlideList {
        fn new(slides: Vec<(u32, Option<Chapter>)>) -> SlideList {
            SlideList { slides, sections: Vec::new(), homes: Vec::new(), listed: String::new(), made: 0 }
        }

        /// Cover, Market with Europe, Plan, after a change of ours.
        fn with_headings() -> SlideList {
            let mut list = SlideList::new(deck().slides);
            list.write(Some(&list.deck()));
            list
        }

        fn deck(&self) -> Deck {
            let mut first = 0;
            let section = |(id, name, count): &(String, String, usize)| {
                first += count;
                Section { id: id.clone(), name: name.clone(), first: (*count > 0).then(|| first - count), is_ours: is_ours(&self.listed, id) }
            };
            let sections: Vec<Section> = self.sections.iter().map(section).collect();
            let tag = |at: usize| self.homes.iter().find(|(id, _)| *id == self.slides[at].0).map(|(_, home)| home.clone());
            let homes = homes(&self.slides, &sections, &self.listed, tag);
            Deck { slides: self.slides.clone(), sections, homes, ..deck() }
        }

        fn add(&mut self, at: usize, name: &str) {
            self.made += 1;
            self.sections.insert(at, (format!("{{{}}}", self.made), name.into(), 0));
        }

        fn apply(&mut self, steps: &[Step]) {
            for step in steps {
                match step {
                    Step::Rename(i, name) => self.sections[*i].1 = name.clone(),
                    Step::Delete(i) => {
                        let (_, _, count) = self.sections.remove(*i);
                        assert!(count == 0 || *i > 0 || self.sections.is_empty(), "no section before it could take its slides");
                        if count > 0 && *i > 0 {
                            self.sections[i - 1].2 += count;
                        }
                    }
                    Step::Add(at, name) => {
                        if self.sections.is_empty() {
                            self.add(0, "Default Section");
                            self.sections[0].2 = self.slides.len();
                        }
                        let (mut i, mut first) = (0, 0);
                        while first + self.sections[i].2 <= *at {
                            first += self.sections[i].2;
                            i += 1;
                        }
                        let stay = at - first;
                        self.add(i + 1, name);
                        self.sections[i + 1].2 = self.sections[i].2 - stay;
                        self.sections[i].2 = stay;
                        // PowerPoint only makes the one in front when there are slides for it.
                        if self.sections.len() == 2 && stay == 0 {
                            self.sections.remove(0);
                        }
                    }
                }
            }
        }

        /// What `write_sections` does.
        fn write(&mut self, was: Option<&Deck>) {
            let deck = self.deck();
            if !deck.has_only_ours() {
                return;
            }
            self.apply(&deck.steps_to_write(was, &self.listed));
            let listed = std::mem::take(&mut self.listed);
            let ids: Vec<String> = self.sections.iter().map(|(id, ..)| id.clone()).chain(deck.removed(&listed).into_iter().map(|(_, id)| id.to_string())).collect();
            self.listed = list_of(&listed, &ids.iter().map(String::as_str).collect::<Vec<_>>());
            for (at, home) in owners(&self.slides, &self.deck().sections) {
                let slide = self.slides[at].0;
                self.homes.retain(|(id, _)| *id != slide);
                self.homes.push((slide, home.to_string()));
            }
        }

        /// The ids of the slides under every heading.
        fn show(&self) -> String {
            let mut slides = self.slides.iter().map(|(id, _)| id.to_string());
            let mut line = |(_, name, count): &(String, String, usize)| [vec![name.clone()], slides.by_ref().take(*count).collect()].concat().join(" ");
            self.sections.iter().map(&mut line).collect::<Vec<_>>().join(" | ")
        }

        fn id(&self, name: &str) -> String {
            self.sections.iter().find(|s| s.1 == name).unwrap().0.clone()
        }

        fn take_out(&mut self, slide: u32) -> (u32, Option<Chapter>) {
            let at = self.slides.iter().position(|(id, _)| *id == slide).unwrap();
            let i = self.deck().sections.iter().rposition(|s| s.first.is_some_and(|first| first <= at));
            if let Some(i) = i {
                self.sections[i].2 -= 1;
            }
            self.slides.remove(at)
        }

        /// Between two sections, the slide joins the one behind it or the one before.
        fn put_in(&mut self, slide: (u32, Option<Chapter>), at: usize, joins_next: bool) {
            let fits = |s: &Section| s.first.is_some_and(|first| first < at || (first == at && (joins_next || at == 0)));
            let i = self.deck().sections.iter().rposition(fits);
            if let Some(i) = i {
                self.sections[i].2 += 1;
            }
            self.slides.insert(at, slide);
        }

        fn put_in_order(&mut self, want: &[u32], joins_next: bool) {
            let now: Vec<u32> = self.slides.iter().map(|(id, _)| *id).collect();
            for (id, to) in moves(&now, want) {
                let slide = self.take_out(id);
                self.put_in(slide, to, joins_next);
            }
        }

        /// PowerPoint's Undo, which may or may not reach the tag on the presentation.
        fn undone_to(&self, before: &SlideList, is_tag_undone: bool) -> SlideList {
            SlideList { listed: if is_tag_undone { before.listed.clone() } else { self.listed.clone() }, made: self.made, ..before.clone() }
        }
    }

    fn look(seen: &mut Seen, list: &SlideList) -> Todo {
        let deck = list.deck();
        seen.decide(deck.clone(), lists(&deck), Vec::new)
    }

    #[test]
    fn every_section_has_a_heading_and_sub_sections_have_none() {
        let mut list = SlideList::with_headings();
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 | Plan 5");
        assert!(list.deck().has_only_ours() && list.deck().are_headings_right(None), "the one PowerPoint adds is ours too");

        let (was, ids) = (list.deck(), [list.id("Market"), list.id("Plan")]);
        list.slides[1].1 = chapter("Markets", 0);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Markets 2 3 4 | Plan 5");
        assert_eq!([list.id("Markets"), list.id("Plan")], ids, "a new name keeps the links to a section");

        let was = list.deck();
        list.slides[1].1 = chapter("Markets", 1);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 2 3 4 | Plan 5");
        let was = list.deck();
        list.slides[1].1 = chapter("Markets", 0);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Markets 2 3 4 | Plan 5", "we took it away, not the user");

        let was = list.deck();
        list.slides.iter_mut().for_each(|slide| slide.1 = None);
        assert!(!list.deck().are_headings_right(Some(&was)));
        list.write(Some(&was));
        assert_eq!(list.show(), "", "no section is left");
    }

    #[test]
    fn a_deck_without_sections_gets_no_headings() {
        let mut list = SlideList::new(vec![(1, None), (2, chapter("Europe", 1)), (3, None)]);
        let was = list.deck();
        assert!(was.are_headings_right(None));
        list.write(Some(&was));
        assert_eq!((list.show().as_str(), list.listed.as_str()), ("", ""));
    }

    #[test]
    fn headings_stand_right_at_the_first_slide_next_to_each_other_and_with_the_same_name() {
        let mut list = SlideList::new(vec![(1, chapter("Summary", 0)), (2, chapter("Market", 0)), (3, chapter("Summary", 0)), (4, None)]);
        list.write(Some(&list.deck()));
        assert_eq!(list.show(), "Summary 1 | Market 2 | Summary 3 4");
        assert_eq!(list.deck().section_steps(None), []);

        // The user renames the second of the two in the slide list.
        let was = list.deck();
        list.sections[2].1 = "Next steps".into();
        assert_eq!(list.deck().renamed_in_list(Some(&was)), Some(vec![(3, chapter("Next steps", 0).unwrap())]));

        // A slide in front of the first section, by PowerPoint or as our title slide.
        let mut list = SlideList::new(vec![(1, chapter("Market", 0)), (2, None)]);
        list.write(Some(&list.deck()));
        let was = list.deck();
        list.put_in((9, None), 0, true);
        assert_eq!(list.show(), "Market 9 1 2");
        for was in [Some(&was), None] {
            let mut list = list.clone();
            assert!(!list.deck().are_headings_right(was));
            list.write(was);
            assert_eq!(list.show(), "Default Section 9 | Market 1 2");
        }

        // The first slide opens a section and is deleted. Its name would stay behind.
        let mut list = SlideList::new(vec![(1, chapter("Market", 0)), (2, None), (3, chapter("Plan", 0))]);
        list.write(Some(&list.deck()));
        let was = list.deck();
        list.take_out(1);
        assert!(!list.deck().are_headings_right(Some(&was)));
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 2 | Plan 3");
    }

    #[test]
    fn the_name_of_the_slides_before_the_first_section_is_up_to_the_user() {
        let mut list = SlideList::with_headings();
        let was = list.deck();
        list.sections[0].1 = "Intro".into();
        assert!(list.deck().are_headings_right(Some(&was)) && list.deck().renamed_in_list(Some(&was)).is_none());
        let was = list.deck();
        list.slides[4].1 = chapter("Roadmap", 0);
        list.write(Some(&was));
        assert_eq!(list.show(), "Intro 1 | Market 2 3 4 | Roadmap 5");
    }

    #[test]
    fn sections_of_somebody_else_are_left_alone() {
        let mut list = SlideList::with_headings();
        list.add(3, "Appendix");
        let was = list.deck();
        list.slides[4].1 = chapter("Roadmap", 0);
        list.sections[1].1 = "Markets".into();
        assert!(!list.deck().has_only_ours() && list.deck().are_headings_right(Some(&was)));
        assert_eq!((list.deck().renamed_in_list(Some(&was)), list.deck().steps_to_write(Some(&was), &list.listed)), (None, vec![]), "one is enough");

        let mut own = SlideList::new(deck().slides);
        own.sections = vec![("{a}".into(), "Mine".into(), 2), ("{b}".into(), "Also mine".into(), 3)];
        assert_eq!(own.deck().steps_to_write(Some(&own.deck()), ""), []);
        assert_eq!(look(&mut Seen::default(), &own), Todo::Nothing);
    }

    #[test]
    fn a_heading_that_the_user_renames_renames_the_section() {
        let mut list = SlideList::with_headings();
        let was = list.deck();
        list.sections[2].1 = "The\u{b}plan ".into();
        let renamed = Todo::Rename(0, vec![(5, chapter("The plan", 0).unwrap())]);
        let mut seen = calm(&was, lists(&was));
        assert_eq!(look(&mut seen, &list), renamed);
        assert_eq!(look(&mut Seen::default(), &list), renamed, "it was renamed without the plugin");
        let before = list.clone();
        list.slides[4].1 = chapter("The plan", 0);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 | The plan 5");
        assert_eq!(look(&mut seen, &list), Todo::Nothing);

        // Our step is undone, then the user looks at another slide.
        for is_tag_undone in [true, false] {
            let mut seen = Seen { calm: seen.calm.clone(), known: seen.known.clone(), ..Seen::default() };
            let undone = list.undone_to(&before, is_tag_undone).deck();
            assert_eq!(seen.decide(undone.clone(), lists(&undone), Vec::new), Todo::Nothing);
            assert_eq!(seen.decide(undone.clone(), Vec::new(), Vec::new), Todo::Nothing);
            assert_eq!(seen.decide(was.clone(), lists(&was), Vec::new), Todo::Nothing, "and the name of the user, too");
            assert_eq!(seen.decide(undone.clone(), lists(&undone), Vec::new), renamed, "the user does it again");
        }

        // A name of ours that PowerPoint would not take is not one of the user.
        let mut short = SlideList::with_headings();
        short.slides[4].1 = chapter("A long name", 0);
        short.sections[2].1 = "A long".into();
        assert_eq!(short.deck().renamed_in_list(Some(&was)), None);

        let mut empty = SlideList::with_headings();
        empty.sections[2].1 = " ".into();
        assert_eq!(look(&mut calm(&was, lists(&was)), &empty), Todo::Sync, "a section has a name");
    }

    #[test]
    fn headings_the_user_takes_away_stay_away() {
        let mut list = SlideList::with_headings();
        let mut seen = calm(&list.deck(), lists(&list.deck()));
        list.apply(&[Step::Delete(2)]);
        assert_eq!(look(&mut seen, &list), Todo::Nothing);
        let was = list.deck();
        list.slides.push((6, chapter("Money", 0)));
        list.sections[1].2 += 1;
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 5 | Money 6", "only that one");
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 5 | Money 6", "and it is still known after a change of ours");

        list.sections.clear();
        assert_eq!(look(&mut seen, &list), Todo::Nothing);
        let was = list.deck();
        list.slides.push((7, chapter("People", 0)));
        for _ in 0..2 {
            list.write(Some(&was));
            assert_eq!(list.show(), "", "the user wants none, not even for a new section");
        }
    }

    #[test]
    fn an_undo_of_ours_takes_no_headings_away_for_good() {
        let older = SlideList::new(deck().slides);
        for is_tag_undone in [true, false] {
            let was = older.deck();
            let mut now = older.clone();
            now.slides.push((6, chapter("Money", 0)));
            now.write(Some(&was));
            let mut seen = calm(&was, lists(&was));
            assert_eq!(look(&mut seen, &now), Todo::Nothing);
            let mut undone = now.undone_to(&older, is_tag_undone);
            assert_eq!(undone.show(), "");
            assert_eq!(look(&mut seen, &undone), Todo::Nothing);
            undone.slides[4].1 = chapter("Roadmap", 0);
            undone.write(Some(&was));
            assert_eq!(undone.show(), "Default Section 1 | Market 2 3 4 | Roadmap 5", "the next change brings them again");

            // One that we had made anew elsewhere is back as it was, and still known as ours.
            let before = undone.clone();
            let slide = undone.take_out(5);
            undone.put_in(slide, 0, true);
            undone.write(Some(&before.deck()));
            assert_eq!(undone.show(), "Roadmap 5 1 | Market 2 3 4");
            let back = undone.undone_to(&before, is_tag_undone).deck();
            assert!(back.has_only_ours() && back.are_headings_right(None));
        }
    }

    #[test]
    fn a_section_slide_that_is_cut_and_pasted_gets_its_heading_again() {
        let mut list = SlideList::with_headings();
        let was = list.deck();
        let home = list.id("Plan");
        list.take_out(5);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4");
        list.put_in((8, chapter("Plan", 0)), 1, false);
        list.homes.push((8, home));
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Plan 8 | Market 2 3 4");
    }

    #[test]
    fn a_copy_and_a_new_section_get_headings_of_their_own() {
        let mut list = SlideList::with_headings();
        let (was, ids) = (list.deck(), [list.id("Market"), list.id("Plan")]);
        // Duplicate brings the tag along, and so does a slide from another deck.
        list.put_in((6, chapter("Market", 0)), 2, false);
        list.homes.push((6, ids[0].clone()));
        list.put_in((7, chapter("Money", 0)), 6, false);
        list.homes.push((7, "{of another deck}".into()));
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 | Market 6 3 4 | Plan 5 | Money 7");
        assert_eq!([list.id("Market"), list.id("Plan")], ids);

        // PowerPoint puts the new slide under the heading of the plan.
        let mut list = SlideList::with_headings();
        list.put_in((8, chapter("Section 3", 0)), 4, true);
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 | Section 3 8 | Plan 5");
        assert_ne!(list.id("Section 3"), ids[1]);
    }

    #[test]
    fn a_deck_is_not_changed_by_opening_it() {
        let mut older = SlideList::new(deck().slides);
        assert_eq!(look(&mut Seen::default(), &older), Todo::Nothing);
        // Something else in it was not up to date.
        older.write(None);
        assert_eq!((older.show().as_str(), older.listed.as_str()), ("", ""));
        let other = Seen { calm: Some((Deck { path: "/decks/Other.pptx".into(), ..deck() }, Vec::new())), ..Seen::default() };
        assert!(other.calm_at(&older.deck().path).is_none(), "the last look was at another deck");
        assert_eq!(look(&mut Seen::default(), &SlideList::with_headings()), Todo::Nothing);
    }

    #[test]
    fn a_slide_that_lands_under_the_wrong_heading_is_moved_again_together_with_it() {
        let before = SlideList::with_headings();
        let was = before.deck();
        for is_tag_undone in [true, false] {
            // The cover is dropped under the heading of the plan, before its section slide.
            let mut seen = calm(&was, lists(&was));
            let mut list = before.clone();
            let slide = list.take_out(4);
            list.put_in(slide, 3, true);
            assert_eq!(list.show(), "Default Section 1 | Market 2 3 | Plan 4 5");
            let dropped = list.clone();
            assert_eq!(look(&mut seen, &list), Todo::Reorder(vec![1, 2, 3, 4, 5]));
            list.write(Some(&was));
            assert_eq!(list.show(), "Default Section 1 | Market 2 3 4 | Plan 5");
            assert_eq!(list.id("Market"), before.id("Market"));
            assert_eq!(look(&mut seen, &list), Todo::Nothing);

            // Where it could not be put right, no look at another slide tries it again and again.
            let failed = list.undone_to(&dropped, is_tag_undone).deck();
            assert_eq!(seen.decide(failed.clone(), lists(&failed), Vec::new), Todo::Nothing);
            assert_eq!(seen.decide(failed, Vec::new(), Vec::new), Todo::Nothing);
            assert_eq!(look(&mut seen, &list.undone_to(&before, is_tag_undone)), Todo::Nothing);
            seen.was = Some((1, Vec::new()));
            assert_eq!(look(&mut seen, &dropped), Todo::Reorder(vec![1, 2, 3, 4, 5]), "the user drops it there once more");
        }
    }

    #[test]
    fn a_moved_or_deleted_section_slide_is_moved_again_with_the_headings() {
        let before = SlideList::with_headings();
        let was = before.deck();
        let mut list = before.clone();
        let slide = list.take_out(5);
        list.put_in(slide, 1, false);
        assert_eq!(calm(&was, lists(&was)).decide(list.deck(), lists(&was), Vec::new), Todo::Reorder(was.ids()));
        // With its slides and the heading.
        let mut list = before.clone();
        list.take_out(5);
        list.sections.pop();
        assert_eq!(calm(&was, lists(&was)).decide(list.deck(), lists(&was), Vec::new), Todo::Reorder(was.ids()));
        // Undo would only take back the last of two changes.
        list.sections[0].1 = "Intro".into();
        assert_eq!(calm(&was, lists(&was)).decide(list.deck(), lists(&was), Vec::new), Todo::Sync);
    }

    #[test]
    fn headings_follow_slides_into_any_order() {
        let orders = [[1, 5, 2, 3, 4], [5, 1, 2, 3, 4], [2, 3, 4, 5, 1], [3, 2, 1, 5, 4], [5, 4, 3, 2, 1], [1, 3, 4, 2, 5]];
        for (order, joins_next) in orders.iter().flat_map(|order| [(order, true), (order, false)]) {
            let mut list = SlideList::with_headings();
            let was = list.deck();
            list.put_in_order(order, joins_next);
            list.write(Some(&was));
            let mut wanted = String::new();
            for (i, (id, chapter)) in list.slides.iter().enumerate() {
                match chapter {
                    Some(chapter) if chapter.level == 0 => wanted += &format!("{}{} {id}", if i > 0 { " | " } else { "" }, chapter.name),
                    _ if i == 0 => wanted += &format!("Default Section {id}"),
                    _ => wanted += &format!(" {id}"),
                }
            }
            assert_eq!(list.show(), wanted);
            let now = list.deck();
            assert!(now.has_only_ours() && now.are_headings_right(Some(&was)) && now.are_headings_right(Some(&now)), "{wanted}");
        }
    }

    #[test]
    fn no_heading_of_a_section_goes_to_another_one() {
        // The plan moves in front of the market, and PowerPoint puts it under that heading.
        let mut list = SlideList::with_headings();
        let (was, market) = (list.deck(), list.id("Market"));
        list.put_in_order(&[1, 5, 2, 3, 4], true);
        assert_eq!(list.show(), "Default Section 1 | Market 5 2 3 4 | Plan");
        list.write(Some(&was));
        assert_eq!(list.show(), "Default Section 1 | Plan 5 | Market 2 3 4");
        assert_ne!(list.id("Plan"), market, "a link to the market would open the plan");
    }

    #[test]
    fn a_moved_line_leaves_the_sections_of_somebody_else_at_their_slides() {
        let mut list = SlideList::new(deck().slides);
        list.sections = [("{a}", "Start", 1), ("{b}", "Where", 3), ("{c}", "Later", 0), ("{d}", "How", 1)].map(|(id, name, count)| (id.into(), name.into(), count)).to_vec();
        let (was, ids) = (list.deck().sections, list.deck().ids());
        for (order, shown) in [([1, 5, 2, 3, 4], "Start 1 | How 5 | Where 2 3 4 | Later"), ([1, 3, 4, 2, 5], "Start 1 3 4 | Later | Where 2 | How 5")] {
            let mut list = list.clone();
            list.put_in_order(&order, true);
            list.apply(&same_starts(&was, &ids, &list.deck().sections, &order));
            assert_eq!(list.show(), shown);
        }
        // The only section starts at a slide that is no longer the first one.
        let mut list = SlideList::new(vec![(1, chapter("Market", 0)), (2, chapter("Plan", 0))]);
        list.sections = vec![("{a}".into(), "All".into(), 2)];
        let was = list.deck().sections;
        list.put_in_order(&[2, 1], true);
        list.apply(&same_starts(&was, &[1, 2], &list.deck().sections, &[2, 1]));
        assert_eq!(list.show(), "Default Section 2 | All 1");
    }

    #[test]
    fn only_a_section_of_somebody_else_names_the_slides_before_the_first_one() {
        let mut list = SlideList::with_headings();
        assert_eq!(list.deck().text(Field::Section, 1).unwrap().0, "[Section]");
        list.sections[0].0 = "{theirs}".into();
        assert_eq!(list.deck().text(Field::Section, 1).unwrap().0, "Default Section");
    }

    #[test]
    fn the_list_of_our_sections_keeps_those_that_undo_can_bring_back() {
        assert_eq!(list_of("", &["{a}", "{b}"]), "{a} {b}");
        assert_eq!(list_of("-{x} {a} {b}", &["{b}", "{c}"]), "-{x} -{a} {b} {c}");
        assert_eq!(list_of("-{x} {a}", &["{x}"]), "-{a} {x}", "it is back");
        assert!(["{a}", "{x}"].iter().all(|id| is_ours("-{x} {a}", id)) && !is_ours("-{x} {a}", "{b}") && !is_ours("", ""));
        let many: Vec<String> = (0..MOST_GONE + 5).map(|i| format!("{{{i}}}")).collect();
        let list = list_of(&format!("{{old}} {}", many.join(" ")), &["{old}"]);
        assert!(list.starts_with("-{5} ") && list.ends_with(" {old}"), "never one that is there");
    }
}
