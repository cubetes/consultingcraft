//! The board: an objective on top, and below it one column for each priority, with its head, text and measures.

use super::common::{deep, paragraphs, pick, words, Paint};
use super::draw::{closed, height_of, label, longest_word, on, width_of};
use super::{
    Choice, Colors, Control, Family, Figure, Frame, Hooks, Kind, Line, Outline, Paragraph, Role,
    Row, Side, Source, Spot, Stand, State, Text, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static BOARD: Kind = Kind {
    name: "Board",
    columns: &["Name", "Text", "Measures"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 8),
    words: &["objective", "base", "label1", "label2", "label3", "label4"],
    start,
    choices,
    plan,
    hooks: Hooks { choose, ..USUAL },
};

const OBJECTIVE: i32 = 1;
const ROOF: i32 = 2;

fn start() -> Figure {
    let rows = [
        (
            "Customers",
            "Win and keep the accounts that matter most",
            "Share of wallet\nCustomer score",
        ),
        (
            "Offer",
            "Fewer products, each one clearly better",
            "Sales from new products\nGross margin",
        ),
        (
            "Operations",
            "One way of working across all sites",
            "Orders on time\nCost per order",
        ),
        (
            "People",
            "Build the skills that the plan needs",
            "Key roles filled\nStaff turnover",
        ),
    ];
    let words = [
        (
            "objective",
            "Grow sales by a third by 2028 and keep our margin",
        ),
        ("base", "One set of numbers, one team, one way to decide"),
        ("label1", "Objective"),
        ("label2", "Priorities"),
        ("label3", "What we do"),
        ("label4", "How we measure it"),
    ];
    Figure {
        family: Family::Board,
        rows: rows
            .iter()
            .map(|&(name, text, measures)| Row {
                cells: vec![name.into(), text.into(), measures.into()],
                ..Row::default()
            })
            .collect(),
        choices: BTreeMap::new(),
        words: words
            .iter()
            .map(|&(id, text)| (id.to_string(), text.to_string()))
            .collect(),
    }
}

/// The choices as they stand, with what is usual filled in.
struct Picked {
    /// Heads, texts, measures: how many of them show.
    rows: usize,
    arrows: bool,
    numbers: bool,
    top: i32,
    base: bool,
    labels: bool,
}

fn picked(f: &Figure) -> Picked {
    Picked {
        rows: f.choice("rows", 2).clamp(0, 2) as usize + 1,
        arrows: f.choice("heads", 0) == 1,
        numbers: f.choice("numbers", 0) == 1,
        top: f.choice("top", OBJECTIVE),
        base: f.choice("base", 0) == 1,
        labels: f.choice("labels", 1) == 1,
    }
}

/// The ids of the row names that show, with their place: the objective, the heads, the texts, the measures.
fn row_names(p: &Picked) -> impl Iterator<Item = &'static str> {
    let shown = [p.top != 0, true, p.rows > 1, p.rows > 2];
    ["label1", "label2", "label3", "label4"]
        .into_iter()
        .zip(shown)
        .filter(|(_, shown)| *shown)
        .map(|(id, _)| id)
}

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let p = picked(f);
    let words = |id, label| words(f, id, label);
    let mut out = vec![
        Choice {
            id: "columns",
            label: "Columns".into(),
            control: Control::Slide {
                least: 2,
                most: 8,
                step: 1,
                unit: "",
                value: f.parts().len() as i32,
            },
        },
        pick("rows", "Rows", &["1", "2", "3"], p.rows as i32 - 1),
        pick("heads", "Heads", &["Blocks", "Arrows"], i32::from(p.arrows)),
        pick("numbers", "Numbers", &["Off", "On"], i32::from(p.numbers)),
        pick("top", "On top", &["None", "Objective", "Roof"], p.top),
    ];
    if p.top != 0 {
        out.push(words("objective", "Objective"));
    }
    out.push(pick("base", "Base", &["Off", "On"], i32::from(p.base)));
    if p.base {
        out.push(words("base", "Words of the base"));
    }
    out.push(pick(
        "labels",
        "Row names",
        &["Off", "On"],
        i32::from(p.labels),
    ));
    if p.labels {
        let fields = [
            "First row name",
            "Second row name",
            "Third row name",
            "Fourth row name",
        ];
        for id in row_names(&p) {
            let at = id.as_bytes()[5] - b'1';
            out.push(words(id, fields[usize::from(at)]));
        }
    }
    out
}

