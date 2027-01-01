//! Taking back what we did: the Undo button of a message, and Stop in a job that goes slide by slide. Both press
//! PowerPoint's own Undo, so our step must still be the last one.

use crate::com::{ComDispatch, ComVariant};
use crate::host::MacPowerPointHost;
use crate::overlay_bridge::job_step;
use crate::take_over::forget_looks;
use crate::{hint, note, note_with, write_log_line};
use cc_office_com::{HostError, OfficeHost, SelectionSnapshot, ShapeSnapshot};
use std::collections::BTreeMap;

/// How the deck stood after the step that a message can take back.
// lean: a new format of words, tables, notes or masters is only seen when PowerPoint renames its Undo button.
pub(crate) struct Offer {
    /// The number of our edits, the deck and its slides.
    at: (usize, String, Vec<u32>),
    /// What the first look after the step found: the names of the Undo and Redo buttons, and of each slide how many
    /// shapes it has and those that could be read.
    names: [Option<String>; 2],
    slides: BTreeMap<u32, (i32, Vec<ShapeSnapshot>)>,
}

/// For the log, without any text of the deck.
fn offer_ended(changed: &[&str]) {
    let line = format!("event=offer_ended changed={}", changed.join(","));
    #[cfg(test)]
    tests::ENDED.with_borrow_mut(|ended| ended.push(line.clone()));
    write_log_line(&line);
}

/// Which buttons say that our step is no longer the last one. What a busy PowerPoint does not say is neither kept nor compared.
fn changed_names(first: &mut [Option<String>; 2], now: [Option<String>; 2]) -> Vec<&'static str> {
    let mut changed = Vec::new();
    for ((first, now), what) in first.iter_mut().zip(&now).zip(["undo_name", "redo_name"]) {
        let Some(now) = now else { continue };
        // After our step there is nothing to redo. A "Redo" at the first look is from before it, and PowerPoint renames it late.
        // lean: known in English only, as "Repeat" below.
        if first.as_ref().is_some_and(|name| name.starts_with("Redo")) && !now.starts_with("Redo") {
            *first = Some(now.clone());
        }
        if first.get_or_insert_with(|| now.clone()) != now {
            changed.push(what);
        }
    }
    // With nothing to redo the button offers to repeat something, and that alone gets another name now and then. With a word
    // of our step in it ("Undo Format Object", "Redo Format Object") somebody took our step back. The Undo button does not tell when
    // the step before was ours, too.
    let ours: Vec<&str> = first[0].iter().flat_map(|name| name.split_whitespace()).collect();
    // lean: "Repeat" is known in English only. Elsewhere a click can still end the offer; add the other words when somebody meets it.
    let is_ours = |name: &String| !name.starts_with("Repeat ") && (ours.len() < 2 || name.split_whitespace().any(|word| ours.contains(&word)));
    changed.retain(|what| *what != "redo_name" || now[1].as_ref().is_some_and(is_ours));
    changed
}

impl MacPowerPointHost {
    fn deck_now(&self) -> Result<(usize, String, Vec<u32>), HostError> {
        Ok((self.edits.get(), self.deck_path()?, self.slide_ids()?))
    }

    /// PowerPoint names its buttons after the step they would undo or redo.
    fn undo_names(&self) -> [Option<String>; 2] {
        let bars = self.app.get_dispatch("CommandBars").ok();
        ["Undo", "RedoOrRepeat"].map(|button| bars.as_ref()?.call_method("GetLabelMso", &[ComVariant::from_str(button, self.app.ops())]).ok()?.as_string())
    }

    /// Says what was done. The message can take it back.
    pub(crate) fn offer_undo(&self, text: &str) {
        if self.remember_step() { note_with(text, "Undo", "undo") } else { note(text) }
    }

    /// From now on this step can be taken back. False when PowerPoint does not say where we are.
    pub(crate) fn remember_step(&self) -> bool {
        let at = self.deck_now().ok();
        let is_known = at.is_some();
        self.offer.replace(at.map(|at| Offer { at, names: [None, None], slides: BTreeMap::new() }));
        is_known
    }

