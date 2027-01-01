//! Changes PowerPoint makes to one part of a chart, and the whole chart takes over: a font, typed text, a move, a layer.
//! The same goes for a box of a grid, which can be deleted too, and for a shape with a connector that is moved.
//!
//! PowerPoint closes its undo steps, so an edit of ours cannot join one. Its steps are undone instead, and the chart does
//! all of it in a step of its own. PowerPoint undoes only after our call returned, so this goes on from look to look.

use crate::arrange::{self, tag};
use crate::chart_host;
use crate::com::ComVariant;
use crate::host::MacPowerPointHost;
use crate::links::{self, TAG_LINK};
use crate::{deck, smart, write_log_line};
use cc_office_com::{HostError, SelectionKind, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::TAG_ELEMENT_ID;
use std::cell::RefCell;
use std::collections::BTreeSet;

/// Typing with corrections takes a few steps.
const MOST_STEPS: usize = 20;
/// Looks at the slide without a change until PowerPoint counts as done.
const PATIENCE: usize = 4;

#[derive(Debug, PartialEq)]
enum Next {
    Wait,
    Undo,
    Redo(usize),
    Edit,
}

struct Undoing {
    /// The slide before PowerPoint changed it.
    goal: Vec<ShapeSnapshot>,
    last: Vec<ShapeSnapshot>,
    /// The charts, grids, moved shapes ("#7") and pasted ones ("+7") that take over.
    owners: Vec<String>,
    undone: usize,
    idle: usize,
    has_given_up: bool,
}

impl Undoing {
    /// None when undoing would not lead back, or would also take back something else.
    fn new(goal: Vec<ShapeSnapshot>, now: &[ShapeSnapshot], owners: Vec<String>) -> Option<Undoing> {
        let undoing = Undoing { goal, last: now.to_vec(), owners, undone: 0, idle: 0, has_given_up: false };
        (undoing.goal != now && undoing.is_about_the_owners(now)).then_some(undoing)
    }

    /// Whether only parts of the charts and grids differ from the goal, and nothing came or went but what was pasted and a
    /// deleted box.
    /// Every shape above a restacked one gets another place too.
    fn is_about_the_owners(&self, now: &[ShapeSnapshot]) -> bool {
        let is_pasted = |s: &ShapeSnapshot| self.owners.contains(&format!("+{}", s.shape_id));
        let ids = |shapes: &[ShapeSnapshot]| shapes.iter().filter(|s| !is_pasted(s)).map(|s| s.shape_id).collect::<BTreeSet<u32>>();
        let grid = |s: &ShapeSnapshot| smart::cell(s).map(|cell| cell.grid).filter(|grid| self.owners.contains(grid));
        let is_own = |s: &ShapeSnapshot| tag(s, TAG_ELEMENT_ID).is_some_and(|id| self.owners.iter().any(|o| o == id)) || grid(s).is_some() || self.is_moved(s) || is_pasted(s);
        let others = |shapes: &[ShapeSnapshot]| -> Vec<ShapeSnapshot> {
            let mut others: Vec<_> = shapes.iter().filter(|s| !is_own(s)).map(|s| ShapeSnapshot { z_order: 0, ..s.clone() }).collect();
            others.sort_by_key(|s| s.shape_id);
            others
        };
        let gone = self.goal.iter().filter(|s| now.iter().all(|n| n.shape_id != s.shape_id));
        ids(now).is_subset(&ids(&self.goal)) && gone.into_iter().all(|s| grid(s).is_some()) && others(now) == others(&self.goal)
    }

    /// A shape on its own, or a connector, which follows what it is attached to.
    fn is_moved(&self, s: &ShapeSnapshot) -> bool {
        tag(s, TAG_LINK).is_some() || self.owners.contains(&format!("#{}", s.shape_id))
    }

    fn next(&mut self, now: &[ShapeSnapshot]) -> Next {
        if now == self.goal || !self.is_about_the_owners(now) {
            return Next::Edit;
        }
        let has_changed = now != self.last;
        self.last = now.to_vec();
        self.idle = if has_changed { 0 } else { self.idle + 1 };
        if has_changed && !self.has_given_up {
            self.undone += 1;
            if self.undone < MOST_STEPS {
                return Next::Undo;
            }
        }
        if self.idle < PATIENCE {
            return Next::Wait;
        }
        if self.has_given_up || self.undone == 0 {
            return Next::Edit;
        }
        (self.has_given_up, self.idle) = (true, 0);
        Next::Redo(self.undone)
    }
}

type Edit = Box<dyn FnOnce(&MacPowerPointHost) -> Result<(), HostError>>;

struct TakeOver {
    /// The path of the deck. Another one may have slides and shapes with the same ids.
    deck: String,
    is_deck_wide: bool,
    snap: SelectionSnapshot,
    undoing: Undoing,
    edit: Edit,
}

thread_local! {
    static TAKE_OVER: RefCell<Option<TakeOver>> = const { RefCell::new(None) };
}

impl MacPowerPointHost {
    /// Lets `edit` make a change of PowerPoint's that is on the slide now, for all of a chart or grid. It has to work
    /// whether or not that change is still there. `was` is the slide before it, when that is known.
    pub(crate) fn take_over(
        &self,
        snap: &SelectionSnapshot,
        was: Option<Vec<ShapeSnapshot>>,
        owners: Vec<String>,
        edit: impl FnOnce(&MacPowerPointHost) -> Result<(), HostError> + 'static,
    ) -> Result<(), HostError> {
        self.take_over_for(false, snap, was, owners, edit)
    }

    /// With `is_deck_wide` the edit does not wait for the slide it started on when the user leaves that.
    pub(crate) fn take_over_for(
        &self,
        is_deck_wide: bool,
        snap: &SelectionSnapshot,
        was: Option<Vec<ShapeSnapshot>>,
        owners: Vec<String>,
        edit: impl FnOnce(&MacPowerPointHost) -> Result<(), HostError> + 'static,
    ) -> Result<(), HostError> {
        match was.and_then(|goal| Undoing::new(goal, &snap.shapes, owners)) {
            Some(undoing) => {
                let deck = self.deck_path()?;
                if self.press("Undo") {
                    TAKE_OVER.set(Some(TakeOver { deck, is_deck_wide, snap: snap.clone(), undoing, edit: Box::new(edit) }));
                    Ok(())
                } else {
                    edit(self)
                }
            }
            None => edit(self),
        }
    }

    /// `true` while a change is being taken over, and the slide says nothing about what the user did.
    pub(crate) fn keep_taking_over(&self, now: &SelectionSnapshot) -> bool {
        let Some(mut going) = TAKE_OVER.take() else { return false };
        if !going.is_here(self) {
            // Waits until that deck is back in front.
            TAKE_OVER.set(Some(going));
            return false;
        }
        // Charts on two slides may share a name.
        let is_on_slide = going.snap.active_slide_id == now.active_slide_id;
        if !is_on_slide {
            if going.is_deck_wide {
                going.finish(self);
                return true;
            }
            forget_looks();
            return false;
        }
        match going.undoing.next(&now.shapes) {
            Next::Wait => {}
            Next::Undo => {
                self.press("Undo");
            }
            Next::Redo(steps) => (0..steps).for_each(|_| {
                self.press("RedoOrRepeat");
            }),
            Next::Edit => {
                going.finish(self);
                return true;
            }
        }
        TAKE_OVER.set(Some(going));
        true
    }

    /// Before any other edit of a chart, which would otherwise be undone along with PowerPoint's.
    pub(crate) fn finish_taking_over(&self) {
        let Some(going) = TAKE_OVER.take() else { return };
        if going.is_here(self) {
            going.finish(self);
        } else {
            TAKE_OVER.set(Some(going));
        }
    }

    pub(crate) fn press(&self, button: &str) -> bool {
        let bars = self.app.get_dispatch("CommandBars");
        bars.and_then(|bars| bars.call_method("ExecuteMso", &[ComVariant::from_str(button, self.app.ops())])).is_ok()
    }

    /// Undoing selects what was undone.
    pub(crate) fn select_again(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        match snap.selection_kind {
            SelectionKind::None => {
                self.app.get_dispatch("ActiveWindow")?.get_dispatch("Selection")?.call_method("Unselect", &[])?;
            }
            SelectionKind::Shapes => self.select_shapes(&snap.selected_shape_ids)?,
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn select_shapes(&self, ids: &[u32]) -> Result<(), HostError> {
        // A chart has hundreds of shapes, too many to look for each on its own.
        let stack = self.slide_stack(&self.active_slide()?)?;
        for (i, id) in ids.iter().enumerate() {
            let replaces = ComVariant::from_i32(if i == 0 { -1 } else { 0 }, self.app.ops());
            let (_, shape) = stack.iter().find(|(have, _)| have == id).ok_or_else(|| HostError::Internal(format!("shape id {id} not found")))?;
            shape.call_method("Select", &[replaces])?;
        }
        Ok(())
    }
}

impl TakeOver {
    fn is_here(&self, host: &MacPowerPointHost) -> bool {
        host.deck_path().is_ok_and(|path| path == self.deck)
    }

    fn finish(self, host: &MacPowerPointHost) {
        let select_again = || if host.active_slide_id() == Some(self.snap.active_slide_id) { host.select_again(&self.snap) } else { Ok(()) };
        if let Err(err) = (self.edit)(host).and_then(|_| select_again()) {
            write_log_line(&format!("event=take_over_err err=\"{err}\""));
        }
        forget_looks();
    }
}

/// After an edit of ours, or a moment in which the user may have done anything: undoing up to an earlier look would take
/// that back too.
pub(crate) fn forget_looks() {
    forget_charts();
    smart::forget_looks();
    links::forget_looks();
    deck::forget_looks();
}

/// The same on a slide without charts.
pub(crate) fn forget_charts() {
    arrange::forget_looks();
    chart_host::forget_looks();
}

pub(crate) fn is_taking_over() -> bool {
    TAKE_OVER.with_borrow(Option::is_some) || deck::is_ordering()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smart::TAG_CELL;
    use cc_office_com::RectPt;

    fn shape(shape_id: u32, chart: Option<&str>, text: &str) -> ShapeSnapshot {
        ShapeSnapshot {
            shape_id,
            name: String::new(),
            bounds_pt: RectPt { left: 0.0, top: 0.0, width: 10.0, height: 10.0 },
            z_order: shape_id as i32,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: true,
            text: Some(text.into()),
            tags: chart.map(|id| (TAG_ELEMENT_ID.to_string(), id.to_string())).into_iter().collect(),
        }
    }

    /// A label of a chart next to a text box that has nothing to do with it.
    fn slide(label: &str, text_box: &str) -> Vec<ShapeSnapshot> {
        vec![shape(1, Some("cc_chart_1"), label), shape(2, None, text_box)]
    }

    fn undoing(label: &str, text_box: &str) -> Option<Undoing> {
        Undoing::new(slide("Raven", "Note"), &slide(label, text_box), vec!["cc_chart_1".into()])
    }

    #[test]
    fn typing_is_undone_step_by_step_until_the_label_is_back() {
        let mut typing = undoing("Rover one", "Note").unwrap();
        let labels = ["Rover one", "Rover ", "Rover ", "Rover two", "Raven"];
        let steps = labels.map(|label| typing.next(&slide(label, "Note")));
        assert_eq!(steps, [Next::Wait, Next::Undo, Next::Wait, Next::Undo, Next::Edit], "asks again only once the last undo is seen");
    }

    #[test]
    fn a_deleted_step_comes_back_before_the_others_close_ranks() {
        let step = |id: u32, left: f64| {
            let cell = format!(r#"{{"grid":"g1","kind":"flow","place":[{id},0],"want":[160,60],"at":[[{left},160],[0,60]]}}"#);
            let mut step = shape(id, None, "Step");
            step.bounds_pt.left = left;
            step.tags.push((TAG_CELL.into(), cell));
            step
        };
        let was = vec![step(1, 0.0), step(2, 150.0), shape(3, None, "Note")];
        let now = vec![step(1, 0.0), shape(3, None, "Note")];
        let mut gone = Undoing::new(was.clone(), &now, vec!["g1".into()]).expect("the step belongs to the flow");
        let steps = [&now, &was].map(|look| gone.next(look));
        assert_eq!(steps, [Next::Wait, Next::Edit]);

        let note_gone = vec![step(1, 0.0)];
        assert!(Undoing::new(was.clone(), &note_gone, vec!["g1".into()]).is_none(), "the note went with it");
        assert!(Undoing::new(now, &was, vec!["g1".into()]).is_none(), "undoing would take back a step that was added");
        let part_gone = vec![shape(2, None, "Note")];
        assert!(Undoing::new(slide("Raven", "Note"), &part_gone, vec!["cc_chart_1".into()]).is_none(), "a chart draws its parts itself");
    }

    #[test]
    fn after_an_edit_of_ours_no_look_at_the_slide_leads_back_past_it() {
        crate::links::tests::see_a_calm_slide();
        forget_looks();
        assert!(!crate::links::tests::knows_a_way_back(), "a chart was moved, and undoing would take back its record too");
    }

    #[test]
    fn a_connector_follows_the_box_it_is_attached_to() {
        let mut was = slide("Raven", "Note");
        was.push(ShapeSnapshot { tags: vec![(TAG_LINK.into(), "1".into())], ..shape(3, None, "") });
        let mut now = was.clone();
        (now[1].bounds_pt.left, now[2].bounds_pt.width) = (90.0, 80.0);
        assert!(Undoing::new(was.clone(), &now, vec!["#2".into()]).is_some());
        assert!(Undoing::new(was, &now, vec!["#1".into()]).is_none(), "another shape was moved");
    }

    #[test]
    fn what_does_not_lead_back_is_done_again() {
        let mut lost = undoing("Rover", "Note").unwrap();
        assert_eq!(lost.next(&slide("Rob", "Note")), Next::Undo);
        let steps: Vec<Next> = (0..PATIENCE).map(|_| lost.next(&slide("Rob", "Note"))).collect();
        assert_eq!(steps.last(), Some(&Next::Redo(1)), "one undo was seen, the second did nothing");
        assert_eq!(lost.next(&slide("Rover", "Note")), Next::Wait, "done again, and not undone once more");
        let steps: Vec<Next> = (0..PATIENCE).map(|_| lost.next(&slide("Rover", "Note"))).collect();
        assert_eq!(steps.last(), Some(&Next::Edit), "the chart still takes the change over");

        let mut stuck = undoing("Rover", "Note").unwrap();
        let steps: Vec<Next> = (0..PATIENCE).map(|_| stuck.next(&slide("Rover", "Note"))).collect();
        assert_eq!(steps.last(), Some(&Next::Edit), "nothing was undone, so nothing is done again");

        let mut endless = undoing("Rover", "Note").unwrap();
        let undos = (0..99).filter(|i| endless.next(&slide(&format!("Rover {i}"), "Note")) == Next::Undo).count();
        assert!(undos < MOST_STEPS);
    }

    #[test]
    fn nothing_but_the_chart_is_ever_undone() {
        assert!(undoing("Rover", "Another note").is_none(), "one command changed both");
        assert!(undoing("Raven", "Note").is_none(), "no way back to go");
        let other_deck = [slide("Rover", "Note"), vec![shape(3, Some("cc_chart_1"), "More")]].concat();
        assert!(Undoing::new(slide("Raven", "Note"), &other_deck, vec!["cc_chart_1".into()]).is_none(), "slides of two decks may share a number");
        let mut typing = undoing("Rover one", "Note").unwrap();
        assert_eq!(typing.next(&slide("Rover one", "Another note")), Next::Edit, "the user is already doing something else");
        let mut restacked = slide("Raven", "Note");
        (restacked[0].z_order, restacked[1].z_order) = (2, 1);
        restacked.reverse();
        assert!(Undoing::new(slide("Raven", "Note"), &restacked, vec!["cc_chart_1".into()]).is_some());
    }

    #[test]
    fn switching_slides_mid_takeover_abandons_slide_local_takeover() {
        use crate::art::tests::{fake_host, fake_says, with_fake};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        TAKE_OVER.set(None);
        with_fake(None, &[("SlideID", 1)], |app| {
            fake_says(&[("SlideID", 1)], &[("FullName", "/Plan.pptx")]);
            let host = fake_host(app);
            let ran = Arc::new(AtomicBool::new(false));
            let ran_clone = ran.clone();
            let snap = SelectionSnapshot {
                active_slide_id: 1,
                active_slide_index: 1,
                zoom_percent: 100.0,
                selection_kind: SelectionKind::Shapes,
                selected_shape_ids: vec![1],
                shapes: slide("Rover", "Note"),
            };
            host.take_over(&snap, Some(slide("Raven", "Note")), vec!["cc_chart_1".into()], move |_| {
                ran_clone.store(true, Ordering::SeqCst);
                Ok(())
            })
            .unwrap();
            assert!(is_taking_over());

            // Switching to another slide abandons the slide-local takeover instead of parking forever.
            let other_slide = SelectionSnapshot { active_slide_id: 2, active_slide_index: 2, ..snap };
            assert!(!host.keep_taking_over(&other_slide));
            assert!(!is_taking_over());
            assert!(!ran.load(Ordering::SeqCst));
        });
        TAKE_OVER.set(None);
    }
}
