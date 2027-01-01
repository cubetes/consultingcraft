//! Streams: bands that merge into one wide arrow, or one band that narrows from stage to stage.

use super::common::{deep, filled, paragraphs, pick, words};
use super::draw::{closed, height_of, label, line_to, longest_word, on, open};
use super::meters::{even, number, SIZES};
use super::{
    Choice, Colors, End, Family, Figure, Frame, Kind, Line, Outline, Paragraph, Point, Role, Row,
    Side, Source, Spot, Stand, State, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static STREAMS: Kind = Kind {
    name: "Streams",
    columns: &["Name", "Value", "Text"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 8),
    words: &["result"],
    start,
    choices,
    plan,
    hooks: USUAL,
};

fn start() -> Figure {
    let rows = [
        ("Online shop", "40 %", "Own site and two marketplaces"),
        ("Stores", "30 %", "Twelve shops in five cities"),
        ("Partners", "20 %", "Resellers with a yearly target"),
        ("Direct sales", "10 %", "Large accounts, one owner each"),
    ];
    Figure {
        family: Family::Streams,
        rows: rows
            .iter()
            .map(|&(name, value, text)| Row {
                cells: vec![name.into(), value.into(), text.into()],
                ..Row::default()
            })
            .collect(),
        choices: BTreeMap::new(),
        words: BTreeMap::from([("result".into(), "Revenue 2027".into())]),
    }
}

const MERGE: i32 = 0;
const NARROW: i32 = 1;

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let form = f.choice("form", MERGE);
    let mut out = vec![pick("form", "Form", &["Merge", "Narrow"], form)];
    if form == MERGE {
        out.push(words(f, "result", "Result"));
    }
    out
}

/// The numbers that set the widths: all of them, or none.
fn amounts(f: &Figure, parts: &[usize]) -> Option<Vec<f64>> {
    parts
        .iter()
        .map(|&row| number(f.cell(row, 1)).filter(|v| *v > 0.0))
        .collect()
}

struct Inks {
    ground: u32,
    ink: u32,
    soft: u32,
    /// The hue of the figure, deep enough for white text on a light slide.
    deep: u32,
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let style = colors.style;
    let ground = colors.ground;
    let inks = Inks {
        ground,
        ink: readable_on(style.ink, ground),
        soft: readable_on(style.soft, ground),
        deep: deep(colors),
    };
    let parts = f.parts();
    if parts.is_empty() {
        Vec::new()
    } else if f.choice("form", MERGE) == NARROW {
        narrow(f, &parts, area, &inks)
    } else {
        merge(f, &parts, area, &inks)
    }
}

/// The sizes for a slide this wide, from the largest.
fn sizes(area: Frame) -> impl Iterator<Item = (f64, f64)> {
    SIZES
        .into_iter()
        .filter(move |s| s.0 >= 10.0 || area.width < 600.0)
}

fn fits(paragraphs: &[Paragraph], width: f64, height: f64) -> bool {
    longest_word(paragraphs) <= width && height_of(paragraphs, width) <= height
}

// lean: what is too long for its place loses its last phrases, which stay in the list. Beyond that, a shorter text is due.
fn clip(paragraphs: &mut Vec<Paragraph>, width: f64, height: f64) {
    while paragraphs.len() > 1 && height_of(paragraphs, width) > height {
        paragraphs.pop();
    }
}

/// A text in a room of about even lines, `at` the middle of its left, middle or right edge as `side` says.
fn words_at(
    name: String,
    row: Option<usize>,
    at: Point,
    (width, height): (f64, f64),
    side: Side,
    paragraphs: Vec<Paragraph>,
) -> Spot {
    let wide = even(&paragraphs, width);
    let high = height_of(&paragraphs, wide).min(height) + 2.0;
    let x = match side {
        Side::Left => at.0,
        Side::Middle => at.0 - wide / 2.0,
        Side::Right => at.0 - wide,
    };
    let room = Frame {
        x,
        y: at.1 - high / 2.0,
        width: wide,
        height: high,
    };
    label(name, row, room, side, 0.0, paragraphs)
}

