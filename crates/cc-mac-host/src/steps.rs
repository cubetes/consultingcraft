//! The one next step that the line at the bottom offers by itself. It comes when it fits, waits while something else goes
//! on, and stays away for good once it is done.

use crate::chart_host::ChartContextPayload;
use crate::dialog::Answer;
use crate::host::MacPowerPointHost;
use crate::{note, write_log_line};
use cc_office_com::{SelectionKind, SelectionSnapshot, ShapeSnapshot};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// A name, and the control of the ribbon it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Button {
    name: &'static str,
    id: &'static str,
}

const fn button(name: &'static str, id: &'static str) -> Button {
    Button { name, id }
}

/// Every line can be hidden until the next start.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Step {
    id: &'static str,
    text: &'static str,
    /// The colored one.
    main: Option<Button>,
    others: &'static [Button],
    /// What to click to never see it again.
    keep: Option<&'static str>,
}

pub(crate) const CHART: &str = "chart";
pub(crate) const NUMBERS: &str = "numbers";
pub(crate) const SIZE: &str = "size";
pub(crate) const DRAG: &str = "drag";
const CRASH: &str = "crash";
const NEVER: Option<&str> = Some("Don’t Show Again");
/// The first one that fits is shown.
const STEPS: [Step; 4] = [
    Step { id: CHART, text: "An empty slide. Start with one of these, or type a title.", main: Some(button("Stacked Column", "ccBtnChartStackedCol")), others: &[button("Table", "ccBtnSmartTable"), button("Cards", "ccBtnDiagramCards")], keep: NEVER },
    Step { id: NUMBERS, text: "These are example numbers.", main: Some(button("Enter My Numbers", "ccBtnOpenDatasheet")), others: &[button("Growth Arrow", "ccBtnDecoCagr")], keep: NEVER },
    Step { id: SIZE, text: "The first one you click sets the size.", main: Some(button("Same Size", "ccBtnTabSameSize")), others: &[], keep: NEVER },
    Step { id: DRAG, text: "Drag it to a better place.", main: None, others: &[], keep: NEVER },
];

/// Comes before all others and cannot be turned off for good.
const AFTER_CRASH: Step = Step {
    id: CRASH,
    text: "PowerPoint did not close properly last time. The tools on the slide are off.",
    main: Some(button("Turn On", "ccBtnToggleOverlay")),
    others: &[button("Details", "ccBtnAbout")],
    keep: None,
};

/// What the timer sees, as far as a step depends on it.
#[derive(Debug, Default, Clone, Copy)]
struct Now {
    is_empty: bool,
    /// The selected chart has its example numbers.
    is_example: bool,
    can_grow: bool,
    objects: usize,
    /// A number in a chart is selected.
    has_number: bool,
}

/// What was seen, kept on this Mac only.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    /// Done once, or not wanted.
    done: BTreeSet<String>,
    #[serde(skip)]
    hidden: BTreeSet<String>,
}

impl Seen {
    fn is_over(&self, step: &str) -> bool {
        self.done.contains(step) || self.hidden.contains(step)
    }
}

/// The deck, the slide and the name of a chart.
type Place = (String, u32, String);

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
    static FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The chart that was selected last, while it has its example numbers.
    static EXAMPLE: RefCell<Option<Place>> = const { RefCell::new(None) };
    /// The step the timer found last.
    static OFFERED: Cell<Option<Step>> = const { Cell::new(None) };
    /// PowerPoint crashed, and the tools on the slide have been off since.
    static IS_CALM: Cell<bool> = const { Cell::new(false) };
    /// The slide as it was when PowerPoint was last asked what is on it, and whether it was empty.
    static LOOKED: RefCell<Option<(u32, Vec<ShapeSnapshot>, bool)>> = const { RefCell::new(None) };
}

fn step(now: &Now, seen: &Seen) -> Option<Step> {
    let fits = [now.is_empty, now.is_example, now.objects >= 2, now.has_number];
    let (_, step) = fits.into_iter().zip(STEPS).find(|(fits, step)| *fits && !seen.is_over(step.id))?;
    // Not every kind of chart takes a growth arrow.
    Some(if step.id == NUMBERS && !now.can_grow { Step { others: &[], ..step } } else { step })
}

/// Reads what was done before. Without the file, or with a broken one, nothing was.
pub(crate) fn start(file: PathBuf) {
    SEEN.set(std::fs::read(&file).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default());
    FILE.set(Some(file));
}

