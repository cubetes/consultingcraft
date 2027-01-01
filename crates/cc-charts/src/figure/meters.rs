//! Meters: a value for each, as a gauge, a ring or a bar, with its name under it.

use super::common::{filled, paragraphs, pick};
use super::draw::{closed, height_of, hues, label, longest_word, ring_piece, width_of, Cut};
use super::{
    Choice, Colors, Control, Family, Figure, Frame, Kind, Outline, Paragraph, Row, Side, Source,
    Spot, Stand, State, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static METERS: Kind = Kind {
    name: "Meters",
    columns: &["Name", "Value", "Text"],
    name_column: 0,
    part: "meter",
    levels: 0,
    parts: (1, 6),
    words: &["low", "high"],
    start,
    choices,
    plan,
    hooks: USUAL,
};

fn start() -> Figure {
    let rows = [
        ("On-time delivery", "92 %", "Up from 84 % a year ago"),
        ("Customer score", "68 %", "Answers are still too slow"),
        ("Online orders", "34 %", "The goal is half by 2027"),
    ];
    Figure {
        family: Family::Meters,
        rows: rows
            .iter()
            .map(|&(name, value, text)| Row {
                cells: vec![name.into(), value.into(), text.into()],
                ..Row::default()
            })
            .collect(),
        choices: BTreeMap::new(),
        words: BTreeMap::new(),
    }
}

/// "72", "72 %" or "72,5". Spaces between thousands are fine; words and units are not.
pub(super) fn number(text: &str) -> Option<f64> {
    let plain: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let plain = plain.strip_suffix('%').unwrap_or(&plain).replace(',', ".");
    plain.parse().ok().filter(|v: &f64| v.is_finite())
}

/// What each meter shows, of a hundred. A list that is all below 1, written with a point or a comma and without a
/// percent sign, is read as parts of a whole: 0.72 is 72.
pub(super) fn read(f: &Figure) -> Vec<Option<f64>> {
    let cells: Vec<&str> = f.parts().into_iter().map(|row| f.cell(row, 1)).collect();
    let readable: Vec<(&str, f64)> = cells
        .iter()
        .filter_map(|&c| Some((c, number(c)?)))
        .collect();
    let is_share = readable.iter().all(|&(c, v)| v < 1.0 && !c.contains('%'))
        && readable.iter().any(|&(c, _)| c.contains(['.', ',']));
    let by = if is_share { 100.0 } else { 1.0 };
    cells
        .iter()
        .map(|c| number(c).map(|v| (v * by).clamp(0.0, 100.0)))
        .collect()
}

const GAUGE: i32 = 0;
const RING: i32 = 1;
const BAR: i32 = 2;

/// Below the first it is red, from the second on green, unless the user says otherwise.
const LIMITS: [(&str, f64); 2] = [("low", 40.0), ("high", 70.0)];

fn limit(f: &Figure, which: usize) -> f64 {
    let (id, usual) = LIMITS[which];
    number(f.words(id)).unwrap_or(usual)
}

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let mut out = vec![
        pick(
            "form",
            "Form",
            &["Gauge", "Ring", "Bar"],
            f.choice("form", GAUGE),
        ),
        Choice {
            id: "steps",
            label: "Steps".into(),
            control: Control::Slide {
                least: 0,
                most: 20,
                step: 1,
                unit: "",
                value: f.choice("steps", 10),
            },
        },
        pick(
            "colors",
            "Colors",
            &["One color", "By limits"],
            f.choice("colors", 0),
        ),
    ];
    if f.choice("colors", 0) == 1 {
        for (which, label) in [(0, "Red below"), (1, "Green from")] {
            let id = LIMITS[which].0;
            out.push(Choice {
                id,
                label: label.into(),
                control: Control::Words {
                    value: Some(f.words(id))
                        .filter(|w| !w.is_empty())
                        .map_or_else(|| limit(f, which).to_string(), String::from),
                },
            });
        }
    }
    out
}

/// Sizes of the name and of the text under it, from the largest to the smallest. Under 10 pt only on a small slide part.
pub(super) const SIZES: [(f64, f64); 8] = [
    (16.0, 14.0),
    (15.0, 13.0),
    (14.0, 12.0),
    (13.0, 11.0),
    (12.0, 11.0),
    (11.0, 10.0),
    (10.0, 10.0),
    (9.0, 9.0),
];

/// Between a meter and its name.
const UNDER: f64 = 6.0;

/// Its name, and the text under it.
fn words(f: &Figure, row: usize, sizes: (f64, f64), ink: u32, soft: u32) -> Vec<Paragraph> {
    let mut out = paragraphs(f, row, 0, sizes.0, ink);
    out.extend(paragraphs(f, row, 2, sizes.1, soft));
    out
}

/// Narrower as long as the text takes no more lines, so that they are about even.
pub(super) fn even(paragraphs: &[Paragraph], most: f64) -> f64 {
    let high = height_of(paragraphs, most);
    let least = longest_word(paragraphs) + 1.0;
    let mut width = most;
    while width - 4.0 >= least && height_of(paragraphs, width - 4.0) <= high {
        width -= 4.0;
    }
    width
}