    /// Whether this edit of ours can still be taken back.
    pub(crate) fn is_last_step(&self, edit: usize) -> bool {
        self.edits.get() == edit && self.offer.borrow().is_some()
    }

    /// Whether there is a step that the Undo button of a message can take back.
    pub(crate) fn has_offer(&self) -> bool {
        self.offer.borrow().is_some()
    }

    /// Ends the offer when something changed since the first look at this slide. What a busy PowerPoint does not say is
    /// neither kept nor compared.
    pub(crate) fn watch_offer(&self, snap: &SelectionSnapshot) {
        if self.offer.borrow().is_none() {
            return;
        }
        let names = self.undo_names();
        let count = self.current_slide().and_then(|slide| slide.get_dispatch("Shapes")?.get_i32("Count"));
        let mut open = self.offer.borrow_mut();
        let Some(offer) = open.as_mut() else { return };
        let mut changed = changed_names(&mut offer.names, names);
        if let Some(count) = count.ok().filter(|_| snap.active_slide_id != 0) {
            let (first_count, first) = offer.slides.entry(snap.active_slide_id).or_insert_with(|| (count, snap.shapes.clone()));
            // A shape that cannot be read is left out of a look.
            // lean: so is a hidden one, and hiding a shape is only seen when PowerPoint renames its Undo button.
            let has_gap = *first_count == count && first.len() != snap.shapes.len();
            let is_as_now = |s: &ShapeSnapshot| snap.shapes.iter().all(|now| now.shape_id != s.shape_id || now == s);
            let is_same = if has_gap { first.iter().all(is_as_now) } else { *first_count == count && *first == snap.shapes };
            if !is_same {
                changed.push("shapes");
            } else if first.len() < snap.shapes.len() {
                *first = snap.shapes.clone();
            }
        }
        if !changed.is_empty() {
            offer_ended(&changed);
            *open = None;
        }
    }

    /// The Undo button of the message. It works once.
    pub(crate) fn take_back(&self) -> Result<(), HostError> {
        if let Ok(snap) = self.selection_snapshot() {
            self.watch_offer(&snap);
        }
        let is_last = self.offer.take().is_some_and(|Offer { at, .. }| {
            let changed = self.deck_now().map_or(vec!["unknown"], |now| {
                let parts = [("edits", now.0 != at.0), ("deck", now.1 != at.1), ("slides", now.2 != at.2)];
                parts.into_iter().filter(|(_, is_other)| *is_other).map(|(what, _)| what).collect()
            });
            if !changed.is_empty() {
                offer_ended(&changed);
            }
            changed.is_empty()
        });
        if is_last && self.press("Undo") { Ok(()) } else { Err(hint("Something has changed since then. Press ⌘Z to go back step by step.")) }
    }

    /// Goes through the deck slide by slide, as one step to undo. `at_last` does what belongs to the whole deck, and says
    /// what was done. After Stop or an error everything is put back.
    pub(crate) fn job(&self, on_slide: impl Fn(usize, u32, &ComDispatch) -> Result<(), HostError>, at_last: impl FnOnce() -> Result<String, HostError>) -> Result<(), HostError> {
        let slides = self.slides()?;
        let goes_on = |done: usize| job_step(done as i32, slides.len() as i32);
        let (mut place, mut has_changed) = (String::from("The deck"), false);
        let run = || {
            for (i, (id, slide)) in slides.iter().enumerate() {
                if !goes_on(i) {
                    return Ok(None);
                }
                place = format!("Slide {}", i + 1);
                on_slide(i + 1, *id, slide)?;
            }
            place = "The deck".into();
            if goes_on(slides.len()) { at_last().map(Some) } else { Ok(None) }
        };
        let result = self.with_undo_transaction("ConsultingCraft Job", || {
            let before = self.edits.get();
            let result = run();
            has_changed = self.edits.get() != before;
            result
        });
        forget_looks();
        let err = match result {
            Ok(Some(text)) => {
                // Undo would take back an earlier step when nothing changed.
                if has_changed { self.offer_undo(&text) } else { note(&text) }
                return Ok(());
            }
            Ok(None) => None,
            Err(err) => Some(err),
        };
        let now = if !has_changed || self.press("Undo") { "Everything is as it was." } else { "Press ⌘Z to put everything back." };
        let Some(err) = err else { return Err(hint(&format!("Stopped. {now}"))) };
        write_log_line(&format!("event=job_err place=\"{place}\" err=\"{err}\""));
        let why = match &err {
            HostError::InvalidArgument(why) | HostError::Unsupported(why) | HostError::Hint(why) => why,
            _ => "PowerPoint did not accept the change.",
        };
        Err(HostError::Unsupported(format!("{place} could not be changed. {why} {now}")))
    }