pub(crate) fn after_crash() {
    IS_CALM.set(true);
}

fn change(f: impl FnOnce(&mut Seen)) {
    SEEN.with_borrow_mut(|seen| {
        let before = seen.done.clone();
        f(seen);
        let file = FILE.with_borrow(Clone::clone).filter(|_| before != seen.done);
        if let Some(Err(err)) = file.map(|file| std::fs::write(file, serde_json::to_vec(seen)?)) {
            write_log_line(&format!("event=steps_not_kept err=\"{err}\""));
        }
    });
}

/// The step that waits for a click, also while something else stands in the line.
pub(crate) fn offered() -> Option<Step> {
    OFFERED.get()
}

/// What the step says was done once.
pub(crate) fn done(step: &str) {
    change(|seen| {
        seen.done.insert(step.into());
    });
}

pub(crate) fn bring_back() {
    change(|seen| *seen = Seen::default());
    note("The tips are back. Each one comes when it fits.");
}

/// What was chosen in the line. Gives the control of the ribbon to run.
pub(crate) fn answer(answer: &Answer) -> Option<&'static str> {
    let value = |key| answer.values.get(key).map(String::as_str);
    let step = STEPS.into_iter().chain([AFTER_CRASH]).find(|step| value("step") == Some(step.id))?;
    match value("do")? {
        "main" => return step.main.map(|button| button.id),
        "hide" => change(|seen| {
            seen.hidden.insert(step.id.into());
        }),
        "never" if step.keep.is_some() => done(step.id),
        id => return step.others.iter().map(|button| button.id).find(|other| *other == id),
    }
    None
}

impl MacPowerPointHost {
    /// The step for what the timer has just seen. None comes while somebody types a number, or in a slide show.
    pub(crate) fn next_step(&self, snap: &SelectionSnapshot, chart: Option<&ChartContextPayload>, objects: usize) -> Option<Step> {
        // The tools are on.
        IS_CALM.set(false);
        self.watch_example(snap.active_slide_id, chart);
        let chart = chart.filter(|_| snap.selection_kind != SelectionKind::Text);
        let now = Now {
            is_empty: !SEEN.with_borrow(|seen| seen.is_over(CHART)) && self.is_empty_slide(snap),
            is_example: chart.is_some_and(|chart| chart.is_example),
            can_grow: chart.is_some_and(|chart| chart.can_add.contains(&"cagr")),
            objects,
            has_number: chart.is_some_and(|chart| chart.selected_label_shape_id.is_some()),
        };
        self.offer(SEEN.with_borrow(|seen| step(&now, seen)))
    }

    /// The step while the tools on the slide are off.
    pub(crate) fn crash_step(&self) -> Option<Step> {
        self.offer(Some(AFTER_CRASH).filter(|step| IS_CALM.get() && !SEEN.with_borrow(|seen| seen.is_over(step.id))))
    }

    fn offer(&self, step: Option<Step>) -> Option<Step> {
        let step = step.filter(|_| !self.is_showing());
        OFFERED.set(step);
        step
    }

    fn is_showing(&self) -> bool {
        self.app.get_dispatch("SlideShowWindows").and_then(|shows| shows.get_i32("Count")).is_ok_and(|count| count > 0)
    }

    /// Whether there is nothing but a title and empty placeholders. PowerPoint is only asked when the slide has changed.
    fn is_empty_slide(&self, snap: &SelectionSnapshot) -> bool {
        let known = LOOKED.with_borrow(|looked| looked.as_ref().filter(|(slide, shapes, _)| (*slide, shapes) == (snap.active_slide_id, &snap.shapes)).map(|looked| looked.2));
        known.unwrap_or_else(|| {
            let has_more = self.active_slide().and_then(|slide| self.has_more_than_a_title(&slide.get_dispatch("Shapes")?));
            let is_empty = has_more.is_ok_and(|has_more| !has_more);
            LOOKED.set(Some((snap.active_slide_id, snap.shapes.clone(), is_empty)));
            is_empty
        })
    }

