//! Finds the numbers in a text and switches them between `1,234.56` and `1.234,56`.

/// How the numbers are written before and after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalMode {
    DotToComma,
    CommaToDot,
}

/// One number to switch. `at` counts in UTF-16 units, like PowerPoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberSwitch {
    pub at: usize,
    pub old: String,
    pub new: String,
}

pub fn swap_dot_comma(number: &str) -> String {
    number
        .chars()
        .map(|c| match c {
            '.' => ',',
            ',' => '.',
            c => c,
        })
        .collect()
}

/// Words that come before the number of a chapter or a version.
const NUMBERED: [&str; 11] =
    ["version", "ver", "release", "section", "sec", "chapter", "figure", "fig", "table", "appendix", "step"];
const CURRENCIES: [&str; 4] = ["EUR", "USD", "GBP", "CHF"];

pub fn number_switches(text: &str, mode: DecimalMode) -> Vec<NumberSwitch> {
    let mut found = Vec::new();
    let mut word_before = "";
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let label = word_before.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase();
        // "No. 2.1" is a label, "no 1.5% fee" is not.
        let is_numbered = NUMBERED.contains(&label.as_str()) || label == "no" && word_before.trim_end().ends_with('.');
        if !is_numbered && !is_address(word) {
            numbers_in(word, mode, |start, old| {
                found.push(NumberSwitch { at: at + word[..start].encode_utf16().count(), old: old.into(), new: swap_dot_comma(old) });
            });
        }
        at += word.encode_utf16().count();
        word_before = word;
    }
    found
}

/// Whether a word is a web or mail address, or a name like `report_2.1`.
fn is_address(word: &str) -> bool {
    let chars: Vec<char> = word.chars().collect();
    word.contains("://") || word.contains(['@', '_', '\\']) || chars.windows(3).any(|w| w[1] == '.' && w[0].is_alphabetic() && w[2].is_alphabetic())
}

fn numbers_in<'a>(word: &'a str, mode: DecimalMode, mut found: impl FnMut(usize, &'a str)) {
    let is_part = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let mut from = 0;
    // Where the number before this one ends, if it stands on its own.
    let mut range_from = None;
    while let Some(start) = word[from..].find(|c: char| c.is_ascii_digit()).map(|i| from + i) {
        let run = word[start..].find(|c| !is_part(c)).map_or(word.len(), |i| start + i);
        let number = word[start..run].trim_end_matches(['.', ',']);
        let (before, after) = (&word[..start], &word[start + number.len()..]);
        let letters = before.rfind(|c: char| !c.is_alphabetic()).map_or(before, |i| before[i..].trim_start_matches(|c: char| !c.is_alphabetic()));
        let is_free = match before.chars().last() {
            Some('.' | ',' | '#') => false,
            // In "$1.5m-2.5m" only the unit lies between the two.
            Some(sign @ ('-' | '/')) => {
                let is_unit = |from: usize| !before[from..].trim_end_matches(sign).contains(['-', '/']);
                !before.contains(char::is_alphabetic) || range_from.is_some_and(is_unit)
            }
            _ => letters.is_empty() || CURRENCIES.contains(&letters),
        };
        // `2.1.pdf` is a name, `2.1.` the end of a sentence.
        let goes_on = after.starts_with(['.', ',']) && after[1..].starts_with(char::is_alphanumeric);
        if is_free && !goes_on && is_written(number, mode) {
            found(start, number);
        }
        range_from = (is_free && !goes_on).then_some(run);
        from = run;
    }
}

/// Whether this is a number with a separator, in the way that `mode` switches from.
fn is_written(number: &str, mode: DecimalMode) -> bool {
    let (decimal, thousands) = match mode {
        DecimalMode::DotToComma => ('.', ','),
        DecimalMode::CommaToDot => (',', '.'),
    };
    let is_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let (whole, fraction) = number.split_once(decimal).map_or((number, None), |(whole, fraction)| (whole, Some(fraction)));
    let groups: Vec<&str> = whole.split(thousands).collect();
    // "p < 0.001" in a deck with commas is a decimal point already: no thousands begin with a zero.
    let is_grouped = groups[0].len() <= 3 && !groups[0].starts_with('0') && groups[1..].iter().all(|g| g.len() == 3);
    let is_ip = groups.len() == 4 && groups.iter().all(|g| g.parse::<u8>().is_ok_and(|n| n.to_string() == *g));
    fraction.is_none_or(is_digits)
        && (fraction.is_some() || groups.len() > 1)
        && groups.iter().all(|g| is_digits(g))
        && (groups.len() == 1 || is_grouped && !is_ip)
}