    /// Something in the deck is different now.
    pub(crate) fn count_edit(&self) {
        self.edits.set(self.edits.get() + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::changed_names;
    use crate::art::tests::{fake_host, fake_refuses, fake_says, times, with_fake};
    use crate::host::MacPowerPointHost;
    use crate::overlay_bridge::tests::{NOTES, STEP};
    use crate::dialog::Answer;
    use cc_core::decimals::DecimalMode;
    use cc_office_com::OfficeHost;
    use std::cell::RefCell;

    thread_local! {
        /// The lines for the log about offers that ended.
        pub(super) static ENDED: RefCell<Vec<String>> = RefCell::default();
    }

    type Numbers = &'static [(&'static str, i32)];
    type Texts = &'static [(&'static str, &'static str)];
    const SLIDE: Numbers = &[("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("ViewType", 9)];
    const MOVED: Numbers = &[("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 11), ("Top", 10), ("Width", 50), ("Height", 50), ("ViewType", 9)];
    const OTHER_SLIDES: Numbers = &[("Count", 1), ("SlideID", 8), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("ViewType", 9)];
    const PLAN: Texts = &[("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Run Macro")];

    /// How often Undo is pressed when the button is clicked, after a poll of the slide and whatever else happened.
    fn pressed(then: impl FnOnce(&MacPowerPointHost)) -> usize {
        let run = |app: &_| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            host.offer_undo("Done.");
            host.watch_offer(&host.selection_snapshot().unwrap());
            then(&host);
            let answer = host.take_back();
            assert!(answer.is_ok() || answer.unwrap_err().to_string().contains("⌘Z"));
        };
        times(&with_fake(None, SLIDE, run).0, "ExecuteMso")
    }

    #[test]
    fn undo_is_pressed_only_while_nothing_came_after() {
        assert_eq!(pressed(|_| {}), 1);
        assert_eq!(pressed(|host| host.with_undo_transaction("", || ())), 0, "an edit of ours");
        assert_eq!(pressed(|_| fake_says(MOVED, PLAN)), 0, "a shape was moved");
        assert_eq!(pressed(|_| fake_says(OTHER_SLIDES, PLAN)), 0, "a slide came or went");
        assert_eq!(pressed(|_| fake_says(SLIDE, &[("FullName", "/Other.pptx"), ("GetLabelMso", "Undo Run Macro")])), 0, "another deck");
        assert_eq!(pressed(|_| fake_says(SLIDE, &[("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Bold")])), 0, "PowerPoint would undo something else");
        assert_eq!(pressed(|host| host.take_back().unwrap()), 1, "a second click");
    }

    #[test]
    fn the_panel_hears_that_our_step_was_taken_back_on_another_slide() {
        with_fake(None, SLIDE, |app: &_| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            assert!(!host.has_offer());
            host.offer_undo("Slide 3 is new.");
            host.watch_offer(&host.selection_snapshot().unwrap());
            assert!(host.has_offer(), "nothing has happened yet");
            fake_says(OTHER_SLIDES, &[("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Bold")]);
            host.watch_offer(&host.selection_snapshot().unwrap());
            assert!(!host.has_offer(), "⌘Z took the slide away, and another one is in view");
        });
    }

    #[test]
    fn a_new_name_of_the_redo_button_counts_only_when_our_step_was_taken_back() {
        let changed = |undo: &str, redo: &str, undo_now: &str, redo_now: &str| {
            let names = |undo: &str, redo: &str| [undo, redo].map(|name| (!name.is_empty()).then(|| name.to_string()));
            changed_names(&mut names(undo, redo), names(undo_now, redo_now)).join(",")
        };
        // The names are those of PowerPoint for Mac.
        const OURS: &str = "Undo Format Object";
        assert_eq!(changed(OURS, "Can't Repeat", OURS, "Repeat Typing"), "", "a click on a text; PowerPoint refused here on 2026-12-24");
        assert_eq!(changed(OURS, "Can't Repeat", OURS, "Repeat Format Object"), "", "a click on a box, which could get the same");
        assert_eq!(changed(OURS, "Can't Repeat", OURS, "Redo Format Object"), "redo_name", "⌘Z, and the step before is ours, too");
        assert_eq!(changed(OURS, "Can't Repeat", "Undo Typing", "Redo Format Object"), "undo_name,redo_name", "⌘Z, and the step before is another one");
        assert_eq!(changed(OURS, "Can't Repeat", "Undo Bold", "Repeat Bold"), "undo_name", "a step of somebody else");
        assert_eq!(changed("Ongedaan maken: Macro uitvoeren", "Kan niet herhalen", "Ongedaan maken: Macro uitvoeren", "Opnieuw: Macro uitvoeren"), "redo_name", "in another language");
        assert_eq!(changed("元に戻す", "繰り返し", "元に戻す", "やり直し"), "redo_name", "a name that does not say which step it is");
        assert_eq!(changed("", "Can't Repeat", "", "Repeat"), "redo_name", "the Undo button has no name");
        assert_eq!(changed(OURS, "", OURS, "Redo Format Object"), "", "the first look at a name is only kept");
    }

    #[test]
    fn a_redo_from_before_our_step_does_not_end_the_offer() {
        let names = |undo: &str, redo: &str| [undo, redo].map(|name| Some(name.to_string()));
        // Converted, ⌘Z, converted again: seen in PowerPoint for Mac on 2026-12-25.
        for (undo, before, after) in [("Undo", "Redo", "Repeat"), ("Undo", "Redo", "Can't Repeat"), ("Undo Line Color", "Redo Line Color", "Repeat Line Color")] {
            let mut first = names(undo, before);
            assert_eq!(changed_names(&mut first, names(undo, before)), [""; 0], "PowerPoint has not renamed it yet");
            assert_eq!(changed_names(&mut first, names(undo, after)), [""; 0], "{before} -> {after}");
            assert_eq!(changed_names(&mut first, names(undo, before)), ["redo_name"], "⌘Z after that");
        }
    }

    /// PowerPoint is busy: it does not say how its buttons are called, or where a shape is.
    const NO_NAMES: Texts = &[("FullName", "/Plan.pptx")];
    const NO_PLACE: Numbers = &[("Count", 1), ("SlideID", 7), ("Id", 2), ("ViewType", 9)];
    const BOLD: Texts = &[("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Bold")];

    #[test]
    fn a_busy_powerpoint_does_not_end_the_offer() {
        // How often Undo is pressed after these looks. The last one is the click.
        let pressed = |looks: &[(Numbers, Texts)]| {
            let run = |app: &_| {
                fake_says(SLIDE, PLAN);
                let host = fake_host(app);
                host.offer_undo("Done.");
                for &(numbers, texts) in looks {
                    fake_says(numbers, texts);
                    host.watch_offer(&host.selection_snapshot().unwrap());
                }
                let _ = host.take_back();
            };
            times(&with_fake(None, SLIDE, run).0, "ExecuteMso")
        };
        let (calm, no_names, no_place) = ((SLIDE, PLAN), (SLIDE, NO_NAMES), (NO_PLACE, PLAN));
        for busy in [no_names, no_place] {
            assert_eq!(pressed(&[busy, calm]), 1, "at the first look");
            assert_eq!(pressed(&[calm, busy, calm]), 1, "at a later one");
            assert_eq!(pressed(&[calm, busy]), 1, "at the click");
            assert_eq!(pressed(&[busy, calm, (MOVED, PLAN)]), 0, "a shape was moved after that");
            assert_eq!(pressed(&[busy, calm, (SLIDE, BOLD)]), 0, "another step came after that");
        }
        assert_eq!(pressed(&[no_names, (MOVED, NO_NAMES)]), 0, "a shape was moved, and the buttons have no names at all");
    }

    #[test]
    fn the_log_tells_what_ended_an_offer() {
        let why = |then: &dyn Fn(&MacPowerPointHost)| {
            ENDED.take();
            pressed(then);
            ENDED.take().join(" ")
        };
        let says = |numbers, texts| move |_: &MacPowerPointHost| fake_says(numbers, texts);
        const GONE: Numbers = &[("Count", 0), ("SlideID", 7), ("ViewType", 9)];
        assert_eq!(why(&says(SLIDE, PLAN)), "", "it was used");
        assert_eq!(why(&says(MOVED, PLAN)), "event=offer_ended changed=shapes");
        assert_eq!(why(&says(GONE, PLAN)), "event=offer_ended changed=shapes", "deleted");
        assert_eq!(why(&says(SLIDE, BOLD)), "event=offer_ended changed=undo_name,redo_name", "the made-up PowerPoint gives both buttons one name");
        assert_eq!(why(&says(OTHER_SLIDES, PLAN)), "event=offer_ended changed=slides");
        assert_eq!(why(&says(SLIDE, &[("FullName", "/Other.pptx"), ("GetLabelMso", "Undo Run Macro")])), "event=offer_ended changed=deck");
        assert_eq!(why(&|host| host.with_undo_transaction("", || ())), "event=offer_ended changed=edits");
        assert_eq!(why(&says(SLIDE, &[("GetLabelMso", "Undo Run Macro")])), "event=offer_ended changed=unknown", "PowerPoint does not say which deck it is");
    }

    const DECK: Numbers = &[("Count", 5), ("SlideID", 7), ("Type", 17), ("HasTable", 0), ("HasTextFrame", -1), ("HasNotesPage", 0), ("LanguageID", 1031)];

    /// Runs a job on five slides. Before each step `step` hears how many are done, and false is Stop. Gives back the calls
    /// and what the user is told.
    fn job(answer: &'static str, step: impl Fn(i32) -> bool + 'static) -> (Vec<(String, Vec<f64>)>, String) {
        NOTES.take();
        STEP.set(Some(Box::new(move |done, total| {
            assert_eq!(total, 5);
            step(done)
        })));
        let (calls, told) = with_fake(None, DECK, |app| {
            fake_says(DECK, &[("FullName", "/Plan.pptx"), ("Text", "Up 1.5%")]);
            let (host, answer) = (fake_host(app), serde_json::from_str(answer).unwrap());
            match &answer {
                Answer { id, .. } if id == "language" => host.set_language(&answer),
                _ => {
                    host.decimal_dialog(Some(DecimalMode::DotToComma)).unwrap();
                    host.switch_deck_decimals(&answer, DecimalMode::DotToComma)
                }
            }
        });
        STEP.take();
        (calls, told.map_or_else(|err| crate::reason(&err), |()| NOTES.take().join(" ")))
    }
    const SPANISH: &str = r#"{"id": "language", "values": {"language": "Spanish"}}"#;
    const GERMAN: &str = r#"{"id": "language", "values": {"language": "German"}}"#;
    const COMMA: &str = r#"{"id": "decimal_comma", "values": {"texts": "0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24"}}"#;
    const BACK: &str = "Stopped. Everything is as it was.";

    #[test]
    fn a_finished_job_can_be_undone() {
        let (calls, told) = job(SPANISH, |_| true);
        assert_eq!(told, "1 The spelling of the whole deck is now checked as Spanish. [Undo: undo]");
        assert_eq!([times(&calls, "ExecuteMso"), times(&calls, "DefaultLanguageID=")], [0, 1]);
        let (calls, told) = job(COMMA, |_| true);
        assert_eq!(told, "1 The deck is switched to the decimal comma. [Undo: undo]");
        assert_eq!([times(&calls, "ExecuteMso"), times(&calls, "Text="), times(&calls, "Add")], [0, 25, 1]);
        let (last_text, settings) = (calls.iter().rposition(|call| call.0 == "Text=").unwrap(), calls.iter().position(|call| call.0 == "Add").unwrap());
        assert!(last_text < settings, "what belongs to the whole deck comes last");
        assert_eq!(job(GERMAN, |_| true).1, "0 The spelling of the whole deck is now checked as German.", "Undo would take back something else");
    }

    #[test]
    fn numbers_that_changed_since_the_question_are_asked_about_again() {
        let (calls, told) = with_fake(None, DECK, |app| {
            fake_says(DECK, &[("FullName", "/Plan.pptx"), ("Text", "Up 1.5%")]);
            let host = fake_host(app);
            host.decimal_dialog(Some(DecimalMode::DotToComma)).unwrap();
            fake_says(DECK, &[("FullName", "/Plan.pptx"), ("Text", "Up 1.5% and 2.5x")]);
            host.switch_deck_decimals(&serde_json::from_str(COMMA).unwrap(), DecimalMode::DotToComma)
        });
        assert!(told.unwrap_err().to_string().contains("Choose Decimal Symbol again"));
        assert_eq!([times(&calls, "Text="), times(&calls, "Run")], [0, 0]);
    }

    #[test]
    fn stop_puts_everything_back() {
        for (answer, setting) in [(SPANISH, "DefaultLanguageID="), (COMMA, "Add")] {
            for stop in [1, 3, 5] {
                let (calls, told) = job(answer, move |done| done < stop);
                assert_eq!((times(&calls, "ExecuteMso"), times(&calls, setting), told.as_str()), (1, 0, BACK), "{answer} {stop}");
            }
            let (calls, told) = job(answer, |_| false);
            assert_eq!((times(&calls, "ExecuteMso"), times(&calls, setting), told.as_str()), (0, 0, BACK), "before the first change");
        }
        let (calls, told) = job(GERMAN, |done| done < 3);
        assert_eq!((times(&calls, "ExecuteMso"), told.as_str()), (0, BACK), "every text was German already");
    }

    #[test]
    fn an_error_half_way_puts_everything_back_and_says_why() {
        let refuse = |what: &'static str| move |done: i32| {
            if done == 2 {
                fake_refuses(what);
            }
            true
        };
        let (calls, told) = job(SPANISH, refuse("Shapes"));
        assert_eq!(told, "Slide 3 could not be changed. PowerPoint did not accept the change. Everything is as it was.");
        assert_eq!([times(&calls, "ExecuteMso"), times(&calls, "DefaultLanguageID=")], [1, 0]);
        let (calls, told) = job(COMMA, refuse("Characters"));
        assert_eq!(told, "Slide 3 could not be changed. PowerPoint did not accept the change. Everything is as it was.");
        assert_eq!([times(&calls, "ExecuteMso"), times(&calls, "Add")], [1, 0]);
        let (_, told) = job(COMMA, |done| {
            if done == 3 {
                fake_refuses("ExecuteMso");
            }
            done < 3
        });
        assert_eq!(told, "Stopped. Press ⌘Z to put everything back.", "PowerPoint did not undo it for us");
    }

    #[test]
    fn a_change_that_was_put_back_by_hand_still_ends_the_offer() {
        let there_and_back = |host: &MacPowerPointHost| {
            fake_says(MOVED, PLAN);
            host.watch_offer(&host.selection_snapshot().unwrap());
            fake_says(SLIDE, PLAN);
        };
        assert_eq!(pressed(there_and_back), 0);
    }

    #[test]
    fn a_message_carries_its_sign_and_its_button() {
        NOTES.take();
        crate::note("The slide was read again.");
        with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            fake_host(app).offer_undo("Done.");
        });
        assert_eq!(NOTES.take(), ["0 The slide was read again.", "1 Done. [Undo: undo]"]);
    }
}
