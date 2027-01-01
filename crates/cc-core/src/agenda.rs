//! Agendas. A divider slide starts a chapter, and the order of the slides is the agenda: nothing else keeps it.

use serde::{Deserialize, Serialize};

/// What a divider slide starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub name: String,
    /// 0 for a chapter, 1 for a sub-chapter.
    pub level: u8,
}

/// One line of the list on a divider slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub name: String,
    pub level: u8,
    pub tone: Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The chapter that starts here.
    Current,
    /// The chapter around the sub-chapter that starts here.
    Around,
    Other,
}

/// The list on the divider slide at `at`. `slides` holds every slide of the deck in order, `None` for a plain one.
/// A sub-chapter with no chapter above it counts as a chapter.
pub fn list(slides: &[Option<Chapter>], at: usize) -> Vec<Line> {
    let mut has_chapter = false;
    let mut lines = Vec::new();
    let mut around = None;
    let mut last_chapter = None;
    for (i, chapter) in slides.iter().enumerate() {
        let Some(chapter) = chapter else { continue };
        has_chapter |= chapter.level == 0;
        let level = if has_chapter { chapter.level } else { 0 };
        if level == 0 {
            last_chapter = Some(lines.len());
        }
        let tone = if i == at { Tone::Current } else { Tone::Other };
        if i == at && level > 0 {
            around = last_chapter;
        }
        lines.push(Line { name: chapter.name.clone(), level, tone });
    }
    if let Some(around) = around {
        lines[around].tone = Tone::Around;
    }
    lines
}

/// The number of the chapter that starts at `at`: "02", a sub-chapter "2.1".
pub fn number(slides: &[Option<Chapter>], at: usize) -> Option<String> {
    slides.get(at)?.as_ref()?;
    let mut lines = list(slides, at);
    lines.truncate(slides[..=at].iter().flatten().count());
    let chapter = lines.iter().filter(|l| l.level == 0).count();
    let sub = lines.iter().rev().take_while(|l| l.level > 0).count();
    Some(if sub == 0 { format!("{chapter:02}") } else { format!("{chapter}.{sub}") })
}

/// The chapter a slide belongs to, together with the sub-chapter.
pub fn heading(slides: &[Option<Chapter>], at: usize) -> Option<String> {
    if at >= slides.len() {
        return None;
    }
    let divider = slides[..=at].iter().rposition(Option::is_some)?;
    let open: Vec<String> = list(slides, divider).into_iter().filter(|l| l.tone != Tone::Other).map(|l| l.name).collect();
    Some(open.join(" – "))
}

/// The slide of the chapter around the sub-chapter that starts at `at`.
pub fn around(slides: &[Option<Chapter>], at: usize) -> Option<usize> {
    slides.get(at)?.as_ref().filter(|c| c.level > 0)?;
    slides[..at].iter().rposition(|slide| slide.as_ref().is_some_and(|c| c.level == 0))
}

/// The slides of all sub-chapters in the same chapter as the one that starts at `at`.
pub fn siblings(slides: &[Option<Chapter>], at: usize) -> Vec<usize> {
    let first = around(slides, at).map_or(0, |chapter| chapter + 1);
    let has_sub = |i: &usize| slides[*i].is_some();
    (first..slides.len()).take_while(|i| slides[*i].as_ref().is_none_or(|c| c.level > 0)).filter(has_sub).collect()
}

/// The new order of all slides when the lines of the agenda come in this order. Each line takes the plain slides behind its
/// divider along, and what stands before the first divider stays there.
pub fn slide_order(slides: &[Option<Chapter>], lines: &[usize]) -> Vec<usize> {
    let starts: Vec<usize> = (0..slides.len()).filter(|i| slides[*i].is_some()).collect();
    let start = |line: usize| starts.get(line).copied().unwrap_or(slides.len());
    (0..start(0)).chain(lines.iter().flat_map(|line| start(*line)..start(*line + 1))).collect()
}

