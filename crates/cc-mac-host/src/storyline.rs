//! Storyline: what its screen asks about the story of a deck, see `library::Question`. The story is kept in the file.

use crate::com::ComVariant;
use crate::deck::one_line;
use crate::host::MacPowerPointHost;
use crate::layouts::picture;
use crate::library::{drawing, Shape};
use crate::overlay_bridge;
use cc_charts::slides::{self, Slide};
use cc_core::mlr::lint::Severity;
use cc_core::storyline::{audit_titles, plan, Role, Section, Slide as Told, Step};
use cc_office_com::{HostError, OfficeHost};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const TAG_STORY: &str = "CC_STORY";
const VERSION: u32 = 1;
const TOO_NEW: &str = "The story in this file was made with a newer version of ConsultingCraft. Update ConsultingCraft to change it.";
const UNKNOWN: &str = "This slide is not known here.";

/// What the tag holds.
#[derive(Serialize, Deserialize)]
struct Written {
    version: u32,
    sections: Vec<Section>,
}

/// A tag we cannot read may be from a newer version: it is never written over.
fn written(tag: Option<&str>) -> Result<Vec<Section>, HostError> {
    let Some(tag) = tag else { return Ok(Vec::new()) };
    let read = serde_json::from_str::<Written>(tag).ok().filter(|w| w.version <= VERSION);
    read.map(|w| w.sections).ok_or_else(|| HostError::Unsupported(TOO_NEW.into()))
}

/// Words in a title (whole ones with a space behind, else their start), and the Library slides they call for.
const SAYS: &[(&[&str], &[&str])] = &[
    (&["customer journey"], &["customer-journey"]),
    (&["risk"], &["risk-map"]),
    (&["recommend", "should ", "decide", "decision"], &["recommendation", "options-with-rating", "decision-paper"]),
    (&["option", "alternative"], &["options-side-by-side", "options-with-rating", "pros-and-cons"]),
    (&["cost", "margin", "save ", "saves ", "saving", "bridge "], &["waterfall-with-takeaway", "business-case"]),
    (&["share", "half ", "in five ", "% of "], &["pie-with-points", "shares-over-time", "marimekko"]),
    (&["grew ", "grow", "rose ", "rise", "fell ", "fall", "a year "], &["chart-with-takeaway", "lines-with-takeaway", "stacked-columns"]),
    (&["competitor", "rival", "ahead ", "behind "], &["competitors", "benchmark"]),
    (&["team", "people ", "who "], &["team", "responsibilities", "organization"]),
    (&["step", "phase"], &["three-steps", "phases", "roadmap", "next-steps"]),
    (&["plan ", "plans ", "planned ", "planning ", "launch", "start"], &["roadmap", "timeline", "plan-with-milestones"]),
];

const UNSORTED: [&str; 6] = ["two-columns", "chart-with-takeaway", "points-with-takeaway", "three-columns", "table-with-numbers", "executive-summary"];

/// Library slides for a title, best first. At least six.
fn fits(title: &str, role: Option<Role>) -> Vec<&'static str> {
    let lower = title.to_lowercase().replace('%', " % ");
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '%').filter(|w| !w.is_empty()).collect();
    let said = format!(" {} ", words.join(" "));
    let is_by_a_year = words.windows(2).any(|w| w[0] == "by" && w[1].len() == 4 && w[1].starts_with("20") && w[1].parse::<u16>().is_ok());
    let mut ids: Vec<&str> = SAYS.iter().filter(|(stems, _)| stems.iter().any(|stem| said.contains(&format!(" {stem}")))).flat_map(|(_, ids)| ids.iter().copied()).collect();
    if is_by_a_year {
        ids.extend(["roadmap", "timeline", "plan-with-milestones"]);
    }
    if ids.is_empty() && title.contains(|c: char| c.is_ascii_digit()) {
        ids.extend(["three-key-figures", "chart-with-takeaway"]);
    }
    ids.extend(match role {
        Some(Role::Situation) => ["chart-with-takeaway", "two-columns", "table-with-numbers", "three-key-figures", "stacked-columns", "points-with-takeaway"],
        Some(Role::Complication) => ["what-moves-the-result", "waterfall-with-takeaway", "points-with-takeaway", "risk-map", "chart-with-takeaway", "from-to"],
        Some(Role::Resolution) => ["recommendation", "options-with-rating", "roadmap", "next-steps", "plan-with-milestones", "decision-paper"],
        None => UNSORTED,
    });
    let mut seen = std::collections::BTreeSet::new();
    ids.retain(|id| seen.insert(*id));
    ids
}

