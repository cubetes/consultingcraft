//! A tool that needs one thing waits for the click on it, and then goes on by itself.

use crate::arrange::tag;
use crate::deck;
use crate::figures::TAG_FIGURE;
use crate::host::MacPowerPointHost;
use crate::take_over::is_taking_over;
use crate::write_log_line;
use cc_office_com::{Needed, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::TAG_ELEMENT_ID;
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// How long PowerPoint gets to finish what it only does after our call.
const SETTLE: Duration = Duration::from_millis(120);
/// Looks until nothing of ours follows a typing any more. Some of it takes two looks to start.
const CALM: usize = 2;
/// A button comes late rather than never.
const LONGEST: Duration = Duration::from_secs(3);

struct Waiting {
    /// The button that was clicked.
    id: String,
    /// Nil when it only gives PowerPoint a moment.
    what: Option<Needed>,
    since: Instant,
    /// Looks in a row in which we had nothing left to do.
    calm: usize,
    say: String,
    /// The deck and the slide it was clicked on, and what was selected there when last looked at. Only another selection
    /// is an answer.
    seen: Option<((String, u32), Vec<u32>)>,
    is_ready: bool,
}

/// What the panel says, and what it lights up under the pointer.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct WaitingFor {
    pub what: Needed,
    pub say: String,
}

thread_local! {
    /// The button that runs right now. A tool that goes on after the click is none, so it never waits a second time.
    static CLICKED: RefCell<Option<String>> = const { RefCell::new(None) };
    static WAITING: RefCell<Option<Waiting>> = const { RefCell::new(None) };
    /// The button that runs right now was put off, which happens only once.
    static WAS_PUT_OFF: Cell<bool> = const { Cell::new(false) };
}

/// The charts among these shapes, each only once, and the diagrams where one of them will do.
pub(crate) fn those_that_do<'a>(what: Needed, shapes: impl IntoIterator<Item = &'a ShapeSnapshot>) -> Vec<&'a ShapeSnapshot> {
    let mut charts = BTreeSet::new();
    let will_do = |shape: &&'a ShapeSnapshot| match tag(shape, TAG_ELEMENT_ID) {
        Some(chart) => charts.insert(chart),
        None => what == Needed::ChartOrDiagram && tag(shape, TAG_FIGURE).is_some(),
    };
    shapes.into_iter().filter(will_do).collect()
}

/// Runs a button. What another one was waiting for is over.
pub(crate) fn clicked<T>(id: &str, run: impl FnOnce() -> T) -> T {
    stop();
    CLICKED.set(Some(id.into()));
    let done = run();
    CLICKED.set(None);
    done
}

/// The button that runs lacks something, and goes on as soon as it is clicked.
pub(crate) fn begin(what: Needed, say: &str) {
    if let Some(id) = CLICKED.take() {
        WAITING.set(Some(Waiting { id, what: Some(what), since: Instant::now(), calm: 0, say: say.into(), seen: None, is_ready: false }));
    }
}

/// The button that runs starts again when PowerPoint and we are done with what was just typed. We write some of it again,
/// such as the title of the deck: something new in between would lie below it, and the first ⌘Z would change nothing. False when the
/// button has to go on right now.
pub(crate) fn put_off() -> bool {
    let id = if WAS_PUT_OFF.get() { None } else { CLICKED.take() };
    deck::look_soon();
    id.map(|id| WAITING.set(Some(Waiting { id, what: None, since: Instant::now(), calm: 0, say: String::new(), seen: None, is_ready: false }))).is_some()
}

pub(crate) fn stop() {
    WAITING.set(None);
}