/// The new order of the lines when line `from` is dropped where `to` lines stand above it now. A chapter takes its
/// sub-chapters along and goes around those of another one, a sub-chapter moves alone. Levels count as in [`list`].
pub fn drop_line(levels: &[u8], from: usize, mut to: usize) -> Vec<usize> {
    if from >= levels.len() {
        return (0..levels.len()).collect();
    }
    let first = levels.iter().position(|level| *level == 0).unwrap_or(levels.len());
    let is_chapter = |line: usize| line < first || levels.get(line).is_none_or(|level| *level == 0);
    let end = |line: usize| (line + 1..).find(|i| is_chapter(*i)).unwrap_or(levels.len());
    let moved = from..if is_chapter(from) { end(from) } else { from + 1 };
    if is_chapter(from) && !is_chapter(to) {
        let start = (0..to).rfind(|i| is_chapter(*i)).unwrap_or(0);
        let (above, below) = (to - start, end(to) - to);
        // In the middle it goes on the way it was dragged.
        to = if above < below || (above == below && from > to) { start } else { end(to) };
    }
    let mut order: Vec<usize> = (0..levels.len()).filter(|line| !moved.contains(line)).collect();
    let at = order.iter().filter(|line| **line < to).count();
    order.splice(at..at, moved);
    order
}