pub fn switch_numbers(text: &str, mode: DecimalMode) -> String {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    for number in number_switches(text, mode) {
        units.splice(number.at..number.at + number.old.len(), number.new.encode_utf16());
    }
    String::from_utf16_lossy(&units)
}

/// How the numbers of a deck have to be switched, by how most of them are written now.
pub fn likely_mode<'a>(texts: impl Iterator<Item = &'a str>) -> DecimalMode {
    let count = |text, mode| number_switches(text, mode).len();
    let (dots, commas) = texts.fold((0, 0), |(dots, commas), text| {
        (dots + count(text, DecimalMode::DotToComma), commas + count(text, DecimalMode::CommaToDot))
    });
    if commas > dots { DecimalMode::CommaToDot } else { DecimalMode::DotToComma }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DecimalMode::{CommaToDot, DotToComma};

    #[test]
    fn numbers_switch_there_and_back() {
        for (dot, comma) in [
            ("1,234.56", "1.234,56"),
            ("Revenue rose 1,234.56% in Q4. See note 3.", "Revenue rose 1.234,56% in Q4. See note 3."),
            ("$1,234.56 (2.5%), up +0.7pp.", "$1.234,56 (2,5%), up +0,7pp."),
            ("€1.5bn to US$2.1m, EUR3.4k", "€1,5bn to US$2,1m, EUR3,4k"),
            ("1.5–2.5x or 1.5/2.5 or ~-0.3", "1,5–2,5x or 1,5/2,5 or ~-0,3"),
            ("1.5x-2.5x, $1.5m-2.5m, US$1.5-2.1m, €1.5bn/2.1bn, 5x-7.5x", "1,5x-2,5x, $1,5m-2,5m, US$1,5-2,1m, €1,5bn/2,1bn, 5x-7,5x"),
            ("with no 1.5% fee", "with no 1,5% fee"),
            ("10,000,000,000 people", "10.000.000.000 people"),
            ("\"3.75\" and 0.125, 7.", "\"3,75\" and 0,125, 7."),
        ] {
            assert_eq!(switch_numbers(dot, DotToComma), comma);
            assert_eq!(switch_numbers(comma, CommaToDot), dot);
        }
    }

    #[test]
    fn what_only_looks_like_a_number_stays() {
        for text in [
            "https://acme.com/v1.2/3,4?x=1.5",
            "www.acme.com/1.5",
            "acme.com/2,5",
            "ana@1.2.com",
            "v2.1",
            "V2.1, r1.4",
            "version 2.1",
            "Section 3.1 and (Fig. 2,4)",
            "2.1.3",
            "192.168.1.1",
            "192.168.100.200",
            "10.0.0.1",
            "12.05.2026",
            "2026-12-23",
            "report-2.1.pdf",
            "2026-report-2.1",
            "Q3-2.1",
            "v2.1-2.3",
            "No. 2.1",
            "report_2.1",
            "docs/1.2",
            "#1.2",
            "He came. 3 left, 4 stayed.",
            "1, 2, 3",
            "Q4. In 2025, 300 people",
            ".5",
            "",
        ] {
            assert_eq!(switch_numbers(text, DotToComma), text);
            assert_eq!(switch_numbers(text, CommaToDot), text);
        }
    }

    #[test]
    fn a_switched_text_is_not_switched_once_more() {
        for text in ["1.234,56", "0,5", "12.345.678", "p < 0,001"] {
            assert_eq!(switch_numbers(text, DotToComma), text);
        }
        for text in ["1,234.56", "0.5", "p < 0.001", "0.125 and 0.050"] {
            assert_eq!(switch_numbers(text, CommaToDot), text);
        }
    }

    #[test]
    fn positions_count_like_powerpoint() {
        let found = number_switches("🚀 é 1.5 and 1,000", DotToComma);
        let number = |at, old: &str, new: &str| NumberSwitch { at, old: old.into(), new: new.into() };
        assert_eq!(found, [number(5, "1.5", "1,5"), number(13, "1,000", "1.000")]);
    }

    #[test]
    fn the_way_most_numbers_are_written_decides() {
        assert_eq!(likely_mode(["1.5", "1,234"].into_iter()), DotToComma);
        assert_eq!(likely_mode(["1,5", "1,234", "2.000,5", "1.5"].into_iter()), CommaToDot);
        assert_eq!(likely_mode(["1,234", "text"].into_iter()), DotToComma);
    }
}