/// Each look of the timer at the slide. Gives what is still waited for.
pub(crate) fn follow(host: &MacPowerPointHost, snap: &SelectionSnapshot) -> Option<WaitingFor> {
    if WAITING.with_borrow(Option::is_none) {
        return None;
    }
    let deck = host.deck_path().unwrap_or_default();
    WAITING.with_borrow_mut(|waiting| {
        let now = waiting.as_mut()?;
        let (here, selected) = ((deck, snap.active_slide_id), &snap.selected_shape_ids);
        // The first look comes right after the click on the button.
        let (place, before) = now.seen.get_or_insert_with(|| (here.clone(), selected.clone()));
        if *place != here {
            *waiting = None;
            return None;
        }
        let is_new = before != selected;
        before.clone_from(selected);
        now.is_ready |= match now.what {
            Some(what) => is_new && those_that_do(what, snap.shapes.iter().filter(|s| selected.contains(&s.shape_id))).len() == 1,
            None => {
                now.calm = if deck::has_looked() && !is_taking_over() { now.calm + 1 } else { 0 };
                // What PowerPoint did by when can only be seen live.
                let (slide, kind, is_ours) = (snap.active_slide_id, snap.selection_kind, is_taking_over());
                write_log_line(&format!("event=put_off id={} ms={} slide={slide} selection={kind:?} taking_over={is_ours} calm={}", now.id, now.since.elapsed().as_millis(), now.calm));
                now.calm >= CALM && now.since.elapsed() >= SETTLE || now.since.elapsed() >= LONGEST
            }
        };
        now.what.filter(|_| !now.is_ready).map(|what| WaitingFor { what, say: now.say.clone() })
    })
}

