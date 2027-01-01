//! What the rules look for in a text. Every function here expects `text::plain` text.

use super::citations;
use super::text::*;

/// The claims a review does not let pass without proof, with the words that count as each.
const SUPERLATIVES: [(&str, &[&str]); 9] = [
    ("best-in-class", &["best~in~class"]),
    ("superior", &["superior"]),
    ("proven", &["proven"]),
    ("safest", &["safest"]),
    ("safe", &["safe"]),
    ("gold standard", &["gold~standard"]),
    ("cure", &["cure", "cured", "cures"]),
    ("first-and-only", &["first~and~only"]),
    ("unmatched", &["unmatched"]),
];

/// Each superlative once, as written. `allowed` holds lower-case words or phrases the review has let pass.
pub fn superlatives<'a>(s: &'a str, allowed: &[String]) -> Vec<&'a str> {
    let lower = s.to_ascii_lowercase();
    let mut seen = Vec::new();
    let mut found = Vec::new();
    for (label, variants) in SUPERLATIVES {
        let mut hits: Vec<_> = variants.iter().flat_map(|v| word(s, v)).collect();
        hits.sort_unstable();
        for (start, end) in hits {
            let written = &lower[start..end];
            let let_pass = allowed.iter().any(|a| {
                let phrase = a.as_bytes();
                a == written
                    || a == label
                    || (0..=start).any(|at| lower.as_bytes()[at..].starts_with(phrase) && end <= at + phrase.len())
            });
            if !let_pass && !seen.contains(&written) {
                seen.push(written);
                found.push(&s[start..end]);
            }
        }
    }
    found
}

fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// `HR 0.58`, `hazard ratio = 0.7`.
fn hazard(s: &str, i: usize) -> Option<usize> {
    let label = lit(s, i, "HR").or_else(|| lit(s, i, "hazard ratio")).filter(|_| starts_word(s, i))?;
    let mut at = run(s, label, 4, blank);
    if s[at..].starts_with(['=', ':']) {
        at = run(s, at + 1, 4, blank);
    } else if at == label {
        return None;
    }
    at += usize::from(s[at..].starts_with('0'));
    let end = digits(s, at + 1);
    (s[at..].starts_with('.') && end > at + 1 && !is_word(s, end)).then_some(end)
}

/// `54%`, `HR 0.58`.
fn has_figure(s: &str) -> bool {
    let percent = |i: usize| {
        let end = number(s, i).filter(|_| starts_word(s, i))?;
        let sign = run(s, end, 4, blank);
        s[sign..].starts_with('%').then_some(sign + 1)
    };
    first(s, |i| percent(i).or_else(|| hazard(s, i))).is_some()
}

const ENDPOINTS: [&str; 17] = [
    "ORR", "PFS", "mPFS", "mOS", "DFS", "EFS", "DCR", "DOR", "hazard ratio", "response rate", "overall survival",
    "progression~free", "survival", "efficacy", "remission", "risk reduction", "reduced risk",
];

/// These mean other things in a business text (human resources, operating system), so they need a clinical text around.
// lean: by these words only; add to them when a real claim goes unnoticed.
const SHORT_ENDPOINTS: [&str; 4] = ["OS", "CR", "PR", "HR"];
const CLINICAL: [&str; 6] = ["response", "responders", "progression", "patients", "pts", "placebo"];

fn has_word(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| word(s, w).next().is_some())
}

fn is_clinical(s: &str) -> bool {
    has_word(s, &CLINICAL)
        || first(s, |i| hazard(s, i)).is_some()
        // A confidence interval, in capitals.
        || word(s, "CI").any(|(a, b)| &s[a..b] == "CI")
}

/// "improved … by" within one sentence.
fn improved_by(s: &str) -> bool {
    word_starts(s).any(|i| {
        let Some(after) = lit(s, i, "improved") else { return false };
        let from = ws(s, after);
        from > after
            && word(&s[from..], "by").next().is_some_and(|(at, _)| {
                let between = s[from..from + at].trim_end();
                between.chars().count() <= 80 && !between.contains(['.', '!', '?', '\n'])
            })
    })
}

