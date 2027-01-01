//! Small text matchers. The crate has no regex library, and the rules need only these few shapes.
//! Matchers take a byte offset and give back where the match ends; they only ever start on a whole character.

/// Line and paragraph marks as `\n`, every other odd space (no-break, thin) as a plain one.
pub fn plain(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\r' | '\u{b}' | '\u{c}' | '\u{2028}' | '\u{2029}' => '\n',
            '\t' | '\n' => c,
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect()
}

pub fn is_word(s: &str, i: usize) -> bool {
    s.as_bytes().get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

pub fn starts_word(s: &str, i: usize) -> bool {
    i == 0 || !is_word(s, i - 1)
}

pub fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..)?.chars().next()
}

pub fn char_before(s: &str, i: usize) -> Option<char> {
    s.get(..i)?.chars().next_back()
}

/// Past the longest run of characters that pass `keep`, at most `max` of them. An `i` past the end or inside a
/// character gives `i` back, so a matcher may look one byte further without asking first.
pub fn run(s: &str, i: usize, max: usize, keep: impl Fn(char) -> bool) -> usize {
    i + s.get(i..).unwrap_or_default().chars().take(max).take_while(|&c| keep(c)).map(char::len_utf8).sum::<usize>()
}

pub fn ws(s: &str, i: usize) -> usize {
    run(s, i, usize::MAX, char::is_whitespace)
}

pub fn digits(s: &str, i: usize) -> usize {
    run(s, i, usize::MAX, |c| c.is_ascii_digit())
}

/// `\d+(\.\d+)?`
pub fn number(s: &str, i: usize) -> Option<usize> {
    let end = digits(s, i);
    if end == i {
        return None;
    }
    if s[end..].starts_with('.') && digits(s, end + 1) > end + 1 {
        return Some(digits(s, end + 1));
    }
    Some(end)
}

/// The text `lit`, upper and lower case alike.
pub fn lit(s: &str, i: usize, lit: &str) -> Option<usize> {
    let end = i + lit.len();
    s.as_bytes().get(i..end)?.eq_ignore_ascii_case(lit.as_bytes()).then_some(end)
}

/// The words of `pattern` in any case. A `~` stands for one space or hyphen.
pub fn phrase(s: &str, i: usize, pattern: &str) -> Option<usize> {
    let mut at = i;
    for (n, part) in pattern.split('~').enumerate() {
        if n > 0 {
            at += char_at(s, at).filter(|c| *c == '-' || c.is_whitespace())?.len_utf8();
        }
        at = lit(s, at, part)?;
    }
    Some(at)
}

/// Every place where a word can start.
pub fn word_starts(s: &str) -> impl Iterator<Item = usize> + '_ {
    s.char_indices().map(|(i, _)| i).filter(|&i| starts_word(s, i))
}

/// The leftmost match.
pub fn first(s: &str, at: impl Fn(usize) -> Option<usize>) -> Option<(usize, usize)> {
    s.char_indices().find_map(|(i, _)| Some((i, at(i)?)))
}

/// Where `pattern` stands as a whole word, from the start of the text.
pub fn word<'a>(s: &'a str, pattern: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    word_starts(s).filter_map(move |i| {
        let end = phrase(s, i, pattern)?;
        (!is_word(s, end)).then_some((i, end))
    })
}

/// Every match from left to right, none over another.
pub fn matches(s: &str, at: impl Fn(usize) -> Option<usize>) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match s.is_char_boundary(i).then(|| at(i)).flatten() {
            Some(end) if end > i => {
                found.push((i, end));
                i = end;
            }
            _ => i += 1,
        }
    }
    found
}

pub const SUPERSCRIPTS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

pub fn is_superscript(c: char) -> bool {
    SUPERSCRIPTS.contains(&c)
}

/// Whether the superscript at `i` belongs to a unit or a power (m², cm³, 10⁹) and is no citation.
pub fn is_exponent(s: &str, i: usize) -> bool {
    let before = &s[..i];
    let ten = before
        .strip_suffix("10")
        .is_some_and(|head| !head.ends_with(|c: char| c.is_ascii_digit() || c == '.' || c == ','));
    let metre = ["m", "cm", "mm", "km"].iter().any(|unit| {
        before.strip_suffix(unit).is_some_and(|head| !head.chars().next_back().is_some_and(char::is_alphabetic))
    });
    ten || (metre && matches!(char_at(s, i), Some('²' | '³')))
}