/// Runs the button again when what it needs is there.
pub(crate) fn go_on(run: impl FnOnce(&str)) {
    if let Some(ready) = WAITING.with_borrow_mut(|waiting| waiting.take_if(|now| now.is_ready)) {
        // One that was put off has not been tried yet, so it may still wait for a click.
        let was_put_off = ready.what.is_none();
        WAS_PUT_OFF.set(was_put_off);
        CLICKED.set(was_put_off.then(|| ready.id.clone()));
        run(&ready.id);
        CLICKED.set(None);
        WAS_PUT_OFF.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::tests::shape;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use crate::overlay_bridge::tests::NOTES;
    use crate::{answer_dialog, tell};
    use cc_office_com::{HostError, SelectionKind};

    const PLAN: &[(&str, &str)] = &[("FullName", "/Plan.pptx")];
    const OTHER: &[(&str, &str)] = &[("FullName", "/Other.pptx")];
    const SAY: &str = "Click the chart you want to link.";

    /// Two charts of two shapes each, a box and a diagram, and these of them selected.
    fn slide(slide_id: u32, selected: &[u32]) -> SelectionSnapshot {
        let chart = |id, name| shape(id, &[(TAG_ELEMENT_ID, name)]);
        let shapes = vec![chart(1, "a"), chart(2, "a"), chart(3, "b"), chart(4, "b"), shape(5, &[]), shape(6, &[(TAG_FIGURE, "{}")])];
        SelectionSnapshot { active_slide_id: slide_id, active_slide_index: 1, zoom_percent: 100.0, selection_kind: SelectionKind::Shapes, selected_shape_ids: selected.to_vec(), shapes }
    }

    fn missing(what: Needed) -> HostError {
        HostError::Missing { what, say: SAY.into() }
    }

    /// Clicks a button that lacks its chart while this is selected, does the rest, and tells how often the tool went on.
    /// Each look is one of the timer.
    fn runs(what: Needed, before: &[u32], then: impl FnOnce(&mut dyn FnMut(&SelectionSnapshot) -> Option<WaitingFor>)) -> usize {
        let mut count = 0;
        with_fake(None, &[], |app| {
            fake_says(&[], PLAN);
            let host = fake_host(app);
            clicked("ccBtnNewExcelLink", || tell("dialog", &missing(what)));
            let mut look = |snap: &SelectionSnapshot| {
                let waits = follow(&host, snap);
                go_on(|id| {
                    assert_eq!(id, "ccBtnNewExcelLink");
                    count += 1;
                });
                waits
            };
            assert_eq!(look(&slide(7, before)), Some(WaitingFor { what, say: SAY.into() }));
            then(&mut look);
        });
        stop();
        count
    }

    #[test]
    fn the_tool_goes_on_once_after_the_click() {
        NOTES.take();
        let went_on = runs(Needed::Chart, &[], |look| {
            assert!(look(&slide(7, &[])).is_some());
            assert!(look(&slide(7, &[5])).is_some(), "a box is no chart");
            assert_eq!(look(&slide(7, &[3])), None);
            assert_eq!(look(&slide(7, &[1])), None, "the selection changes twice");
            assert_eq!(look(&slide(7, &[3, 4])), None);
        });
        assert_eq!((went_on, NOTES.take()), (1, vec![format!("0 {SAY}")]));
    }

    #[test]
    fn nothing_that_was_selected_before_is_taken() {
        assert_eq!(runs(Needed::Chart, &[1], |look| assert!((0..9).all(|_| look(&slide(7, &[1])).is_some()))), 0);
        assert_eq!(runs(Needed::Chart, &[1], |look| [[].as_slice(), &[1]].iter().for_each(|ids| drop(look(&slide(7, ids))))), 1, "but clicked anew it is");
    }

    #[test]
    fn only_one_of_the_right_kind_will_do() {
        let will_do = |what, ids: &[u32]| runs(what, &[], |look| drop(look(&slide(7, ids)))) == 1;
        assert!(will_do(Needed::Chart, &[1, 2, 5]), "all of a chart, and a box");
        assert!(!will_do(Needed::Chart, &[2, 3]), "nobody knows which of the two");
        assert!(!will_do(Needed::Chart, &[6]) && will_do(Needed::ChartOrDiagram, &[6]) && will_do(Needed::ChartOrDiagram, &[4]));
        assert!(!will_do(Needed::ChartOrDiagram, &[1, 6]));
    }

    #[test]
    fn everything_else_ends_the_waiting() {
        type Look<'a> = &'a mut dyn FnMut(&SelectionSnapshot) -> Option<WaitingFor>;
        let ends: [(&str, fn(Look)); 6] = [
            ("another slide", |look| assert_eq!(look(&slide(8, &[])), None)),
            ("another slide, with its chart selected", |look| assert_eq!(look(&slide(8, &[1])), None)),
            ("another deck", |look| {
                fake_says(&[], OTHER);
                assert_eq!(look(&slide(7, &[1])), None, "its slides have the same ids");
                fake_says(&[], PLAN);
            }),
            ("Escape or the cross", |_| answer_dialog(&serde_json::from_str(r#"{"id": "stop_waiting"}"#).unwrap())),
            ("another button", |_| clicked("ccBtnVerifyNative", || ())),
            ("a button of PowerPoint", |_| assert_eq!(crate::cc_ppt_command_repurpose(c"ObjectsGroup".as_ptr(), std::ptr::null_mut()), 0)),
        ];
        for (name, end) in ends {
            let went_on = runs(Needed::Chart, &[], |look| {
                end(look);
                assert_eq!(look(&slide(7, &[1])), None, "{name}");
            });
            assert_eq!(went_on, 0, "{name}");
        }
    }

    #[test]
    fn a_tool_that_fails_again_does_not_wait_again() {
        with_fake(None, &[], |app| {
            fake_says(&[], PLAN);
            let host = fake_host(app);
            clicked("ccBtnNewExcelLink", || tell("dialog", &missing(Needed::Chart)));
            assert!(follow(&host, &slide(7, &[])).is_some());
            assert!(follow(&host, &slide(7, &[1])).is_none());
            let mut count = 0;
            go_on(|_| {
                count += 1;
                tell("dialog", &missing(Needed::Chart));
            });
            assert_eq!((count, follow(&host, &slide(7, &[3]))), (1, None));
            go_on(|_| panic!("a loop"));
            // Nor does the answer to a question, as no button would run again.
            tell("csv", &missing(Needed::Chart));
            assert_eq!(follow(&host, &slide(7, &[])), None);
        });
    }
}