    /// The numbers of a chart can be typed, pasted, pulled or come from a file. All of it ends here.
    fn watch_example(&self, slide_id: u32, chart: Option<&ChartContextPayload>) {
        let Some(chart) = chart.filter(|_| !SEEN.with_borrow(|seen| seen.is_over(NUMBERS))) else { return };
        let here = (self.deck_path().unwrap_or_default(), slide_id, chart.element_id.clone());
        let before = EXAMPLE.replace(chart.is_example.then(|| here.clone()));
        if !chart.is_example && before == Some(here) {
            done(NUMBERS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_refuses, fake_says, times, with_fake};
    use crate::overlay_bridge::{poll_scene_json, tests::{look, NOTES}};
    use crate::sheet::tests::{chart, package, ID};
    use crate::{answer_dialog, run_ribbon_action, waiting};
    use cc_charts::sequence::{starter_datasheet, SequenceChartKind};
    use cc_datasheet::Datasheet;
    use cc_office_com::{HostError, Needed};
    use serde_json::{json, Value};

    const EMPTY: Now = Now { is_empty: true, is_example: false, can_grow: false, objects: 0, has_number: false };
    const NOTHING: &[(&str, i32)] = &[("Count", 0), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 0), ("ViewType", 9)];
    const PLAN: &[(&str, &str)] = &[("FullName", "/Plan.pptx")];

    fn chosen(step: &str, what: &str) -> Answer {
        serde_json::from_value(json!({ "id": "step", "values": { "step": step, "do": what } })).unwrap()
    }

    fn next(now: Now) -> Option<&'static str> {
        SEEN.with_borrow(|seen| step(&now, seen)).map(|step| step.id)
    }

    #[test]
    fn the_first_step_that_fits_comes_in_the_words_of_the_design() {
        let all = Now { is_empty: true, is_example: true, can_grow: true, objects: 2, has_number: true };
        let mut texts = Vec::new();
        for id in [CHART, NUMBERS, SIZE, DRAG] {
            let step = SEEN.with_borrow(|seen| step(&all, seen)).unwrap();
            assert_eq!(step.id, id);
            texts.push(step.text);
            done(id);
        }
        assert_eq!(texts, ["An empty slide. Start with one of these, or type a title.", "These are example numbers.", "The first one you click sets the size.", "Drag it to a better place."]);
        assert_eq!(next(all), None);
        SEEN.take();
        assert_eq!([Now::default(), Now { objects: 1, ..Now::default() }].map(next), [None; 2]);
        let example = Now { is_example: true, ..Now::default() };
        let others = |now| -> Vec<&str> { SEEN.with_borrow(|seen| step(&now, seen)).unwrap().others.iter().map(|button| button.name).collect() };
        assert_eq!([others(example), others(Now { can_grow: true, ..example }), others(EMPTY)], [vec![], vec!["Growth Arrow"], vec!["Table", "Cards"]], "a pie has no growth arrow");
    }