/// A figure next to an endpoint.
pub fn is_efficacy_claim(s: &str) -> bool {
    has_figure(s) && (has_word(s, &ENDPOINTS) || has_word(s, &SHORT_ENDPOINTS) && is_clinical(s) || improved_by(s))
}

const QUALIFIERS: [&str; 10] = [
    "ITT", "mITT", "per~protocol", "interim", "post~hoc", "exploratory", "vs", "versus", "subgroup", "randomized",
];

/// Whether the text says which patients or which comparison the figure is about.
pub fn has_qualifier(s: &str) -> bool {
    QUALIFIERS.iter().any(|w| word(s, w).next().is_some())
        // Small "pp" is percentage points, not the per-protocol population.
        || word(s, "PP").any(|(a, b)| &s[a..b] == "PP")
        || word_starts(s).any(|i| {
            lit(s, i, "phase").is_some_and(|after| {
                let at = ws(s, after);
                ["III", "II", "I", "1", "2", "3"].iter().any(|n| lit(s, at, n).is_some_and(|end| !is_word(s, end)))
            })
        })
}

/// `n=642`.
pub fn has_denominator(s: &str) -> bool {
    word_starts(s).any(|i| {
        let Some(after) = lit(s, i, "n") else { return false };
        let equals = ws(s, after);
        s[equals..].starts_with('=') && digits(s, ws(s, equals + 1)) > ws(s, equals + 1)
    })
}

/// `[1]`, `^1`, `¹`, `ref. 2` or `Source:`.
pub fn has_citation(s: &str) -> bool {
    first(s, |i| {
        let c = char_at(s, i)?;
        let digit_at = |at: usize| (digits(s, at) > at).then_some(at);
        match c {
            '[' => citations::list(s, i + 1, true).filter(|&end| s[end..].starts_with(']')),
            '^' => digit_at(i + 1),
            _ if is_superscript(c) => {
                let starts = !char_before(s, i).is_some_and(is_superscript);
                (starts && !is_exponent(s, i)).then_some(i + c.len_utf8())
            }
            _ if starts_word(s, i) => lit(s, i, "source:").or_else(|| {
                let after = lit(s, i, "ref")?;
                let dot = after + usize::from(lit(s, after, "s").is_some());
                s[dot..].starts_with('.').then(|| digit_at(ws(s, dot + 1)))?
            }),
            _ => None,
        }
    })
    .is_some()
}

/// The open-item word left in a text, as written.
pub fn status_marker(s: &str) -> Option<&str> {
    first(s, |i| {
        if char_before(s, i).is_some_and(char::is_alphanumeric) {
            return None;
        }
        // "DRAFT" and "CHECK DATA" are marks only in capitals or alone: a draft guidance and "we check data" are plain words.
        [("DRAFT", false), ("TBD", true), ("CHECK DATA", false), ("MLR HOLD", true)]
            .iter()
            .find_map(|&(m, any_case)| lit(s, i, m).filter(|&end| any_case || &s[i..end] == m || &s[i..end] == s.trim()))
            .filter(|&end| !char_at(s, end).is_some_and(char::is_alphanumeric))
    })
    .map(|(a, b)| &s[a..b])
}

fn year(s: &str, i: usize) -> Option<usize> {
    let y = s.get(i..i + 4)?;
    ((y.starts_with("19") || y.starts_with("20")) && digits(y, 0) == 4).then_some(i + 4)
}

/// `2025-2030`.
fn year_range(s: &str, i: usize) -> Option<usize> {
    let joined = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if char_before(s, i).is_some_and(joined) {
        return None;
    }
    let dash = year(s, i)?;
    let end = year(s, dash + usize::from(s[dash..].starts_with('-'))).filter(|_| s[dash..].starts_with('-'))?;
    (!char_at(s, end).is_some_and(joined)).then_some(end)
}