/// The slide of the Library that a line of the story starts as, with its words. `None` for an id we do not have.
fn start_as(told: &Told) -> Option<Slide> {
    let id = told.library.as_deref().unwrap_or_else(|| fits(&told.title, told.role)[0]);
    Some(slides::slide(id)?.with_words(&told.title, &told.takeaway))
}

fn slides_of(sections: &[Section]) -> impl Iterator<Item = &Told> {
    sections.iter().flat_map(|section| &section.slides)
}

/// What is said about a story while it is written.
pub(crate) fn read(sections: &[Section]) -> Value {
    let weak = audit_titles(sections).into_iter().filter(|f| f.severity == Severity::Warning);
    let weak: Vec<Value> = weak.map(|f| json!({ "slide": f.slide, "message": f.message, "advice": f.advice })).collect();
    let fits: Vec<_> = slides_of(sections).map(|s| fits(&s.title, s.role)).collect();
    let steps = plan(sections);
    let dividers = steps.iter().filter(|step| matches!(step, Step::Divider(_))).count();
    json!({ "weak": weak, "fits": fits, "count": steps.len(), "dividers": dividers })
}

fn said(made: usize, total: usize, dividers: usize) -> String {
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    if made < total {
        return format!("{made} of {total} slides made.");
    }
    let with = if dividers == 0 { String::new() } else { format!(", with {}", count(dividers, "section slide")) };
    format!("{} made{with}.", count(made, "slide"))
}

/// The answer, or why there is none. What went wrong is for the log; the screen says it.
pub(crate) fn or_error(done: Result<Value, HostError>) -> Option<String> {
    let answer = done.unwrap_or_else(|err| {
        crate::write_log_line(&crate::told("story", &err));
        json!({ "error": crate::reason(&err) })
    });
    Some(answer.to_string())
}

impl MacPowerPointHost {
    /// What the screen opens with.
    pub(crate) fn story(&self) -> Result<Value, HostError> {
        let story = written(self.read_presentation_tag(TAG_STORY)?.as_deref())?;
        let slides = self.slides()?;
        let title = |slide: &crate::com::ComDispatch| {
            let text = slide.get_dispatch("Shapes").and_then(|s| s.get_dispatch("Title")).and_then(|t| t.get_dispatch("TextFrame"));
            text.and_then(|f| f.get_dispatch("TextRange")).and_then(|r| r.get_string("Text")).map_or_else(|_| String::new(), |text| one_line(&text))
        };
        let titles: Vec<String> = slides.iter().map(|(_, slide)| title(slide)).collect();
        let selected = self.current_slide().and_then(|slide| slide.get_i32("SlideIndex"));
        let after = selected.map_or(titles.len(), |at| at as usize).min(titles.len());
        Ok(json!({ "story": story, "after": after, "slides": titles }))
    }

    /// A plain write of the tag, without an undo step of its own.
    pub(crate) fn keep_story(&self, sections: &[Section]) -> Result<(), HostError> {
        if written(self.read_presentation_tag(TAG_STORY)?.as_deref())? == sections {
            return Ok(());
        }
        let tag = serde_json::to_string(&Written { version: VERSION, sections: sections.to_vec() }).map_err(|e| HostError::Internal(e.to_string()))?;
        self.write_presentation_tag(TAG_STORY, &tag)
    }

    /// The picture of one line of the story, in the theme and size of the deck.
    pub(crate) fn story_picture(&self, told: &Told) -> Result<Vec<Shape>, HostError> {
        let file = start_as(told).ok_or_else(|| HostError::Unsupported(UNKNOWN.into()))?;
        let (look, size) = (self.deck_look(), self.slide_size()?);
        Ok(drawing(look.style(), size, look.style().ground, picture(&file, look, size)))
    }