    #[test]
    fn what_is_done_or_not_wanted_never_comes_back_and_what_is_hidden_does() {
        let folder = std::env::temp_dir().join(format!("cc-steps-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("seen.json");
        let example = Now { is_example: true, ..Now::default() };
        start(file.clone());
        assert_eq!(answer(&chosen(CHART, "hide")), None);
        assert_eq!((next(EMPTY), next(example)), (None, Some(NUMBERS)), "only this one is hidden");
        start(file.clone());
        assert_eq!(next(EMPTY), Some(CHART), "until the next start");
        done(CHART);
        assert_eq!(answer(&chosen(NUMBERS, "never")), None);
        start(file.clone());
        assert_eq!((next(EMPTY), next(example)), (None, None));
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap(), json!({ "done": [CHART, NUMBERS] }));
        run_ribbon_action("ccBtnTips");
        assert!(NOTES.take().last().unwrap().contains("back"));
        assert_eq!((next(EMPTY), next(example)), (Some(CHART), Some(NUMBERS)));
        start(file.clone());
        assert_eq!(next(EMPTY), Some(CHART));
        for broken in ["", "{", "[]", r#"{"done": 3}"#] {
            std::fs::write(&file, broken).unwrap();
            start(file.clone());
            assert_eq!(next(EMPTY), Some(CHART), "{broken}");
        }
        std::fs::write(&file, r#"{"done": ["chart", "of a later version"], "more": 1}"#).unwrap();
        start(file);
        assert_eq!(next(EMPTY), None);
        std::fs::remove_dir_all(&folder).unwrap();
        done(NUMBERS);
        assert_eq!(next(example), None, "also when nothing can be written");
        for [step, what] in [["chart", "jump"], ["nothing", "main"], ["", "never"]] {
            assert_eq!(answer(&chosen(step, what)), None);
        }
    }

    #[test]
    fn the_line_comes_on_an_empty_slide_and_waits_for_everything_else() {
        with_fake(None, &[], |app| {
            fake_says(NOTHING, PLAN);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            let first = json!({
                "id": "chart", "text": "An empty slide. Start with one of these, or type a title.", "main": { "name": "Stacked Column", "id": "ccBtnChartStackedCol" },
                "others": [{ "name": "Table", "id": "ccBtnSmartTable" }, { "name": "Cards", "id": "ccBtnDiagramCards" }], "keep": "Don’t Show Again",
            });
            assert_eq!(look()["step"], first);
            waiting::clicked("ccBtnNewExcelLink", || crate::tell("x", &HostError::Missing { what: Needed::Chart, say: "Click the chart.".into() }));
            assert_eq!(look()["step"], Value::Null, "a tool waits for a click");
            waiting::stop();
            assert_eq!(look()["step"], first, "it comes back");
            answer_dialog(&chosen(CHART, "hide"));
            assert_eq!(look()["step"], Value::Null);
            SEEN.take();
            assert_eq!(look()["step"], first);
            done(CHART);
            assert_eq!(look()["step"], Value::Null);
            crate::ACTIVE_HOST.take();
        });
    }

    /// The fake PowerPoint has one shape here, which is the title of the slide, and as many slide shows.
    #[test]
    fn a_title_is_an_empty_slide_and_in_a_show_nothing_comes() {
        const TITLE: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 1), ("Visible", -1), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9)];
        let texts: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Text", "Growth"), ("Name", "Title 1"), ("Value", "")];
        let (calls, _) = with_fake(None, TITLE, |app| {
            fake_says(TITLE, texts);
            let host = fake_host(app);
            let snap = cc_office_com::OfficeHost::selection_snapshot(&host).unwrap();
            assert_eq!(snap.shapes.len(), 1);
            assert!(host.is_empty_slide(&snap) && host.is_empty_slide(&snap));
            assert_eq!(host.next_step(&snap, None, 0), None, "a slide show is on");
        });
        assert_eq!(times(&calls, "Title"), 1, "PowerPoint is asked once as long as nothing changes");
        LOOKED.take();
        with_fake(None, TITLE, |app| {
            fake_says(TITLE, texts);
            fake_refuses("Title");
            let host = fake_host(app);
            assert!(!host.is_empty_slide(&cc_office_com::OfficeHost::selection_snapshot(&host).unwrap()), "a text that is no title");
        });
    }

    /// A chart with these numbers, with its first number selected.
    fn context(ds: &Datasheet) -> (ChartContextPayload, SelectionSnapshot) {
        use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID, TAG_SHAPE_ROLE};
        let label = crate::arrange::tests::shape(3, &[(TAG_ELEMENT_ID, ID), (TAG_SHAPE_ID, "a"), (TAG_SHAPE_ROLE, "chart_seg_label")]);
        let snap = SelectionSnapshot { active_slide_id: 7, active_slide_index: 1, zoom_percent: 100.0, selection_kind: SelectionKind::Shapes, selected_shape_ids: vec![3], shapes: vec![label] };
        let pkg = package(&chart(SequenceChartKind::StackedColumn), ds);
        (MacPowerPointHost::context_in(&pkg, &snap, &snap.shapes[0], ID.into()).unwrap(), snap)
    }

    #[test]
    fn own_numbers_end_the_tip_about_the_example() {
        let example = starter_datasheet(ID, SequenceChartKind::StackedColumn);
        let mut own = example.clone();
        own.set_cell(1, 1, "12");
        let [(example, snap), (own, _)] = [example, own].map(|ds| context(&ds));
        assert!(example.is_example && !own.is_example);
        with_fake(None, &[], |app| {
            fake_says(NOTHING, PLAN);
            let host = fake_host(app);
            done(CHART);
            let step = |snap: &SelectionSnapshot, chart: &ChartContextPayload| host.next_step(snap, Some(chart), 1).map(|step| step.id);
            assert_eq!(step(&snap, &own), Some(DRAG), "a chart that never was an example says nothing about the tip");
            assert_eq!(step(&snap, &example), Some(NUMBERS));
            assert_eq!(step(&SelectionSnapshot { selection_kind: SelectionKind::Text, ..snap.clone() }, &example), None, "somebody types in the chart");
            let other = ChartContextPayload { element_id: "cc_chart_2".into(), ..own.clone() };
            assert_eq!(step(&snap, &other), Some(DRAG));
            assert_eq!(step(&snap, &example), Some(NUMBERS), "another chart changes nothing");
            assert_eq!(step(&snap, &own), Some(DRAG));
            assert_eq!(step(&snap, &example), Some(DRAG), "the tip is over");
        });
    }

    #[test]
    fn a_chart_is_marked_until_one_number_is_its_own() {
        use crate::chart_host::example_frames;
        let frame = ShapeSnapshot { name: format!("{ID}_frame"), ..crate::arrange::tests::shape(12, &[]) };
        let shapes = vec![crate::arrange::tests::shape(3, &[]), frame];
        let snap = SelectionSnapshot { active_slide_id: 7, active_slide_index: 1, zoom_percent: 100.0, selection_kind: SelectionKind::None, selected_shape_ids: vec![], shapes };
        for kind in [SequenceChartKind::StackedColumn, SequenceChartKind::Gantt, SequenceChartKind::Pie] {
            let example = starter_datasheet(ID, kind);
            let mut own = example.clone();
            own.set_cell(1, 1, "12");
            assert_eq!(example_frames(&package(&chart(kind), &example), &snap), [12], "{kind:?}");
            assert_eq!(example_frames(&package(&chart(kind), &own), &snap), [0; 0], "{kind:?}");
        }
        let example = package(&chart(SequenceChartKind::StackedColumn), &starter_datasheet(ID, SequenceChartKind::StackedColumn));
        assert_eq!(example_frames(&example, &SelectionSnapshot { shapes: vec![], ..snap }), [0; 0], "the chart was deleted, and its numbers are still there");
    }

    #[test]
    fn a_click_on_the_line_is_a_click_in_the_ribbon() {
        for step in STEPS {
            assert_eq!(answer(&chosen(step.id, "main")), step.main.map(|button| button.id));
            for button in step.others {
                assert_eq!(answer(&chosen(step.id, button.id)), Some(button.id));
            }
            assert_eq!(answer(&chosen(step.id, "ccBtnToggleOverlay")), None, "a button of another line");
        }
        with_fake(None, &[], |app| {
            fake_says(NOTHING, PLAN);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            NOTES.take();
            run_ribbon_action("ccBtnTabSameSize");
            let told = NOTES.take();
            assert!(told[0].contains("Select at least two"), "{told:?}");
            answer_dialog(&chosen(SIZE, "main"));
            assert_eq!(NOTES.take(), told);
            assert_eq!(next(Now { objects: 2, ..Now::default() }), Some(SIZE), "nothing was done");
            crate::ACTIVE_HOST.take();
        });
    }

    #[test]
    fn after_a_crash_the_line_says_so_until_the_tools_are_on_again() {
        let choose = |what: &str| super::answer(&serde_json::from_value(json!({ "id": "step", "values": { "step": "crash", "do": what } })).unwrap());
        with_fake(None, &[], |app| {
            fake_says(NOTHING, PLAN);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            crate::OVERLAY_VISIBLE.set(false);
            assert!(poll_scene_json().is_null(), "the user turned them off");
            after_crash();
            let calm = json!({ "ok": false, "step": {
                "id": "crash", "text": "PowerPoint did not close properly last time. The tools on the slide are off.",
                "main": { "name": "Turn On", "id": "ccBtnToggleOverlay" }, "others": [{ "name": "Details", "id": "ccBtnAbout" }], "keep": null,
            } });
            assert_eq!(look(), calm);
            assert_eq!([choose("main"), choose("ccBtnAbout"), choose("never")], [Some("ccBtnToggleOverlay"), Some("ccBtnAbout"), None]);
            assert_eq!(look(), calm, "this one is always said");
            choose("hide");
            assert!(poll_scene_json().is_null());
            bring_back();
            assert_eq!(look(), calm);
            crate::OVERLAY_VISIBLE.set(true);
            assert_eq!(look()["step"]["id"], "chart");
            crate::OVERLAY_VISIBLE.set(false);
            assert!(poll_scene_json().is_null(), "the user turned them off");
            crate::OVERLAY_VISIBLE.set(true);
            crate::ACTIVE_HOST.take();
        });
    }
}
