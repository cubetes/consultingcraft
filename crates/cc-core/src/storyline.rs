//! Storyline: the story of a deck before its slides. Nothing here touches PowerPoint.
//! An outline is a list of sections, one for each supporting point, with the slides that carry it.

use crate::agenda::Chapter;
use crate::mlr::lint::Severity;
use serde::{Deserialize, Serialize};

/// The part a slide plays in the story.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Situation,
    Complication,
    Resolution,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slide {
    /// What the slide says, in one sentence.
    pub title: String,
    /// What follows from it, the "so what".
    pub takeaway: String,
    pub role: Option<Role>,
    /// The id of the ready-made slide in the Library to start from.
    pub library: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    /// The line in the agenda. A section without one gets no divider.
    pub title: String,
    pub slides: Vec<Slide>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// Counted through the whole outline, from 0.
    pub slide: usize,
    pub severity: Severity,
    pub message: String,
    pub advice: &'static str,
}

const MAX_TITLE_WORDS: usize = 18;

// lean: English word lists only; other languages get their own when the roadmap reaches them.
const VERBS: &str = "accelerate accelerates accelerated accelerating achieve achieves achieved add adds added address addresses \
    advance advances align aligns anchor anchors boost boosts build builds capture captures captured close closes compress compresses \
    confirm confirms confirmed consolidate consolidates contain contains create creates cut cuts decrease decreases decreased defend \
    defends deliver delivers delivered demonstrate demonstrates demonstrated drive drives driven drove eliminate eliminates enable enables \
    exceed exceeds exceeded expand expands expanded face faces fall falls fallen fell gain gains generate generates grow grows growing grew guide \
    guides help helps hold holds improve improves improved increase increases increased justify justifies lead leads leading led lift \
    lifts lose loses lost lower lowers maintain maintains maximize maximizes meet meets mitigate mitigates move moves narrow narrows offset offsets \
    outperform outperforms overcome overcomes peak peaks position positions preserve preserves prevent prevents prioritize prioritizes \
    protect protects prove proves raise raises reach reaches reached reduce reduces reduced reinforce reinforces remain remains replace \
    replaces represent represents require requires reshape reshapes retain retains reveal reveals reverse reverses rise rises risen rose scale \
    scales secure secures shift shifts show shows signal signals slow slows stabilize stabilizes strengthen strengthens support \
    supports surpass surpasses sustain sustains target targets transform transforms unlock unlocks validate validates win wins yield \
    yields is are was were will";

/// The first word of a label such as "Market Overview".
const TOPICS: &str = "market executive product brand competitive clinical safety efficacy launch financial commercial pricing access \
    pipeline portfolio regional global patient sales revenue growth strategy strategic regulatory medical appendix summary overview \
    background introduction agenda conclusion update review analysis landscape profile timeline roadmap highlights outlook dashboard \
    snapshot context data results metrics kpi kpis q1 q2 q3 q4 h1 h2 section part chapter";

/// What may follow it in a label.
const TAILS: &str = "and & of for in vs vs. by overview summary update review analysis landscape profile timeline roadmap highlights \
    outlook dashboard snapshot context data results metrics background introduction plan strategy assessment deep-dive deepdive \
    comparison trend trends dynamics drivers structure sizing segmentation positioning performance funnel flow readout findings steps \
    appendix next key executive market clinical commercial financial global regional product brand patient competitive safety efficacy \
    pricing access launch pipeline portfolio regulatory medical us eu eu5 row ww 1 2 3 4";

fn listed(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|w| w == word)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
}

fn has_verb(title: &str) -> bool {
    words(&title.to_ascii_lowercase()).any(|word| listed(VERBS, word))
}

/// A figure with or without a unit, a percentage or an amount of money. "Q4" and "FY2027" are names.
fn has_number(title: &str) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let figure = |word: &str| {
        let unit = word.trim_start_matches(digit);
        unit.len() < word.len() && (unit.is_empty() || listed("x bp bps pp pts mo mos month months yr yrs year years B M K", unit))
    };
    words(title).any(figure)
        || title.split('%').rev().skip(1).any(|before| before.trim_end().ends_with(digit))
        || title.split(['$', '€', '£']).skip(1).any(|after| after.trim_start().starts_with(digit))
}