/// `54-60%`, `10-20 mg`.
fn number_range(s: &str, i: usize) -> Option<usize> {
    if char_before(s, i).is_some_and(|c| c.is_ascii_alphanumeric() || ".-/".contains(c)) {
        return None;
    }
    let dash = number(s, i)?;
    let end = number(s, dash + 1).filter(|_| s[dash..].starts_with('-'))?;
    let at = ws(s, end);
    const UNITS: [&str; 14] = [
        "pp", "mg", "kg", "mo", "mos", "month", "months", "week", "weeks", "day", "days", "pts", "patient", "patients",
    ];
    let unit = s[at..].starts_with('%') || UNITS.iter().any(|u| lit(s, at, u).is_some_and(|e| !is_word(s, e)));
    unit.then_some(end)
}

/// Ranges written with a hyphen: what kind they are and the range itself.
pub fn hyphen_ranges(s: &str) -> Vec<(&'static str, &str)> {
    let years = matches(s, |i| year_range(s, i)).into_iter().map(|(a, b)| ("year", &s[a..b]));
    let numbers = matches(s, |i| number_range(s, i)).into_iter().map(|(a, b)| ("numeric", &s[a..b]));
    years.chain(numbers).collect()
}

pub struct PValue<'a> {
    pub written: &'a str,
    /// `p` or `P`.
    pub letter: char,
    pub spaced: bool,
    pub op: char,
    pub number: &'a str,
}

fn p_value(s: &str, i: usize) -> Option<PValue<'_>> {
    let letter = char_at(s, i).filter(|c| matches!(c, 'p' | 'P') && starts_word(s, i))?;
    let sign = run(s, i + 1, 4, blank);
    let op = char_at(s, sign).filter(|c| "=<>≤≥".contains(*c))?;
    let after = sign + op.len_utf8();
    let from = run(s, after, 4, blank);
    let whole = digits(s, from);
    let mut end = whole;
    if s[whole..].starts_with('.') && (1..=12).contains(&(digits(s, whole + 1) - whole - 1)) {
        end = digits(s, whole + 1);
    }
    (whole - from <= 4 && end > from && !is_word(s, end)).then(|| PValue {
        written: &s[i..end],
        letter,
        spaced: sign > i + 1 || from > after,
        op,
        number: &s[from..end],
    })
}

pub fn p_values(s: &str) -> impl Iterator<Item = PValue<'_>> {
    matches(s, |i| p_value(s, i).map(|p| i + p.written.len())).into_iter().filter_map(|(i, _)| p_value(s, i))
}

/// `$` or `USD`, a figure, and where its unit would start.
fn money(s: &str, i: usize, currency: &str) -> Option<usize> {
    let after = lit(s, i, currency).filter(|_| currency == "$" || starts_word(s, i))?;
    let from = if currency == "$" { after } else { ws(s, after) };
    let end = run(s, from, usize::MAX, |c| c.is_ascii_digit() || c == ',' || c == '.');
    (end > from).then(|| ws(s, end))
}

/// The unit as written at `at`, with no letter after it. `M` and `B` count only in capitals.
fn unit(s: &str, at: usize, name: &str, any_case: bool) -> Option<usize> {
    let end = lit(s, at, name).filter(|&end| any_case || &s[at..end] == name)?;
    (!is_word(s, end)).then_some(end)
}

/// The way each unit is written, by family: millions, billions, points, signed changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Units([Option<String>; 11]);

const FAMILIES: [(&str, &[(usize, &str)]); 3] = [
    ("millions", &[(0, "$M"), (1, "$MM"), (2, "USD m")]),
    ("billions", &[(3, "$B"), (4, "$bn"), (5, "USD bn")]),
    ("percentage-point", &[(6, "pp"), (7, "p.p."), (8, "percentage points")]),
];

impl Units {
    fn keep(&mut self, kind: usize, s: &str, at: impl Fn(usize) -> Option<usize>) {
        if self.0[kind].is_none() {
            self.0[kind] = first(s, at).map(|(a, b)| s[a..b].trim().to_string());
        }
    }