fn merge(f: &Figure, parts: &[usize], area: Frame, inks: &Inks) -> Vec<Spot> {
    let n = parts.len();
    let amounts = amounts(f, parts);
    let slot = area.height / n as f64;
    // Widths: by the numbers, the widest within its slot, or all alike.
    let thick: Vec<f64> = match &amounts {
        Some(v) => {
            let sum: f64 = v.iter().sum();
            let most = v.iter().copied().fold(0.0, f64::max);
            let total = (area.height * 0.66).min((slot - 4.0) * sum / most);
            v.iter().map(|x| (x / sum * total).max(4.0)).collect()
        }
        None => vec![
            (slot - 6.0)
                .min((area.height * 0.68 / n as f64).max(38.0))
                .min(80.0);
            n
        ],
    };

    // Names stand in all bands or beside all of them.
    let has_text = parts.iter().any(|&row| !f.cell(row, 2).is_empty());
    let column = (area.width * 0.31).min(230.0);
    let start = |has_column: bool| area.x + if has_column { column + 10.0 } else { 0.0 };
    let inner = |has_column: bool| (area.x + area.width - start(has_column)) * 0.28 - 14.0;
    let named = |row: usize, sizes: (f64, f64), rgb: u32| {
        let mut out = paragraphs(f, row, 0, sizes.0, rgb);
        out.extend(paragraphs(f, row, 1, sizes.1, rgb));
        out
    };
    let told = |row: usize, sizes: (f64, f64)| paragraphs(f, row, 2, sizes.1, inks.soft);
    let in_bands = |s: (f64, f64)| {
        let width = inner(has_text);
        parts
            .iter()
            .zip(&thick)
            .all(|(&row, &t)| fits(&named(row, s, 0), width, t))
    };
    let inside = sizes(area)
        .find(|&s| {
            in_bands(s)
                && parts
                    .iter()
                    .all(|&row| fits(&told(row, s), column, slot - 4.0))
        })
        .or_else(|| sizes(area).filter(|&s| in_bands(s)).last());
    let has_column = has_text || inside.is_none();
    let size = inside.unwrap_or_else(|| {
        let beside = |s| {
            parts.iter().all(|&row| {
                let mut all = named(row, s, inks.ink);
                all.extend(told(row, s));
                fits(&all, column, slot - 3.0)
            })
        };
        sizes(area)
            .find(|&s| beside(s))
            .unwrap_or_else(|| sizes(area).last().unwrap_or((9.0, 9.0)))
    });

    let (x0, right) = (start(has_column), area.x + area.width);
    let across = right - x0;
    let (x1, x2, x3) = (x0 + across * 0.28, x0 + across * 0.53, x0 + across * 0.56);
    let (sep, to_result) = (1.5, 3.0);
    let shaft = thick.iter().sum::<f64>() + sep * (n as f64 - 1.0);
    let middle = area.y + area.height / 2.0;
    let mut top = middle - shaft / 2.0;

    let mut shapes = Vec::new();
    let mut texts = Vec::new();
    for (i, (&row, &t)) in parts.iter().zip(&thick).enumerate() {
        let from = area.y + slot * (i as f64 + 0.5);
        let to = top + t / 2.0;
        top += t + sep;
        let fill = mix(inks.deep, inks.ground, if i % 2 == 0 { 62 } else { 76 });
        let bend = (x2 - x1) / 2.0;
        let (a, b) = (from - t / 2.0, to - t / 2.0);
        let (c, d) = (to + t / 2.0, from + t / 2.0);
        let steps = vec![
            line_to((x0, a)),
            line_to((x1, a)),
            [(x1 + bend, a), (x2 - bend, b), (x2, b)],
            line_to((x3, b)),
            line_to((x3, c)),
            line_to((x2, c)),
            [(x2 - bend, c), (x1 + bend, d), (x1, d)],
            line_to((x0, d)),
        ];
        let outline = Outline::Path {
            steps,
            is_closed: true,
        };
        shapes.push(Spot {
            role: Role::Flow,
            own: inks.deep,
            joint: Some(sep),
            ..filled(format!("Part {} band", i + 1), Some(row), outline, fill)
        });

        let name = format!("Part {} name", i + 1);
        if inside.is_some() {
            let paragraphs = named(row, size, on(fill));
            if !paragraphs.is_empty() {
                let width = inner(has_text);
                let at = (x0 + 10.0, from);
                texts.push(words_at(
                    name,
                    Some(row),
                    at,
                    (width, t),
                    Side::Left,
                    paragraphs,
                ));
            }
            let mut paragraphs = told(row, size);
            clip(&mut paragraphs, column, slot - 4.0);
            if !paragraphs.is_empty() {
                let at = (area.x + column, from);
                let room = (column, slot - 4.0);
                let name = format!("Part {} text", i + 1);
                texts.push(words_at(name, Some(row), at, room, Side::Right, paragraphs));
            }
        } else {
            let mut paragraphs = named(row, size, inks.ink);
            paragraphs.extend(told(row, size));
            clip(&mut paragraphs, column, slot - 3.0);
            if !paragraphs.is_empty() {
                let at = (area.x + column, from);
                let room = (column, slot - 3.0);
                texts.push(words_at(name, Some(row), at, room, Side::Right, paragraphs));
            }
        }
    }

    // The arrow they become.
    let head_high = (shaft + (shaft * 0.4).min(56.0)).min(area.height);
    let head_long = (head_high * 0.4).min((right - x3) * 0.35);
    let (from, neck) = (x3 + to_result, right - head_long);
    let (up, down) = (middle - shaft / 2.0, middle + shaft / 2.0);
    let arrow = closed(&[
        (from, up),
        (neck, up),
        (neck, middle - head_high / 2.0),
        (right, middle),
        (neck, middle + head_high / 2.0),
        (neck, down),
        (from, down),
    ]);
    shapes.push(Spot {
        role: Role::Core,
        joint: Some(to_result),
        ..filled("Result".into(), None, arrow, inks.deep)
    });
    let width = neck + head_long * 0.3 - from - 16.0;
    let result = |size_pt: f64| -> Vec<Paragraph> {
        let lines = f.words("result").split('\n').map(str::trim);
        lines
            .filter(|line| !line.is_empty())
            .map(|line| Paragraph {
                text: line.into(),
                size_pt,
                rgb: on(inks.deep),
                is_strong: true,
                source: Some(Source::Words("result".into())),
            })
            .collect()
    };
    let size_pt = [22.0, 20.0, 18.0, 16.0, 14.0, 12.0, 11.0, 10.0]
        .into_iter()
        .find(|&s| fits(&result(s), width, shaft))
        .unwrap_or(9.0);
    let paragraphs = result(size_pt);
    if !paragraphs.is_empty() {
        let at = (from + 8.0 + width / 2.0, middle);
        let room = (width, shaft - 2.0);
        texts.push(words_at(
            "Result words".into(),
            None,
            at,
            room,
            Side::Middle,
            paragraphs,
        ));
    }
    shapes.extend(texts);
    shapes
}