fn is_label(title: &str) -> bool {
    let lower = title.trim_end_matches(['.', ':', '!', '?']).to_ascii_lowercase();
    let mut text = lower.split_whitespace().collect::<Vec<_>>().join(" ").replace("deep dive", "deep-dive");
    for phrase in ["table of contents", "key findings", "next steps"] {
        if let Some(rest) = text.strip_prefix(phrase) {
            text = format!("agenda{rest}");
        }
    }
    let number = |digits: &str| digits.chars().all(|c| c.is_ascii_digit());
    let topic = |word: &str| listed(TOPICS, word) || word.strip_prefix("fy").is_some_and(|y| (2..=4).contains(&y.len()) && number(y));
    let tail = |word: &str| listed(TAILS, word) || (word.len() == 4 && word.starts_with("20") && number(word));
    let mut words = text.split(' ');
    words.next().is_some_and(topic) && words.all(tail)
}

/// What is wrong with the titles and takeaways, in the order of the slides.
pub fn audit_titles(sections: &[Section]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (at, slide) in sections.iter().flat_map(|section| &section.slides).enumerate() {
        let mut add = |severity, message, advice| findings.push(Finding { slide: at, severity, message, advice });
        let title = slide.title.trim();
        if title.is_empty() {
            add(Severity::Warning, "The title is empty.".to_string(), "Say in one sentence what the slide shows and why it matters.");
        } else {
            if is_label(title) || !(has_verb(title) || has_number(title)) {
                let advice = "Say what changes, by how much and why it matters, for example \"Sales grow 18% a year in Europe\".";
                add(Severity::Warning, format!("\"{title}\" names a topic and says nothing about it."), advice);
            }
            let count = title.split_whitespace().count();
            if count > MAX_TITLE_WORDS {
                let message = format!("The title has {count} words. Keep it to {MAX_TITLE_WORDS}.");
                add(Severity::Warning, message, "Move the background into the takeaway.");
            }
        }
        if slide.takeaway.trim().is_empty() {
            add(Severity::Info, "There is no takeaway.".to_string(), "Add one line on what follows from the slide.");
        }
    }
    findings
}

/// One slide of the deck to build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<'a> {
    /// The divider that starts a section. The agenda is made of these.
    Divider(Chapter),
    Slide(&'a Slide),
}