/// How large the meters are when they stand in this many rows.
struct Layout {
    across: usize,
    cell: (f64, f64),
    gap: (f64, f64),
    /// Of every name and text, the same for all meters.
    labels: Vec<Vec<Paragraph>>,
    label_high: f64,
    /// The radius of a gauge or a ring, the width of a bar.
    size: f64,
    /// The height of the meter itself.
    high: f64,
}

fn layout(f: &Figure, area: Frame, form: i32, rows: usize, ink: u32, soft: u32) -> Layout {
    let parts = f.parts();
    let across = parts.len().div_ceil(rows).max(1);
    let gap = ((area.width * 0.035).clamp(8.0, 36.0), 14.0);
    let cell =
        (
            // One meter alone has room to be larger.
            ((area.width - gap.0 * (across as f64 - 1.0)) / across as f64)
                .min(if parts.len() == 1 { 420.0 } else { 300.0 }),
            (area.height - gap.1 * (rows as f64 - 1.0)) / rows as f64,
        );
    let tallest = |labels: &[Vec<Paragraph>]| {
        labels
            .iter()
            .map(|l| height_of(l, cell.0))
            .fold(0.0, f64::max)
    };
    let room = cell.1 * 0.4;
    let mut labels = Vec::new();
    // A name is never so large that it competes with the value over it.
    let largest = (cell.0 / 9.0).max(11.0);
    for sizes in SIZES
        .into_iter()
        .filter(|s| s.0 <= largest && (s.0 >= 10.0 || area.width < 600.0))
    {
        labels = parts
            .iter()
            .map(|&row| words(f, row, sizes, ink, soft))
            .collect();
        let whole_words = labels.iter().all(|l| longest_word(l) <= cell.0);
        if whole_words && tallest(&labels) <= room {
            break;
        }
    }
    // lean: what is still too long loses its last phrases, which stay in the list. Beyond that, a shorter text is due.
    for label in &mut labels {
        while label.len() > 1 && height_of(label, cell.0) > room {
            label.pop();
        }
    }
    let label_high = tallest(&labels).min(cell.1 * 0.5) + 2.0;
    let free = cell.1 - label_high - UNDER;
    let (size, high) = match form {
        RING => {
            let r = (cell.0 / 2.0).min(free / 2.0).min(125.0);
            (r, 2.0 * r)
        }
        BAR => {
            let widest = if parts.len() == 1 { 420.0 } else { 260.0 };
            (cell.0.min(widest), free.min(76.0))
        }
        _ => {
            let r = (cell.0 / 2.0).min(free).min(150.0);
            (r, r)
        }
    };
    Layout {
        across,
        cell,
        gap,
        labels,
        label_high,
        size,
        high,
    }
}

/// The largest size at which a value fits its meter.
fn value_pt(form: i32, l: &Layout, text: &str) -> f64 {
    let wide = width_of(text, 1.0, true);
    let fits = match form {
        BAR => ((l.size - 4.0) / wide).min((l.high - 10.0) / 1.7),
        // A box of two half widths and 1.2 or 2 half heights within the hole.
        RING => l.size * 0.66 / (wide / 2.0).hypot(0.6),
        _ => l.size * 0.64 / (wide / 2.0).hypot(1.2),
    };
    fits.clamp(9.0, 40.0)
}