/// From the band down to where the text of what drops out begins.
const DROP: f64 = 26.0;

fn narrow(f: &Figure, parts: &[usize], area: Frame, inks: &Inks) -> Vec<Spot> {
    let n = parts.len();
    let full = (area.height * 0.42).min(170.0);
    let heights: Vec<f64> = match amounts(f, parts) {
        Some(v) => {
            let most = v.iter().copied().fold(0.0, f64::max);
            v.iter().map(|x| (x / most * full).max(6.0)).collect()
        }
        None => (0..n)
            .map(|i| full * (1.0 - 0.6 * i as f64 / (n.max(2) - 1) as f64))
            .collect(),
    };
    // The text under the last drop needs a little room beyond the last stage, where the band ends in a point.
    let each = area.width / (n as f64 + 0.34);
    let gap = 2.0;
    let flat = each * 0.68 - 14.0;
    let wide = each - 3.0;
    let named = |row: usize, sizes: (f64, f64), rgb: u32| {
        let mut out = paragraphs(f, row, 0, sizes.0, rgb);
        out.extend(paragraphs(f, row, 1, sizes.1, rgb));
        out
    };
    let told = |row: usize, sizes: (f64, f64)| paragraphs(f, row, 2, sizes.1, inks.soft);

    let most_above = area.height * 0.28;
    let high_above = |s| {
        parts
            .iter()
            .map(|&row| height_of(&named(row, s, 0), wide))
            .fold(0.0, f64::max)
    };
    let below = |above: f64| area.height - above - full - DROP - 4.0;
    let told_fit = |s: (f64, f64), above: f64| {
        parts
            .iter()
            .all(|&row| fits(&told(row, s), wide, below(above)))
    };
    // Names stand in all stages or above all of them.
    let in_stages = |s| {
        parts
            .iter()
            .zip(&heights)
            .all(|(&row, &h)| fits(&named(row, s, 0), flat, h - 6.0))
    };
    let inside = sizes(area).find(|&s| in_stages(s) && told_fit(s, 0.0));
    let size = inside.unwrap_or_else(|| {
        sizes(area)
            .find(|&s| {
                let above = high_above(s);
                above <= most_above
                    && told_fit(s, above + 6.0)
                    && parts
                        .iter()
                        .all(|&row| longest_word(&named(row, s, 0)) <= wide)
            })
            .unwrap_or_else(|| sizes(area).last().unwrap_or((9.0, 9.0)))
    });
    // A word too long for its stage even so: the names above stand in two rows, each over two stages.
    let tiers = if inside.is_none()
        && parts
            .iter()
            .any(|&row| longest_word(&named(row, size, 0)) > wide)
    {
        2
    } else {
        1
    };
    let tier = match inside {
        Some(_) => 0.0,
        None => high_above(size).min(most_above / tiers as f64),
    };
    let above = if inside.is_some() {
        0.0
    } else {
        tier * tiers as f64 + 6.0
    };
    let under = parts
        .iter()
        .map(|&row| height_of(&told(row, size), wide).min(below(above)))
        .fold(0.0, f64::max);
    let under = if under > 0.0 { DROP + under + 2.0 } else { 0.0 };
    let top = area.y + ((area.height - above - full - under) / 2.0).max(0.0) + above;

    let mut shapes = Vec::new();
    let mut texts = Vec::new();
    for (i, (&row, &h)) in parts.iter().zip(&heights).enumerate() {
        let x = area.x + each * i as f64;
        let next = *heights.get(i + 1).unwrap_or(&h);
        let (bend, end) = (x + each * 0.68, x + each - gap);
        let outline = if i + 1 == n {
            let end = x + each;
            closed(&[
                (x, top),
                (end, top),
                (end + each * 0.2, top + h / 2.0),
                (end, top + h),
                (x, top + h),
            ])
        } else {
            let half = (end - bend) / 2.0;
            Outline::Path {
                steps: vec![
                    line_to((x, top)),
                    line_to((end, top)),
                    line_to((end, top + next)),
                    [
                        (end - half, top + next),
                        (bend + half, top + h),
                        (bend, top + h),
                    ],
                    line_to((x, top + h)),
                ],
                is_closed: true,
            }
        };
        shapes.push(Spot {
            joint: Some(gap),
            ..filled(
                format!("Part {} band", i + 1),
                Some(row),
                outline,
                inks.deep,
            )
        });

        let name = format!("Part {} name", i + 1);
        if inside.is_some() {
            let paragraphs = named(row, size, on(inks.deep));
            if !paragraphs.is_empty() {
                // All names on one line across the top, however high their stage is.
                let room = Frame {
                    x: x + 8.0,
                    y: top + 4.0,
                    width: flat,
                    height: height_of(&paragraphs, flat).min(h - 4.0),
                };
                let mut spot = label(name, Some(row), room, Side::Left, 0.0, paragraphs);
                if let Some(text) = &mut spot.text {
                    text.stand = Stand::Top;
                }
                texts.push(spot);
            }
        } else {
            let mut paragraphs = named(row, size, inks.ink);
            let width = (each * tiers as f64 - 3.0).min(area.x + area.width - x - 2.0);
            clip(&mut paragraphs, width, tier);
            if !paragraphs.is_empty() {
                let high = height_of(&paragraphs, width).min(tier);
                let room = Frame {
                    x: x + 2.0,
                    y: top - 6.0 - tier * (i % tiers) as f64 - high,
                    width,
                    height: high,
                };
                let mut spot = label(name, Some(row), room, Side::Left, 0.0, paragraphs);
                if let Some(text) = &mut spot.text {
                    text.stand = Stand::Bottom;
                }
                texts.push(spot);
            }
        }

        let mut paragraphs = told(row, size);
        clip(&mut paragraphs, wide, below(above));
        if paragraphs.is_empty() {
            continue;
        }
        let at = (bend + each * 0.16 - 1.0, top + (h + next) / 2.0 + 3.0);
        let tip = top + full + DROP - 6.0;
        shapes.push(Spot {
            name: format!("Part {} drop", i + 1),
            row: Some(row),
            role: Role::Line,
            own: inks.deep,
            state: State::Usual,
            outline: open(&[at, (at.0, tip)]),
            fill: None,
            line: Some(Line {
                rgb: inks.deep,
                weight_pt: 1.5,
                is_dashed: false,
                ends: [End::Plain, End::Arrow],
                clear: 0.0,
            }),
            turn: 0.0,
            joint: None,
            gradient: None,
            text: None,
        });
        let width = even(&paragraphs, wide);
        let high = height_of(&paragraphs, width).min(below(above)) + 2.0;
        let room = Frame {
            x: at.0 - width / 2.0,
            y: top + full + DROP - 2.0,
            width,
            height: high,
        };
        let name = format!("Part {} text", i + 1);
        let mut spot = label(name, Some(row), room, Side::Middle, 0.0, paragraphs);
        if let Some(text) = &mut spot.text {
            text.stand = Stand::Top;
        }
        texts.push(spot);
    }
    shapes.extend(texts);
    shapes
}