/// A name for a new chapter that no other one has.
pub fn new_name(slides: &[Option<Chapter>], level: u8) -> String {
    let kind = if level == 0 { "Section" } else { "Sub-section" };
    let same = slides.iter().flatten().filter(|c| c.level == level).count();
    let is_free = |name: &String| slides.iter().flatten().all(|c| c.name != *name);
    (same + 1..).map(|n| format!("{kind} {n}")).find(is_free).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(level: u8, name: &str) -> Option<Chapter> {
        Some(Chapter { name: name.into(), level })
    }

    /// Cover, Market with Europe and Asia, Plan. Every divider is followed by a slide of its own.
    fn deck() -> Vec<Option<Chapter>> {
        vec![None, at(0, "Market"), None, at(1, "Europe"), None, at(1, "Asia"), None, at(0, "Plan"), None]
    }

    /// `*` the current line, `+` the chapter around it, `>` a sub-chapter.
    fn show(slides: &[Option<Chapter>], at: usize) -> String {
        let line = |l: &Line| {
            let tone = match l.tone {
                Tone::Current => "*",
                Tone::Around => "+",
                Tone::Other => "",
            };
            format!("{}{tone}{}", ">".repeat(l.level.into()), l.name)
        };
        list(slides, at).iter().map(line).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn every_divider_shows_the_whole_agenda_and_where_it_stands() {
        assert_eq!(show(&deck(), 1), "*Market >Europe >Asia Plan");
        assert_eq!(show(&deck(), 5), "+Market >Europe >*Asia Plan");
        assert_eq!(show(&deck(), 7), "Market >Europe >Asia *Plan");
        assert_eq!(show(&deck(), 0), "Market >Europe >Asia Plan", "a plain slide stands nowhere");
    }

    #[test]
    fn the_agenda_follows_the_slides_when_they_are_moved() {
        let mut slides = deck();
        let plan: Vec<_> = slides.drain(7..9).collect();
        slides.splice(1..1, plan);
        assert_eq!(show(&slides, 1), "*Plan Market >Europe >Asia");
        slides.swap(5, 7);
        assert_eq!(show(&slides, 7), "Plan +Market >Asia >*Europe");
        let asia = slides.remove(5);
        slides.insert(1, asia);
        assert_eq!(show(&slides, 1), "*Asia Plan Market >Europe", "with no chapter above it, it is one itself");
        assert_eq!(slides[1], at(1, "Asia"), "and goes back to its level when it is moved back");
    }

    #[test]
    fn the_agenda_follows_slides_that_come_and_go() {
        let mut slides = deck();
        slides.insert(3, None);
        assert_eq!(show(&slides, 1), "*Market >Europe >Asia Plan", "a plain slide changes nothing");
        slides.insert(7, at(1, "Africa"));
        assert_eq!(show(&slides, 7), "+Market >Europe >Asia >*Africa Plan");
        let mut slides = deck();
        slides.remove(1);
        assert_eq!(show(&slides, 6), "Europe Asia *Plan", "both lost their chapter");
        let mut slides = deck();
        slides.insert(1, at(0, "Summary"));
        slides.remove(2);
        assert_eq!(show(&slides, 3), "+Summary >*Europe >Asia Plan", "they join the chapter before");
    }

    #[test]
    fn a_chapter_can_go_down_a_level_and_up_again() {
        let mut slides = deck();
        slides[7].as_mut().unwrap().level = 1;
        assert_eq!(show(&slides, 7), "+Market >Europe >Asia >*Plan");
        slides[3].as_mut().unwrap().level = 0;
        assert_eq!(show(&slides, 5), "Market +Europe >*Asia >Plan");
        slides[7].as_mut().unwrap().level = 0;
        slides[3].as_mut().unwrap().level = 1;
        assert_eq!(slides, deck());
    }

    #[test]
    fn a_slide_knows_its_chapter() {
        assert_eq!(heading(&deck(), 0), None, "before the first chapter");
        assert_eq!(heading(&deck(), 2).as_deref(), Some("Market"));
        assert_eq!(heading(&deck(), 6).as_deref(), Some("Market – Asia"));
        assert_eq!(heading(&deck(), 8).as_deref(), Some("Plan"));
        assert_eq!(heading(&deck()[2..], 1).as_deref(), Some("Europe"), "the slide of its chapter is gone");
    }

    #[test]
    fn a_new_chapter_gets_a_name_of_its_own() {
        assert_eq!(new_name(&[None], 0), "Section 1");
        assert_eq!(new_name(&deck(), 0), "Section 3");
        assert_eq!(new_name(&deck(), 1), "Sub-section 3");
        assert_eq!(new_name(&[at(0, "Section 2")], 0), "Section 3");
    }

    #[test]
    fn a_sub_chapter_knows_its_chapter_and_the_others_in_it() {
        let slides = deck();
        assert_eq!((around(&slides, 5), siblings(&slides, 5)), (Some(1), vec![3, 5]));
        assert_eq!((around(&slides, 1), around(&slides, 4)), (None, None), "a chapter, and a slide where nothing starts");
        assert_eq!((around(&slides[2..], 1), siblings(&slides[2..], 1)), (None, vec![1, 3]), "the slide of its chapter is gone");
        let two = [at(0, "Market"), at(1, "Europe"), at(0, "Plan"), at(1, "Money"), None, at(1, "People")];
        assert_eq!(siblings(&two, 5), [3, 5]);
    }

    #[test]
    fn a_chapter_is_numbered_by_its_place_and_a_sub_chapter_within_it() {
        let slides = [None, at(0, "Market"), at(1, "Europe"), at(1, "Asia"), None, at(0, "Plan"), at(1, "Money")];
        let numbers: Vec<Option<String>> = (0..slides.len()).map(|i| number(&slides, i)).collect();
        assert_eq!(numbers, [None, Some("01"), Some("1.1"), Some("1.2"), None, Some("02"), Some("2.1")].map(|n| n.map(String::from)));
        assert_eq!(number(&[at(1, "Early")], 0).as_deref(), Some("01"), "with no chapter above it, it counts as one");
    }

    #[test]
    fn slides_follow_the_lines_of_the_agenda() {
        // Market 1 2, Europe 3 4, Asia 5 6, Plan 7 8.
        let order = |lines: &[usize]| slide_order(&deck(), lines);
        assert_eq!(order(&[0, 1, 2, 3]), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(order(&[3, 0, 1, 2]), [0, 7, 8, 1, 2, 3, 4, 5, 6], "the last one goes first, and the cover stays in front");
        assert_eq!(order(&[1, 2, 3, 0]), [0, 3, 4, 5, 6, 7, 8, 1, 2], "a section without its sub-sections");
        assert_eq!(order(&[0, 2, 1, 3]), [0, 1, 2, 5, 6, 3, 4, 7, 8]);
        let slides = [at(1, "Early"), at(0, "Market"), at(1, "Europe"), None, None, at(0, "Plan")];
        assert_eq!(slide_order(&slides, &[2, 3, 1, 0]), [2, 3, 4, 5, 1, 0], "no slide before the first one, and two behind another");
        assert_eq!(slide_order(&[None, None], &[]), [0, 1]);
        assert_eq!(order(&drop_line(&[0, 1, 1, 0], 4, 0)), [0, 1, 2, 3, 4, 5, 6, 7, 8], "a dragged line that is gone by now");
    }

    #[test]
    fn a_dragged_section_takes_its_sub_sections_along() {
        let levels = [0, 1, 1, 0, 1, 0];
        assert_eq!(drop_line(&levels, 3, 0), [3, 4, 0, 1, 2, 5]);
        assert_eq!(drop_line(&levels, 0, 5), [3, 4, 0, 1, 2, 5]);
        assert_eq!(drop_line(&levels, 0, 6), [3, 4, 5, 0, 1, 2], "to the end");
        assert_eq!(drop_line(&levels, 5, 3), [0, 1, 2, 5, 3, 4], "one without sub-sections");
        for (from, to) in [(0, 0), (0, 1), (0, 2), (0, 3), (3, 3), (3, 4), (3, 5), (5, 5), (5, 6)] {
            assert_eq!(drop_line(&levels, from, to), [0, 1, 2, 3, 4, 5], "line {from} is at {to} already");
        }
    }

    #[test]
    fn a_dragged_section_never_lands_inside_another_one() {
        let levels = [0, 0, 1, 1, 1, 0];
        assert_eq!(drop_line(&levels, 5, 2), [0, 5, 1, 2, 3, 4], "nearer to the start");
        assert_eq!(drop_line(&levels, 5, 4), [0, 1, 2, 3, 4, 5], "nearer to the end, where it was");
        assert_eq!(drop_line(&levels, 0, 2), [0, 1, 2, 3, 4, 5]);
        assert_eq!(drop_line(&levels, 0, 4), [1, 2, 3, 4, 0, 5]);
        assert_eq!(drop_line(&levels, 5, 3), [0, 5, 1, 2, 3, 4], "in the middle it goes on the way it was dragged");
        assert_eq!(drop_line(&levels, 0, 3), [1, 2, 3, 4, 0, 5]);
    }

    #[test]
    fn a_dragged_sub_section_moves_alone() {
        let levels = [0, 1, 1, 0, 1];
        assert_eq!(drop_line(&levels, 1, 3), [0, 2, 1, 3, 4]);
        assert_eq!(drop_line(&levels, 1, 5), [0, 2, 3, 4, 1], "into another section");
        assert_eq!(drop_line(&levels, 4, 1), [0, 4, 1, 2, 3]);
        assert_eq!(drop_line(&levels, 2, 0), [2, 0, 1, 3, 4], "before every section");
        for to in [2, 3] {
            assert_eq!(drop_line(&levels, 2, to), [0, 1, 2, 3, 4]);
        }
        // With no section above them, they count as sections.
        let early = [1, 1, 0, 1];
        assert_eq!(drop_line(&early, 0, 2), [1, 0, 2, 3]);
        assert_eq!(drop_line(&early, 0, 3), [1, 2, 3, 0], "so not between a section and its sub-section");
        assert_eq!(drop_line(&early, 2, 1), [0, 2, 3, 1]);
        assert_eq!(drop_line(&[1, 1, 1], 2, 0), [2, 0, 1]);
    }

    #[test]
    fn out_of_bounds_indices_do_not_panic_or_inject_invalid_lines() {
        assert_eq!(heading(&[], 0), None);
        assert_eq!(heading(&deck(), 100), None);
        assert_eq!(drop_line(&[], 0, 0), Vec::<usize>::new());
        assert_eq!(drop_line(&[0, 1, 1, 0], 4, 0), [0, 1, 2, 3]);
        assert_eq!(drop_line(&[0, 1, 1, 0], 99, 2), [0, 1, 2, 3]);
    }
}