/// The slides of the empty deck, in order. The slides of a section without a title join the chapter above.
pub fn plan(sections: &[Section]) -> Vec<Step<'_>> {
    let mut steps = Vec::new();
    for section in sections {
        let name = section.title.trim();
        if !name.is_empty() {
            steps.push(Step::Divider(Chapter { name: name.into(), level: 0 }));
        }
        steps.extend(section.slides.iter().map(Step::Slide));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agenda::{self, Tone};

    fn slide(title: &str, takeaway: &str) -> Slide {
        Slide { title: title.into(), takeaway: takeaway.into(), ..Default::default() }
    }

    fn section(title: &str, slides: Vec<Slide>) -> Section {
        Section { title: title.into(), slides }
    }

    /// An invented brand plan, with one title that is only a topic and one slide without a takeaway.
    fn sample() -> Vec<Section> {
        vec![
            section(
                "Executive Summary",
                vec![
                    slide("Vexolimab targets a $4.2B high-unmet-need niche with durable first-mover advantage", "Prioritize biologic-experienced centers."),
                    slide("Disciplined GTN contracting preserves 61% net realization at peak U.S. demand", "Rebate discipline offsets headwinds."),
                ],
            ),
            section(
                "Market & Epidemiology",
                vec![
                    slide("Market Overview", "The diagnosed cohort expands 8% annually."),
                    slide("Biologic-experienced patients represent 62% of value across top five EU markets", "Germany and France account for 54%."),
                ],
            ),
            section(
                "Clinical Differentiation",
                vec![
                    slide("Vexolimab reduces progression risk 38% across pivotal Phase 3 subgroups (HR 0.62)", ""),
                    slide("Sustained 24-month PFS separation confirms durable clinical benefit vs. standard of care", "Curves diverge after Month 6."),
                ],
            ),
            section(
                "Launch & P&MA",
                vec![
                    slide("Wave 1 launch sequence accelerates U.S. uptake 22% above median class analogs", "Early payer exchange saves 4 months."),
                    slide("Coordinated FDA, EMA, and HTA submissions protect 18 months of early peak access", "Prepare the dossiers in parallel."),
                ],
            ),
        ]
    }

    /// The findings of one slide with this title and a takeaway.
    fn check(title: &str) -> Vec<Finding> {
        audit_titles(&[section("One", vec![slide(title, "Present")])])
    }

    #[test]
    fn the_sample_has_one_topic_title_and_one_missing_takeaway() {
        let sections = sample();
        assert_eq!((sections.len(), sections.iter().map(|s| s.slides.len()).sum::<usize>()), (4, 8));
        let findings = audit_titles(&sections);
        assert_eq!(findings.iter().map(|f| (f.slide, f.severity)).collect::<Vec<_>>(), [(2, Severity::Warning), (4, Severity::Info)]);
        assert!(findings[0].message.contains("Market Overview"));
        assert!(findings[1].message.contains("takeaway"));
    }

    #[test]
    fn empty_topic_and_long_titles_and_missing_takeaways_are_found() {
        let long = "Vexolimab consistently drives substantial durable revenue expansion across every single major global market segment exceeding analyst consensus forecasts by 25% throughout the entire launch period";
        let sections = [section(
            "One",
            vec![
                slide("   ", "Present"),
                slide("Clinical Trial Data", "Present"),
                slide(long, "Present"),
                slide("Wave 1 markets drive 74% of peak revenue by Year 4", "  "),
                slide("Focused launch sequencing lifts peak net sales 18% above baseline forecast", "Move 30% of field effort."),
            ],
        )];
        let findings = audit_titles(&sections);
        let of = |slide: usize| findings.iter().filter(|f| f.slide == slide).map(|f| f.severity).collect::<Vec<_>>();
        assert_eq!([of(0), of(1), of(2), of(3), of(4)], [vec![Severity::Warning], vec![Severity::Warning], vec![Severity::Warning], vec![Severity::Info], vec![]]);
        assert!(findings[2].message.contains("18"), "{}", findings[2].message);
    }

    #[test]
    fn eighteen_words_are_still_fine() {
        let words = |n: usize| format!("Sales grew{}", " more".repeat(n - 2));
        assert_eq!(check(&words(18)), []);
        assert_eq!(check(&words(19)).len(), 1);
    }

    #[test]
    fn a_label_stays_a_topic_with_a_year_or_a_number_in_it() {
        for title in ["Market Overview 2030", "Market overview 2030.", "Q3 Results", "Key findings 2025", "Next steps for 2026", "Results deep dive 2025", "EU5 market sizing", "Table of contents"] {
            assert_eq!(check(title).len(), 1, "{title}");
        }
    }

    #[test]
    fn a_number_or_a_verb_makes_a_statement() {
        for title in ["Q3 sales grew 12%", "Two new markets by 2030", "A $4bn niche", "A €4bn niche", "£ 3bn of value", "Peak share of 5pp", "Germany is the first market"] {
            assert_eq!(check(title), [], "{title}");
        }
    }

    #[test]
    fn verbs_the_old_list_missed_count_too() {
        for title in [
            "Sales fell after generics arrived", "Prices rose across Europe", "We lose share to biosimilars", "Payers lost patience",
            "New centers reach rural patients", "Two studies justify the price", "Both arms surpass placebo", "Contracts address payer concerns",
        ] {
            assert_eq!(check(title), [], "{title}");
        }
    }

    #[test]
    fn a_word_only_counts_whole() {
        for title in ["Island hopping", "Q4 and FY2027", "A 2x2 view"] {
            assert_eq!(check(title).len(), 1, "{title}");
        }
    }

    #[test]
    fn the_deck_is_each_divider_and_then_its_slides() {
        let sections = sample();
        let steps = plan(&sections);
        let shown: Vec<String> = steps
            .iter()
            .map(|step| match step {
                Step::Divider(chapter) => format!("# {}", chapter.name),
                Step::Slide(slide) => slide.title.chars().take(6).collect(),
            })
            .collect();
        assert_eq!(
            shown,
            ["# Executive Summary", "Vexoli", "Discip", "# Market & Epidemiology", "Market", "Biolog", "# Clinical Differentiation", "Vexoli", "Sustai", "# Launch & P&MA", "Wave 1", "Coordi"]
        );
        // The agenda on the second divider shows all four, and stands on the second.
        let chapters: Vec<Option<Chapter>> = steps.iter().map(|step| if let Step::Divider(c) = step { Some(c.clone()) } else { None }).collect();
        let tones: Vec<Tone> = agenda::list(&chapters, 3).iter().map(|line| line.tone).collect();
        assert_eq!(tones, [Tone::Other, Tone::Current, Tone::Other, Tone::Other]);
    }

    #[test]
    fn a_section_without_a_title_has_no_divider_and_one_without_slides_has_one() {
        let sections = [section(" ", vec![slide("Cover", "")]), section("  Plan ", vec![])];
        assert_eq!(plan(&sections), [Step::Slide(&sections[0].slides[0]), Step::Divider(Chapter { name: "Plan".into(), level: 0 })]);
    }

    #[test]
    fn nothing_written_builds_nothing() {
        assert_eq!((audit_titles(&[]), plan(&[])), (vec![], vec![]));
    }
}