    /// Keeps the story, then makes its slides behind slide `after` as one undo step. Gives what to say.
    pub(crate) fn make_story(&self, after: usize, sections: &[Section]) -> Result<String, HostError> {
        // All of it is known before anything is added.
        let files = slides_of(sections).map(start_as).collect::<Option<Vec<_>>>().ok_or_else(|| HostError::Unsupported(UNKNOWN.into()))?;
        let steps = plan(sections);
        if steps.is_empty() {
            return Err(HostError::Unsupported("The story has no slides yet. Write one first.".into()));
        }
        let there = self.slides()?.len();
        if there == 0 {
            return Err(HostError::Unsupported("The presentation has no slide yet. Add one first.".into()));
        }
        self.leave_text();
        // Before a slide is added, see `insert_layouts`. For the same reason nothing on a new slide gets selected.
        self.show_slide_pane()?;
        self.keep_story(sections)?;
        let ops = self.app.ops();
        let total = steps.len() as i32;
        let (mut made, mut dividers, mut first) = (0, 0, None);
        let done = self.edit_step(|| {
            self.settle_deck()?;
            // Once: after a section slide the one in view would name another layout.
            let title_only = self.title_only_layout(&self.current_slide()?)?;
            let mut files = files.iter();
            for (step, at) in steps.iter().zip(after.min(there) as i32 + 1..) {
                if !overlay_bridge::job_step(made as i32, total) {
                    break;
                }
                match step {
                    Step::Divider(chapter) => {
                        let slide = self.add_section_slide(at, chapter)?;
                        self.go_to_slide(slide.get_u32("SlideID")?)?;
                        dividers += 1;
                    }
                    Step::Slide(_) => {
                        // `plan` has one step for each, in their order.
                        let file = files.next().ok_or_else(|| HostError::Internal("a slide without its step".into()))?;
                        self.insert_layout(file, at, &title_only)?;
                    }
                }
                first.get_or_insert(at);
                made += 1;
            }
            self.drop_spare_layouts()?;
            self.write_deck()
        });
        overlay_bridge::job_step(total, total);
        crate::take_over::forget_looks();
        done?;
        match first {
            Some(first) => {
                self.active_window()?.get_dispatch("View")?.call_method("GotoSlide", &[ComVariant::from_i32(first, ops)])?;
                self.remember_step();
            }
            // Stopped before the first one: there is nothing to take back.
            None => drop(self.offer.replace(None)),
        }
        Ok(said(made, steps.len(), dividers))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::library::answer;
    use crate::overlay_bridge::tests::{NOTES, STEP};
    use crate::host::spare::tests::{deck, host, open_a_deck, DECK};
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    fn told(title: &str, library: Option<&str>) -> Told {
        Told { title: title.into(), library: library.map(Into::into), ..Told::default() }
    }

    /// Two sections, the second without a title of its own, and three slides.
    fn sample() -> Vec<Section> {
        vec![
            Section { title: "Where we stand".into(), slides: vec![told("Sales grew 12% a year", Some("two-columns")), told("Market", None)] },
            Section { title: " ".into(), slides: vec![told("We should win two markets", Some("three-columns"))] },
        ]
    }

    fn ask(host: &MacPowerPointHost, question: Value) -> Value {
        let text = answer(host, question.to_string().as_bytes(), Path::new("/no/library.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn the_words_of_a_title_choose_the_slides_and_there_are_always_six() {
        let first = [
            ("Sales grew 12% a year", "chart-with-takeaway"),
            ("We enter in three steps", "three-steps"),
            ("The launch starts in May", "roadmap"),
            ("Two new markets by 2030", "roadmap"),
            ("We recommend the second way", "recommendation"),
            ("Three options are open", "options-side-by-side"),
            ("Two risks remain", "risk-map"),
            ("Costs rise with volume", "waterfall-with-takeaway"),
            ("One in five buys again", "pie-with-points"),
            ("Germany is 40% of value", "pie-with-points"),
            ("Rivals are ahead", "competitors"),
            ("Who does what", "team"),
            ("The customer journey breaks twice", "customer-journey"),
            ("We reach 40 centers", "three-key-figures"),
            ("A whole plant", "two-columns"),
            ("", "two-columns"),
        ];
        for (title, id) in first {
            assert_eq!(fits(title, None)[0], id, "{title}");
        }
        assert_eq!(fits("Who we are", Some(Role::Resolution))[..2], ["team", "responsibilities"]);
        for (title, role) in first.iter().map(|f| f.0).chain(["x"]).flat_map(|t| [None, Some(Role::Situation), Some(Role::Complication), Some(Role::Resolution)].map(|r| (t, r))) {
            let ids = fits(title, role);
            let different: std::collections::BTreeSet<_> = ids.iter().collect();
            assert!(ids.len() >= 6 && different.len() == ids.len() && ids.iter().all(|id| slides::slide(id).is_some()), "{title} {role:?}: {ids:?}");
        }
        // Also those that no title above calls for.
        assert!(SAYS.iter().flat_map(|s| s.1).chain(&UNSORTED).all(|id| slides::slide(id).is_some()));
    }

    #[test]
    fn reading_counts_the_slides_and_names_the_weak_titles() {
        open_a_deck();
        let answer = ask(&host(), json!({ "read": sample() }));
        assert_eq!((&answer["count"], &answer["dividers"], answer["fits"].as_array().unwrap().len()), (&json!(4), &json!(1), 3));
        let weak = answer["weak"].as_array().unwrap();
        assert_eq!(weak.iter().map(|w| w["slide"].as_u64().unwrap()).collect::<Vec<_>>(), [1], "a missing takeaway is no weak title");
        assert!(weak[0]["message"].as_str().unwrap().contains("Market") && weak[0]["advice"].is_string());
    }

    #[test]
    fn the_story_is_kept_in_the_file_and_written_only_when_it_changed() {
        open_a_deck();
        let host = host();
        let tag = || deck().tags.iter().find(|t| t.0 == TAG_STORY).map(|t| t.1.clone());
        assert_eq!(ask(&host, json!({ "keep": [] })), json!({ "kept": true }));
        assert_eq!(tag(), None, "nothing to keep, nothing written");
        assert_eq!(ask(&host, json!({ "keep": sample() })), json!({ "kept": true }));
        let kept: Value = serde_json::from_str(&tag().unwrap()).unwrap();
        assert_eq!(kept, json!({ "version": 1, "sections": sample() }));
        // The same story, written in another way, stays as it is.
        let spaced = serde_json::to_string_pretty(&kept).unwrap();
        DECK.with_borrow_mut(|deck| deck.tags.iter_mut().filter(|t| t.0 == TAG_STORY).for_each(|t| t.1 = spaced.clone()));
        ask(&host, json!({ "keep": sample() }));
        assert_eq!(tag(), Some(spaced));
        let story = ask(&host, json!("story"));
        assert_eq!(story["story"], json!(sample()));
        assert_eq!((&story["after"], story["slides"].as_array().unwrap().len()), (&json!(1), deck().slides.len()));
        ask(&host, json!({ "keep": [] }));
        assert_eq!(tag().as_deref(), Some(r#"{"version":1,"sections":[]}"#));
    }

    #[test]
    fn a_story_of_a_newer_version_is_never_written_over() {
        for newer in [r#"{"version":2,"sections":[]}"#, r#"{"version":1,"sections":"later"}"#, "later"] {
            open_a_deck();
            DECK.with_borrow_mut(|deck| deck.tags.push((TAG_STORY.into(), newer.into())));
            let before = deck();
            let host = host();
            for question in [json!("story"), json!({ "keep": sample() }), json!({ "after": 0, "make": sample() })] {
                assert_eq!(ask(&host, question), json!({ "error": TOO_NEW }), "{newer}");
            }
            assert_eq!(deck(), before, "{newer}");
        }
    }

    const NUMBERS: &[(&str, i32)] = &[("Count", 2), ("SlideIndex", 2), ("SlideID", 7), ("Id", 5), ("ViewType", 11), ("Type", 2), ("SlideWidth", 960), ("SlideHeight", 540), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9), ("Visible", 0), ("Size", 1), ("RGB", 1), ("Bold", 1), ("Underline", 1), ("Alignment", 1), ("FirstSlideNumber", 1)];
    const TEXTS: &[(&str, &str)] = &[("Name", "Title 1"), ("FullName", "/a.pptx"), ("Text", "Title")];

    /// Asks with PowerPoint faked, and says what the line that shows the job was told. It says Stop at `stop`.
    fn faked(numbers: &'static [(&'static str, i32)], stop: i32, question: Value) -> (Vec<(String, Vec<f64>)>, Value, Vec<(i32, i32)>) {
        let steps = Rc::new(RefCell::new(Vec::new()));
        let seen = steps.clone();
        STEP.set(Some(Box::new(move |done, total| {
            seen.borrow_mut().push((done, total));
            done != stop
        })));
        let (calls, answer) = with_fake(None, numbers, |app| {
            fake_says(numbers, TEXTS);
            ask(&fake_host(app), question)
        });
        STEP.set(None);
        (calls, answer, steps.take())
    }

    #[test]
    fn a_story_becomes_slides_in_one_step() {
        NOTES.take();
        let (calls, answer, steps) = faked(NUMBERS, -1, json!({ "after": 9, "make": sample() }));
        assert_eq!(answer, json!({ "said": "4 slides made, with 1 section slide." }));
        let added: Vec<f64> = calls.iter().filter(|c| c.0 == "AddSlide").map(|c| c.1[0]).collect();
        assert_eq!(added, [3.0, 4.0, 5.0, 6.0], "behind the last, as there is no slide 9");
        assert_eq!(steps, [(0, 4), (1, 4), (2, 4), (3, 4), (4, 4)]);
        let at = |name: &str| calls.iter().position(|c| c.0 == name).unwrap();
        assert!(at("Activate") < at("AddSlide"), "the slide pane has the focus first");
        assert!(!calls[at("AddSlide")..].iter().any(|c| c.0 == "Select"), "nothing on a new slide gets selected");
        assert_eq!(times(&calls, "Run"), 1, "one undo step");
        assert_eq!(calls.iter().rfind(|c| c.0 == "GotoSlide").unwrap().1, [3.0], "the first new slide is in view");
        assert_eq!(NOTES.take(), Vec::<String>::new(), "the screen says it");
    }

    #[test]
    fn stop_ends_with_what_is_there() {
        let (calls, answer, steps) = faked(NUMBERS, 2, json!({ "after": 0, "make": sample() }));
        assert_eq!(answer, json!({ "said": "2 of 4 slides made." }));
        assert_eq!(times(&calls, "AddSlide"), 2);
        assert_eq!(steps, [(0, 4), (1, 4), (2, 4), (4, 4)]);
    }

    #[test]
    fn nothing_is_added_for_a_story_that_cannot_be_made() {
        const EMPTY: &[(&str, i32)] = &[("Count", 0)];
        let unknown = vec![Section { title: "A".into(), slides: vec![told("x", Some("no-such-slide"))] }];
        for (numbers, story) in [(NUMBERS, unknown), (NUMBERS, Vec::new()), (EMPTY, sample())] {
            let (calls, answer, _) = faked(numbers, -1, json!({ "after": 0, "make": story }));
            assert!(answer["error"].is_string(), "{answer}");
            assert_eq!([times(&calls, "AddSlide"), times(&calls, "Add"), times(&calls, "Run")], [0; 3]);
        }
    }

    #[test]
    fn counts_are_said_in_the_right_form() {
        assert_eq!(said(9, 9, 3), "9 slides made, with 3 section slides.");
        assert_eq!(said(4, 4, 0), "4 slides made.");
        assert_eq!(said(1, 1, 0), "1 slide made.");
        assert_eq!(said(4, 9, 1), "4 of 9 slides made.");
    }

    #[test]
    fn the_picture_is_the_ready_made_slide_with_the_words_of_the_line() {
        let story = Told { takeaway: "Ours to take".into(), ..told("Sales grew 12% a year", None) };
        let (_, answer, _) = faked(NUMBERS, -1, json!({ "picture": story }));
        let shapes = answer.as_array().unwrap();
        assert_eq!(shapes[0]["rect"], json!([0.0, 0.0, 960.0, 540.0]), "the ground");
        let said: Vec<&str> = shapes.iter().filter_map(|s| s["text"].as_str()).collect();
        let all = said.join(" ");
        assert!(all.contains("Sales grew 12% a year") && all.contains("Ours to take"), "{said:?}");
        // Without words of its own, what the ready-made slide says.
        let (_, answer, _) = faked(NUMBERS, -1, json!({ "picture": told("", Some("two-columns")) }));
        let title = &slides::slide("two-columns").unwrap().title;
        assert!(answer.as_array().unwrap().iter().any(|s| s["text"].as_str().is_some_and(|t| title.starts_with(t))), "{answer}");
    }
}