/// The number of columns is the number of parts: more adds empty ones at the end, fewer takes the last ones away.
fn choose(f: &mut Figure, id: &str, value: i32) -> Option<Result<(), String>> {
    (id == "columns").then(|| {
        if !(2..=8).contains(&value) {
            return Err("That cannot be chosen.".into());
        }
        let wanted = value as usize;
        while f.parts().len() < wanted {
            let row = f.row(0, f.new_name());
            f.rows.push(row);
        }
        f.rows.truncate(wanted);
        Ok(())
    })
}

/// Sizes of the objective, of the heads, of the texts and of the measures, from the usual to the smallest.
const SIZES: [[f64; 4]; 6] = [
    [18.0, 16.0, 13.0, 12.0],
    [16.0, 14.0, 12.0, 11.0],
    [14.0, 13.0, 11.0, 10.0],
    [13.0, 12.0, 10.0, 9.0],
    [11.0, 10.0, 9.0, 9.0],
    [9.0, 9.0, 9.0, 9.0],
];

/// What of the board is shown, and how large.
#[derive(Clone, Copy)]
struct Fit {
    size: [f64; 4],
    /// An empty line between two measures.
    is_airy: bool,
    measures: usize,
    with_texts: bool,
    with_names: bool,
}

/// The places of a board for one `Fit`.
struct Layout {
    names_width: f64,
    left: f64,
    column: f64,
    gap: f64,
    between: f64,
    pad: f64,
    tip: f64,
    /// Height of the objective, of the rows that show and of the base; 0 for what is not there.
    top: f64,
    rows: [f64; 3],
    base: f64,
    /// Every word fits its width.
    words_fit: bool,
}

impl Layout {
    fn total(&self) -> f64 {
        let parts = [
            self.top,
            self.rows[0],
            self.rows[1],
            self.rows[2],
            self.base,
        ];
        let there = parts.iter().filter(|&&h| h > 0.0).count();
        parts.iter().sum::<f64>() + self.between * (there.max(1) - 1) as f64
    }
}

fn paragraph(text: &str, size_pt: f64, rgb: u32, is_strong: bool, source: Source) -> Paragraph {
    Paragraph {
        text: text.into(),
        size_pt,
        rgb,
        is_strong,
        source: Some(source),
    }
}

fn head(f: &Figure, p: &Picked, n: usize, row: usize, size: f64, rgb: u32) -> Vec<Paragraph> {
    let mut out = paragraphs(f, row, 0, size, rgb);
    if p.numbers {
        let mut number = paragraph(&(n + 1).to_string(), size, rgb, true, Source::Cell(row, 0));
        number.source = None;
        out.insert(0, number);
    }
    out
}

/// Measures stand apart by an empty line: a bullet would be taken for part of the text when it is read back.
fn measures(f: &Figure, row: usize, fit: Fit, rgb: u32) -> Vec<Paragraph> {
    let mut out: Vec<Paragraph> = Vec::new();
    for phrase in paragraphs(f, row, 2, fit.size[3], rgb)
        .into_iter()
        .take(fit.measures)
    {
        if fit.is_airy && !out.is_empty() {
            out.push(Paragraph {
                text: String::new(),
                source: None,
                ..phrase.clone()
            });
        }
        out.push(phrase);
    }
    out
}

/// A text of the board as one paragraph for every line of its words.
fn said(f: &Figure, id: &str, size: f64, rgb: u32) -> Vec<Paragraph> {
    f.words(id)
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| paragraph(line, size, rgb, true, Source::Words(id.into())))
        .collect()
}