/// The choice says "Red below" and "Green from", and a loss is grey in one theme and orange in another.
const RED: u32 = 0xC23B2E;
const AMBER: u32 = 0xE39B0B;
const GREEN: u32 = 0x0E9C8A;

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let style = colors.style;
    let ground = colors.ground;
    let ink = readable_on(style.ink, ground);
    let soft = readable_on(style.soft, ground);
    let form = f.choice("form", GAUGE);
    // One step alone would be either empty or full: it is drawn without steps.
    let steps = match f.choice("steps", 10) {
        0 | 1 => 0,
        n => n as usize,
    };
    let parts = f.parts();
    let n = parts.len();
    if n == 0 {
        return Vec::new();
    }
    let mut l = layout(f, area, form, 1, ink, soft);
    if n > 3 {
        let two = layout(f, area, form, 2, ink, soft);
        if two.size > l.size * 1.08 {
            l = two;
        }
    }
    let values = read(f);
    let shown: Vec<String> = parts
        .iter()
        .zip(&values)
        .map(|(&row, v)| match v {
            Some(_) => f.cell(row, 1).split('\n').next().unwrap_or("").to_string(),
            None => "–".into(),
        })
        .collect();
    // All values have one size, so the longest decides.
    let size_pt = shown
        .iter()
        .map(|text| value_pt(form, &l, text))
        .fold(f64::MAX, f64::min);
    let rows = n.div_ceil(l.across);
    let block = l.high + UNDER + l.label_high;
    let top = area.y + (area.height - rows as f64 * l.cell.1 - (rows - 1) as f64 * l.gap.1) / 2.0;

    let hue = hues(style, ground)[0];
    let track = mix(ground, ink, 11);
    let fill_of = |value: f64| {
        if f.choice("colors", 0) == 0 {
            hue
        } else if value < limit(f, 0) {
            readable_on(RED, ground)
        } else if value < limit(f, 1) {
            AMBER
        } else {
            readable_on(GREEN, ground)
        }
    };

    let mut shapes = Vec::new();
    let mut texts = Vec::new();
    for (i, &row) in parts.iter().enumerate() {
        let (line, place) = (i / l.across, i % l.across);
        let here = l.across.min(n - line * l.across) as f64;
        let left = area.x + (area.width - here * l.cell.0 - (here - 1.0) * l.gap.0) / 2.0;
        let x = left + place as f64 * (l.cell.0 + l.gap.0) + l.cell.0 / 2.0;
        let y = top + line as f64 * (l.cell.1 + l.gap.1) + (l.cell.1 - block) / 2.0;
        let value = values[i];
        let fill = fill_of(value.unwrap_or(0.0));
        let share = value.unwrap_or(0.0) / 100.0;

        // The pieces of the band, each from one share of it to another.
        // Each with whether it is still open.
        let pieces: Vec<(String, f64, f64, bool)> = if steps > 0 {
            let filled = (share * steps as f64).round() as usize;
            let each = 1.0 / steps as f64;
            (0..steps)
                .map(|step| {
                    let from = each * step as f64;
                    (
                        format!("Part {} step {}", i + 1, step + 1),
                        from,
                        from + each,
                        step >= filled,
                    )
                })
                .collect()
        } else {
            [("fill", 0.0, share, false), ("rest", share, 1.0, true)]
                .into_iter()
                .filter(|p| p.2 - p.1 > 0.001)
                .map(|(name, from, to, is_open)| {
                    (format!("Part {} {name}", i + 1), from, to, is_open)
                })
                .collect()
        };
        for (name, from, to, is_open) in pieces {
            let gap = step_gap(form, &l, steps);
            let outline = band(form, &l, (x, y), from, to, gap);
            let spot = Spot {
                joint: Some(gap),
                ..filled(name, Some(row), outline, if is_open { track } else { fill })
            };
            shapes.push(if is_open {
                Spot {
                    own: ink,
                    state: State::Empty,
                    ..spot
                }
            } else {
                spot
            });
        }

        let high = size_pt * 1.2;
        let wide = width_of(&shown[i], size_pt, true) + 4.0;
        let top_of_value = match form {
            RING => y + l.size - high / 2.0,
            BAR => y + l.high - bar_high(&l) - 3.0 - high,
            _ => y + l.size - high,
        };
        let room = Frame {
            x: x - wide / 2.0,
            y: top_of_value,
            width: wide,
            height: high,
        };
        let number = Paragraph {
            text: shown[i].clone(),
            size_pt,
            rgb: ink,
            is_strong: true,
            source: value.map(|_| Source::Cell(row, 1)),
        };
        texts.push(label(
            format!("Part {} value", i + 1),
            Some(row),
            room,
            Side::Middle,
            0.0,
            vec![number],
        ));
        let paragraphs = std::mem::take(&mut l.labels[i]);
        if !paragraphs.is_empty() {
            let width = even(&paragraphs, l.cell.0);
            let room = Frame {
                x: x - width / 2.0,
                y: y + l.high + UNDER,
                width,
                height: l.label_high,
            };
            let mut spot = label(
                format!("Part {} name", i + 1),
                Some(row),
                room,
                Side::Middle,
                0.0,
                paragraphs,
            );
            if let Some(text) = &mut spot.text {
                text.stand = Stand::Top;
            }
            texts.push(spot);
        }
    }
    shapes.extend(texts);
    shapes
}

fn bar_high(l: &Layout) -> f64 {
    (l.high * 0.28).clamp(9.0, 20.0)
}

/// Between two steps of a band.
fn step_gap(form: i32, l: &Layout, steps: usize) -> f64 {
    match form {
        _ if steps <= 1 => 0.0,
        BAR => 2.0,
        _ => (l.size / 50.0).clamp(1.0, 2.5),
    }
}

/// A piece of the band of the meter whose middle is at `x` and whose top is at `y`.
fn band(form: i32, l: &Layout, (x, y): (f64, f64), from: f64, to: f64, gap: f64) -> Outline {
    if form == BAR {
        let (left, width) = (x - l.size / 2.0, l.size + gap);
        let (a, b) = (left + width * from, left + width * to - gap);
        let (top, bottom) = (y + l.high - bar_high(l), y + l.high);
        return closed(&[(a, top), (b, top), (b, bottom), (a, bottom)]);
    }
    let r = l.size;
    // A gauge runs from 9 o'clock over 12 to 3 o'clock, a ring once around from 12.
    let (start, span, inner) = if form == RING {
        (0.0, 360.0, 0.74)
    } else {
        (270.0, 180.0, 0.68)
    };
    ring_piece(
        (x, y + r),
        r * inner,
        r,
        start + span * from,
        start + span * to,
        gap,
        Cut::Radius,
        Cut::Radius,
    )
}