    pub fn read(&mut self, s: &str) {
        self.keep(0, s, |i| money(s, i, "$").and_then(|at| unit(s, at, "M", false)));
        self.keep(1, s, |i| money(s, i, "$").and_then(|at| unit(s, at, "MM", false)));
        self.keep(2, s, |i| {
            money(s, i, "USD").and_then(|at| unit(s, at, "m", true)).or_else(|| {
                let after = lit(s, i, "USD").filter(|_| starts_word(s, i))?;
                unit(s, ws(s, after), "m", true).filter(|_| ws(s, after) > after)
            })
        });
        self.keep(3, s, |i| money(s, i, "$").and_then(|at| unit(s, at, "B", false)));
        self.keep(4, s, |i| money(s, i, "$").and_then(|at| unit(s, at, "bn", true)));
        self.keep(5, s, |i| money(s, i, "USD").and_then(|at| unit(s, at, "bn", true)));
        let points = |i: usize| number(s, i).filter(|_| starts_word(s, i)).map(|end| ws(s, end));
        self.keep(6, s, |i| points(i).and_then(|at| unit(s, at, "pp", false)));
        self.keep(7, s, |i| points(i).and_then(|at| lit(s, at, "p.p.")));
        self.keep(8, s, |i| {
            let after = lit(s, points(i)?, "percentage")?;
            let point = ws(s, after);
            unit(s, point, "point", true).or_else(|| unit(s, point, "points", true)).filter(|_| point > after)
        });
        // A hyphen right after a figure or a letter is a range or a name, not a minus sign.
        let change = |i: usize| {
            char_at(s, i).filter(|c| matches!(c, '+' | '-'))?;
            if char_before(s, i).is_some_and(char::is_alphanumeric) {
                return None;
            }
            number(s, ws(s, i + 1)).map(|end| ws(s, end))
        };
        self.keep(9, s, |i| change(i).filter(|&at| s[at..].starts_with('%')).map(|at| at + 1));
        self.keep(10, s, |i| change(i).and_then(|at| unit(s, at, "pp", true)));
    }

    pub fn add(&mut self, other: &Units) {
        for (mine, theirs) in self.0.iter_mut().zip(&other.0) {
            if mine.is_none() {
                mine.clone_from(theirs);
            }
        }
    }

    /// One sentence part for each family written in more than one way.
    pub fn mixed(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (family, kinds) in FAMILIES {
            let seen: Vec<String> =
                kinds.iter().filter_map(|(k, name)| Some(format!("\"{name}\" ({})", self.0[*k].as_ref()?))).collect();
            if seen.len() > 1 {
                problems.push(format!("mixed {family} notation: {}", seen.join(" vs ")));
            }
        }
        if let (Some(percent), Some(points)) = (&self.0[9], &self.0[10]) {
            problems.push(format!("mixed signed delta units: \"%\" ({percent}) vs \"pp\" ({points})"));
        }
        problems
    }
}