fn layout(f: &Figure, p: &Picked, area: Frame, fit: Fit) -> Layout {
    let parts = f.parts();
    let n = parts.len().max(1);
    let [objective_pt, head_pt, text_pt, measure_pt] = fit.size;
    let label_pt = text_pt;
    let gap = (area.width / 90.0).clamp(4.0, 10.0);
    let between = (area.height / 60.0).clamp(4.0, 8.0);
    let names: Vec<Vec<Paragraph>> = row_names(p)
        .map(|id| said(f, id, label_pt, 0))
        .filter(|_| p.labels && fit.with_names)
        .collect();
    let widest = names
        .iter()
        .flatten()
        .map(|l| width_of(&l.text, l.size_pt, true))
        .fold(0.0, f64::max);
    let longest = names.iter().map(|l| longest_word(l)).fold(0.0, f64::max);
    let names_width = if widest > 0.0 {
        (widest.min(area.width * 0.15).max(longest) + 2.0).min(area.width * 0.2)
    } else {
        0.0
    };
    let left = area.x
        + if names_width > 0.0 {
            names_width + gap
        } else {
            0.0
        };
    let inset = if p.top == ROOF { gap } else { 0.0 };
    let width = area.x + area.width - left;
    let column = (width - 2.0 * inset - gap * (n - 1) as f64) / n as f64;
    let pad = (column * 0.06).clamp(3.0, 9.0);
    let tip = if p.arrows {
        (column * 0.14).min(14.0)
    } else {
        0.0
    };
    let head_width = column - 2.0 * (pad.min(5.0) + tip);
    let text_width = column - 2.0 * pad;
    let mut words_fit = longest <= names_width + 0.01;
    let mut need = [0.0_f64; 3];
    for (i, &row) in parts.iter().enumerate() {
        let cells = [
            (head(f, p, i, row, head_pt, 0), head_width),
            (
                paragraphs(f, row, 1, text_pt, 0)
                    .into_iter()
                    .filter(|_| fit.with_texts)
                    .collect(),
                text_width,
            ),
            (measures(f, row, fit, 0), text_width),
        ];
        for (need, (paragraphs, width)) in need.iter_mut().zip(cells).take(p.rows) {
            words_fit &= longest_word(&paragraphs) <= width;
            *need = need.max(height_of(&paragraphs, width));
        }
    }
    // A row nobody filled in keeps its room.
    let least = [head_pt * 2.4, text_pt * 3.6, measure_pt * 3.6];
    let mut rows = [0.0; 3];
    for (i, row) in rows.iter_mut().enumerate().take(p.rows) {
        *row = (need[i] + 2.0 * pad).max(least[i].min(area.height * 0.14));
    }
    // The row names stand in their rows and must fit them.
    for (id, words) in row_names(p).zip(&names) {
        let at = usize::from(id.as_bytes()[5] - b'1');
        if at > 0 {
            rows[at - 1] = rows[at - 1].max(height_of(words, names_width) + pad);
        }
    }
    let said_height = |id, width: f64| height_of(&said(f, id, objective_pt, 0), width);
    let top = match p.top {
        0 => 0.0,
        ROOF => (said_height("objective", width * 0.68) / 0.6 + 4.0).max(objective_pt * 3.6),
        _ => (said_height("objective", width - 2.0 * pad) + 2.0 * pad).max(objective_pt * 2.2),
    };
    let top = match (p.top != 0, names.first()) {
        (true, Some(name)) => top.max(height_of(name, names_width) + pad),
        _ => top,
    };
    let base = if p.base {
        let words = said(f, "base", text_pt, 0);
        (height_of(&words, width - 2.0 * pad) + 2.0 * pad).max(text_pt * 2.4)
    } else {
        0.0
    };
    Layout {
        names_width,
        left,
        column,
        gap,
        between,
        pad,
        tip,
        top,
        rows,
        base,
        words_fit,
    }
}

/// The largest sizes at which all fits; when nothing does, the measures give way first, then the texts.
fn fitted(f: &Figure, p: &Picked, area: Frame) -> (Fit, Layout) {
    let most = f
        .parts()
        .iter()
        .map(|&row| paragraphs(f, row, 2, 9.0, 0).len())
        .max()
        .unwrap_or(0);
    let fit = |size, with_names| Fit {
        size,
        is_airy: true,
        measures: most,
        with_texts: true,
        with_names,
    };
    let smallest = SIZES[SIZES.len() - 1];
    let mut tries: Vec<Fit> = SIZES.iter().map(|&s| fit(s, true)).collect();
    // Narrow columns go without the row names before anything of theirs is left out.
    tries.extend(SIZES.iter().map(|&s| fit(s, false)));
    let mut last = Fit {
        is_airy: false,
        ..fit(smallest, false)
    };
    tries.push(last);
    for measures in (0..most).rev() {
        last.measures = measures;
        tries.push(last);
    }
    last.with_texts = false;
    tries.push(last);
    for t in &tries {
        let l = layout(f, p, area, *t);
        if l.words_fit && l.total() <= area.height {
            return (*t, l);
        }
    }
    // A word too long for its column is broken: the height decides alone.
    for t in &tries {
        let l = layout(f, p, area, *t);
        if l.total() <= area.height {
            return (*t, l);
        }
    }
    let mut l = layout(f, p, area, last);
    // lean: texts too long even so are squeezed and run over their boxes; a slide with that much text needs two boards.
    let gaps = l.total() - l.top - l.base - l.rows.iter().sum::<f64>();
    let share = (area.height - gaps) / (l.total() - gaps);
    l.top *= share;
    l.base *= share;
    l.rows = l.rows.map(|h| h * share);
    (last, l)
}