/// How many decimals a table cell shows, if it is a figure.
pub fn decimals(cell: &str) -> Option<usize> {
    let mut s = cell.trim();
    if ["N/A", "NA", "ND", "NR"].iter().any(|w| s.eq_ignore_ascii_case(w)) {
        return None;
    }
    s = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or(s);
    s = s.strip_prefix(['+', '-']).unwrap_or(s);
    for currency in ["USD", "EUR", "GBP", "CHF", "$", "€", "£"] {
        if let Some(end) = lit(s, 0, currency) {
            s = s[end..].trim_start();
            break;
        }
    }
    s = s.trim_end();
    for suffix in ["%", "pp", "MM", "bn", "M", "B", "K"] {
        if let Some(at) = s.len().checked_sub(suffix.len()).filter(|&at| lit(s, at, suffix).is_some()) {
            s = &s[..at];
            break;
        }
    }
    let figure = s.replace(',', "");
    let figure = figure.trim().trim_start_matches(['+', '-']);
    (number(figure, 0) == Some(figure.len()))
        .then(|| figure.split_once('.').map_or(0, |(_, decimals)| decimals.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<String> {
        let mut u = Units::default();
        u.read(text);
        u.mixed()
    }

    #[test]
    fn open_items_are_found_before_punctuation_too() {
        // The old version missed these: only spaces, brackets, colons and dashes could end the word.
        for text in ["Confirm the dose, TBD.", "Is this a DRAFT?", "“CHECK DATA”", "mlr hold,"] {
            assert!(status_marker(text).is_some(), "{text}");
        }
        assert!(status_marker("The drafting team, TBDs").is_none());
    }

    #[test]
    fn a_hyphenated_range_is_no_signed_change() {
        // The old version read the "-60%" of a range as a change and reported mixed units.
        assert!(units("ORR 54-60% and +3 pp").is_empty());
        assert_eq!(units("+5% and +3 pp").len(), 1);
        assert_eq!(units("$4 bn and $4B").len(), 1);
    }

    #[test]
    fn claims_the_old_version_let_through() {
        assert_eq!(superlatives("It cures. The safest and safe choice", &[]), ["safest", "safe", "cures"]);
        assert!(is_efficacy_claim("Survival gain, hazard ratio = 0.58"));
        assert!(is_efficacy_claim("Symptoms improved by 40%"));
        assert!(!is_efficacy_claim("Symptoms improved. By 2030 the share is 40%"));
        // "pp" passed for the per-protocol population.
        assert!(!has_qualifier("Response up 5 pp to 40%"));
        assert!(has_qualifier("PP population") && has_qualifier("Phase III") && has_qualifier("phase3"));
    }

    #[test]
    fn short_words_of_a_business_are_no_endpoints() {
        for text in ["HR costs rose 5%", "PR budget up 10%", "OS upgrades at 40%", "CR of the loan book: 12%"] {
            assert!(!is_efficacy_claim(text), "{text}");
        }
        for text in ["HR 0.58", "OS 61% vs 48%, median survival", "CR 32% of patients", "PR 40% (95% CI 31-49)", "HR 0.7 (0.5-0.9); OS", "ORR 54%"] {
            assert!(is_efficacy_claim(text), "{text}");
        }
    }

    #[test]
    fn a_draft_mark_is_in_capitals() {
        for text in ["FDA draft guidance expected in Q3", "We check data quality weekly", "Draft pick"] {
            assert!(status_marker(text).is_none(), "{text}");
        }
        assert!(status_marker("DRAFT").is_some() && status_marker("tbd").is_some());
        // Alone in its box it is a stamp, however it is written.
        assert!(status_marker("Draft").is_some() && status_marker(" check data\r").is_some());
    }

    #[test]
    fn a_unit_is_no_citation() {
        assert!(!has_citation("BMI 32 kg/m², 10⁹/L"));
        assert!(has_citation("as shown¹") && has_citation("[1, 3–4]") && has_citation("refs. 2"));
    }

    #[test]
    fn allowed_phrases_cover_only_themselves() {
        let allowed = ["safe and well tolerated".to_string()];
        assert_eq!(superlatives("Safe and well tolerated. Proven safe", &allowed), ["Proven", "safe"]);
        assert!(superlatives("Superiority unsafe securely", &[]).is_empty());
    }

    #[test]
    fn no_text_breaks_a_matcher() {
        for text in ["HR ", "HR 0", "54", "5–10%", "2025–2030", "p=", "p=0.", "n=", "$", "USD", "[1", "^", "ref.", "é–€…"] {
            is_efficacy_claim(text);
            has_figure(text);
            has_citation(text);
            has_denominator(text);
            hyphen_ranges(text);
            p_values(text).count();
            units(text);
            decimals(text);
            status_marker(text);
        }
    }

    #[test]
    fn figures_in_cells() {
        for (cell, want) in [("412.5", Some(1)), ("14%", Some(0)), ("($1,250.50)", Some(2)), ("5 pp", Some(0))] {
            assert_eq!(decimals(cell), want, "{cell}");
        }
        for cell in ["", "-", "n/a", "Year 2", "1.", "€"] {
            assert_eq!(decimals(cell), None, "{cell}");
        }
    }
}