/// Gives the rows of a board that is lower than its area more room, up to what still looks like a board.
fn grow(l: &mut Layout, p: &Picked, area: Frame) {
    let mut free = area.height - l.total();
    let mut give = |height: &mut f64, up_to: f64| {
        let more = (up_to - *height).clamp(0.0, free.max(0.0));
        if *height > 0.0 {
            *height += more;
            free -= more;
        }
    };
    give(&mut l.top, if p.top == ROOF { 76.0 } else { 46.0 });
    let head_most = if p.rows == 1 { 64.0 } else { 48.0 };
    give(&mut l.rows[0], head_most);
    give(&mut l.base, 32.0);
    let below = (p.rows - 1).max(1) as f64;
    let each = (area.height - l.total()).max(0.0) / below;
    let most = [l.rows[1] + each.min(22.0), l.rows[2] + each.min(22.0)];
    give(&mut l.rows[1], most[0]);
    give(&mut l.rows[2], most[1]);
}

fn boxed(
    name: String,
    row: Option<usize>,
    frame: Frame,
    fill: u32,
    paragraphs: Vec<Paragraph>,
    pad: f64,
    side: Side,
    stand: Stand,
) -> Spot {
    // PowerPoint keeps a text inside its shape; a text too high for it takes the whole height.
    let pad_y =
        ((frame.height - height_of(&paragraphs, frame.width - 2.0 * pad)) / 2.0).clamp(0.0, pad);
    let room = Frame {
        x: frame.x + pad,
        y: frame.y + pad_y,
        width: frame.width - 2.0 * pad,
        height: frame.height - 2.0 * pad_y,
    };
    Spot {
        name,
        row,
        role: Role::Body,
        own: fill,
        state: State::Usual,
        outline: Outline::Rounded { frame, radius: 0.0 },
        fill: Some(fill),
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: (!paragraphs.is_empty()).then_some(Text {
            paragraphs,
            room,
            side,
            stand,
        }),
    }
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let p = picked(f);
    let style = colors.style;
    let ground = colors.ground;
    let paint = Paint::new(colors);
    let deep = deep(colors);
    let tint = mix(deep, ground, if paint.is_light { 90 } else { 80 });
    let band = mix(deep, ground, if paint.is_light { 80 } else { 64 });
    let ink = style.ink;
    let (fit, mut l) = fitted(f, &p, area);
    grow(&mut l, &p, area);
    let [objective_pt, head_pt, text_pt, measure_pt] = fit.size;
    let right = area.x + area.width;
    let width = right - l.left;
    let inset = if p.top == ROOF { l.gap } else { 0.0 };
    let mut y = area.y + ((area.height - l.total()) / 2.0).max(0.0);
    let mut out = Vec::new();
    let mut names = row_names(&p)
        .map(|id| (id, said(f, id, text_pt, ink)))
        .filter(|_| l.names_width > 0.0);
    let mut name_row = |y: f64, height: f64, stand: Stand, out: &mut Vec<Spot>| {
        let Some((id, paragraphs)) = names.next() else {
            return;
        };
        if paragraphs.is_empty() {
            return;
        }
        let number = &id[5..];
        let pad = if stand == Stand::Top {
            l.pad
                .min((height - height_of(&paragraphs, l.names_width)).max(0.0))
        } else {
            0.0
        };
        let room = Frame {
            x: area.x,
            y: y + pad,
            width: l.names_width,
            height: height - pad,
        };
        let mut spot = label(
            format!("Row name {number}"),
            None,
            room,
            Side::Left,
            0.0,
            paragraphs,
        );
        if let Some(text) = &mut spot.text {
            text.stand = stand;
        }
        out.push(spot);
    };
    if p.top != 0 {
        name_row(y, l.top, Stand::Middle, &mut out);
        // A light band, so that the heads below stay the strong row.
        let words = said(f, "objective", objective_pt, readable_on(ink, band));
        let frame = Frame {
            x: l.left,
            y,
            width,
            height: l.top,
        };
        if p.top == ROOF {
            let rise = l.top * 0.55;
            let (middle, bottom) = (l.left + width / 2.0, y + l.top);
            out.push(Spot {
                name: "Objective".into(),
                row: None,
                role: Role::Body,
                own: deep,
                state: State::Usual,
                outline: closed(&[
                    (l.left, y + rise),
                    (middle, y),
                    (right, y + rise),
                    (right, bottom),
                    (l.left, bottom),
                ]),
                fill: Some(band),
                line: None,
                turn: 0.0,
                joint: None,
                gradient: None,
                text: None,
            });
            if !words.is_empty() {
                // Within the gable: at this height it is as wide as 7 tenths of the eaves.
                let room = Frame {
                    x: middle - width * 0.34,
                    y: y + rise * 0.7,
                    width: width * 0.68,
                    height: l.top - rise * 0.7 - 1.0,
                };
                out.push(label(
                    "Objective words".into(),
                    None,
                    room,
                    Side::Middle,
                    0.0,
                    words,
                ));
            }
        } else {
            let spot = boxed(
                "Objective".into(),
                None,
                frame,
                band,
                words,
                l.pad,
                Side::Middle,
                Stand::Middle,
            );
            out.push(Spot { own: deep, ..spot });
        }
        y += l.top + l.between;
    }
    let parts = f.parts();
    let x_of = |i: usize| l.left + inset + i as f64 * (l.column + l.gap);
    name_row(y, l.rows[0], Stand::Middle, &mut out);
    let text_on = on(deep);
    for (i, &row) in parts.iter().enumerate() {
        let number = i + 1;
        let (x, height) = (x_of(i), l.rows[0]);
        let words = head(f, &p, i, row, head_pt, text_on);
        let frame = Frame {
            x,
            y,
            width: l.column,
            height,
        };
        let pad = l.pad.min(5.0);
        if !p.arrows {
            let spot = boxed(
                format!("Part {number} name"),
                Some(row),
                frame,
                deep,
                words,
                pad,
                Side::Middle,
                Stand::Middle,
            );
            out.push(Spot {
                role: Role::Heading,
                ..spot
            });
            continue;
        }
        // The point of one step reaches into the notch of the next, with the gap between the columns all along.
        let is_last = i + 1 == parts.len();
        let end = x + l.column + if is_last { 0.0 } else { l.tip };
        let middle = y + height / 2.0;
        let mut points = vec![
            (x, y),
            (end - l.tip, y),
            (end, middle),
            (end - l.tip, y + height),
            (x, y + height),
        ];
        if i > 0 {
            points.push((x + l.tip, middle));
        }
        out.push(Spot {
            name: format!("Part {number}"),
            row: Some(row),
            role: Role::Heading,
            own: deep,
            state: State::Usual,
            outline: closed(&points),
            fill: Some(deep),
            line: None,
            turn: 0.0,
            joint: None,
            gradient: None,
            text: None,
        });
        if !words.is_empty() {
            let room = Frame {
                x: x + l.tip + pad,
                width: l.column - 2.0 * (l.tip + pad),
                ..frame
            };
            out.push(label(
                format!("Part {number} name"),
                Some(row),
                room,
                Side::Middle,
                0.0,
                words,
            ));
        }
    }
    y += l.rows[0] + l.between;
    for (at, fill, what) in [(1, tint, "text"), (2, style.card, "measures")] {
        if at >= p.rows {
            break;
        }
        let height = l.rows[at];
        name_row(y, height, Stand::Top, &mut out);
        for (i, &row) in parts.iter().enumerate() {
            let words = if at == 1 {
                paragraphs(f, row, 1, text_pt, readable_on(ink, tint))
                    .into_iter()
                    .filter(|_| fit.with_texts)
                    .collect()
            } else {
                measures(
                    f,
                    row,
                    Fit {
                        size: [0.0, 0.0, 0.0, measure_pt],
                        ..fit
                    },
                    ink,
                )
            };
            let frame = Frame {
                x: x_of(i),
                y,
                width: l.column,
                height,
            };
            let mut spot = boxed(
                format!("Part {} {what}", i + 1),
                Some(row),
                frame,
                fill,
                words,
                l.pad,
                Side::Left,
                Stand::Top,
            );
            if at == 1 {
                spot.own = deep;
            } else {
                spot.role = Role::Measure;
            }
            if at == 2 {
                spot.line = Some(Line {
                    rgb: style.axis,
                    weight_pt: 0.75,
                    is_dashed: false,
                    ends: Default::default(),
                    clear: 0.0,
                });
            }
            out.push(spot);
        }
        y += height + l.between;
    }
    if p.base {
        let frame = Frame {
            x: l.left,
            y,
            width,
            height: l.base,
        };
        let spot = boxed(
            "Base".into(),
            None,
            frame,
            band,
            said(f, "base", text_pt, readable_on(ink, band)),
            l.pad,
            Side::Middle,
            Stand::Middle,
        );
        out.push(Spot { own: deep, ..spot });
    }
    out
}
