//! The hub, parts around a middle that are joined to it, and the honeycomb, hexagons that touch.

use super::common::{
    filled, icon_color, icon_menu, mark_part, one_part, paragraphs, pick, pictured, Paint,
};
use super::draw::{
    arc, closed, columns, height_of, hues, label, line_to, longest_word, on, open, polar, width_of,
    wrap, Entry, TO_TEXT,
};
use super::icons::{self, icon};
use super::{
    Choice, Colors, Control, End, Family, Figure, Frame, Kind, Line, Outline, Paragraph, Point,
    Role, Row, Side, Source, Spot, Stand, State, Text, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static HUB: Kind = Kind {
    name: "Hub",
    columns: &["Name", "Text", "Size"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 12),
    words: &["middle"],
    start: hub_start,
    choices: hub_choices,
    plan: hub_plan,
    hooks: USUAL,
};

pub(super) static CLUSTER: Kind = Kind {
    name: "Honeycomb",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 1,
    parts: (2, 14),
    words: &[],
    start: cluster_start,
    choices: cluster_choices,
    plan: cluster_plan,
    hooks: USUAL,
};

/// The values of the choice "texts".
const INSIDE: i32 = 0;
const BESIDE: i32 = 1;
const BOTH: i32 = 2;

/// Of the choice "shape" of a hub.
const HEXAGONS: i32 = 1;
const ARROWS: i32 = 2;

fn row(level: u8, cells: &[&str]) -> Row {
    Row {
        level,
        cells: cells.iter().map(|&c| c.to_string()).collect(),
        ..Row::default()
    }
}

fn hub_start() -> Figure {
    let parts = [
        ("Market", "Where demand grows"),
        ("Offer", "What we sell, and why"),
        ("Channels", "How clients reach us"),
        ("People", "Skills we build first"),
        ("Systems", "One source of data"),
        ("Partners", "Who delivers with us"),
    ];
    Figure {
        family: Family::Hub,
        rows: parts
            .iter()
            .map(|&(name, text)| row(0, &[name, text, ""]))
            .collect(),
        choices: BTreeMap::new(),
        words: BTreeMap::from([("middle".into(), "Growth plan".into())]),
    }
}

fn cluster_start() -> Figure {
    let rows = vec![
        row(1, &["Front office", ""]),
        row(0, &["Sales", "Fewer, larger accounts"]),
        row(0, &["Service", "Answers in a day"]),
        row(0, &["Brand", "One clear promise"]),
        row(0, &["Online", "Open all hours"]),
        row(1, &["Back office", ""]),
        row(0, &["Finance", "Cash seen weekly"]),
        row(0, &["People", "A path for all"]),
        row(0, &["Data", "One source only"]),
    ];
    Figure {
        family: Family::Cluster,
        rows,
        choices: BTreeMap::new(),
        words: BTreeMap::new(),
    }
}

const TEXTS: [&str; 3] = ["Inside", "Beside", "Both"];

fn hub_choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let (icons_on, middle) = (f.choice("icons", 0), f.choice("middle", 0));
    let mut out = vec![
        pick(
            "shape",
            "Parts",
            &["Circles", "Hexagons", "Arrows"],
            f.choice("shape", 0),
        ),
        pick(
            "size",
            "Sizes",
            &["All the same", "By number"],
            f.choice("size", 0),
        ),
        pick("texts", "Texts", &TEXTS, f.choice("texts", BOTH)),
        pick("icons", "Icons", &["Off", "On"], icons_on),
    ];
    if icons_on == 1 || middle == 1 {
        out.push(icon_color(f, colors));
    }
    out.push(pick("middle", "Middle", &["Text", "Icon"], middle));
    if middle == 1 {
        out.push(icon_menu(f));
    } else {
        out.push(Choice {
            id: "middle",
            label: "Text in the middle".into(),
            control: Control::Words {
                value: f.words("middle").to_string(),
            },
        });
    }
    out.push(one_part(f, "highlight", "Highlight"));
    out
}

fn cluster_choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let icons_on = f.choice("icons", 0);
    let mut out = vec![
        pick("texts", "Texts", &TEXTS, f.choice("texts", INSIDE)),
        pick("icons", "Icons", &["Off", "On"], icons_on),
    ];
    if icons_on == 1 {
        out.push(icon_color(f, colors));
    }
    out.push(one_part(f, "highlight", "Highlight"));
    out
}

/// A number as people type it: "1,200", "12,5", "€ 3.5m".
pub(super) fn number(text: &str) -> Option<f64> {
    let from = text.find(|c: char| c.is_ascii_digit())?;
    let run: String = text[from..]
        .chars()
        .take_while(|&c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\''))
        .filter(|&c| !matches!(c, ' ' | '\''))
        .collect();
    let run = run.trim_end_matches(['.', ',']);
    let last = run.rfind(['.', ',']);
    let is_decimal = last.is_some_and(|at| {
        let mark = run[at..].chars().next();
        let is_alone = run.matches(mark.unwrap_or('.')).count() == 1;
        let has_other = run.contains(if mark == Some('.') { ',' } else { '.' });
        // A single mark in front of exactly three digits counts thousands.
        is_alone && (has_other || run.len() - at != 4)
    });
    let digits: String = run
        .char_indices()
        .filter_map(|(i, c)| match c {
            '0'..='9' => Some(c),
            _ => (is_decimal && Some(i) == last).then_some('.'),
        })
        .collect();
    digits.parse().ok()
}

/// The row of the part that is highlighted.
fn chosen(f: &Figure, parts: &[usize]) -> Option<usize> {
    let number = usize::try_from(f.choice("highlight", 0) - 1).ok()?;
    parts.get(number).copied()
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Circle,
    /// With level top and bottom.
    Hexagon,
    /// With a corner up and one down, as in a comb.
    Comb,
    /// A circle with a point, towards this angle.
    Pointer(f64),
}

/// The shape of one part. `r` is the radius of the circle, or of the corners of a hexagon.
#[derive(Clone, Copy)]
struct Cell {
    at: Point,
    r: f64,
    shape: Shape,
}

/// How far the point of an arrow reaches, in radii.
const TIP: f64 = 1.45;

impl Cell {
    fn outline(&self) -> Outline {
        let Cell { at, r, shape } = *self;
        match shape {
            Shape::Circle => Outline::Oval(Frame {
                x: at.0 - r,
                y: at.1 - r,
                width: 2.0 * r,
                height: 2.0 * r,
            }),
            Shape::Hexagon | Shape::Comb => {
                let first = if shape == Shape::Comb { 0.0 } else { 30.0 };
                let corners: Vec<Point> = (0..6)
                    .map(|i| polar(at, r, first + 60.0 * f64::from(i)))
                    .collect();
                closed(&corners)
            }
            Shape::Pointer(way) => {
                let half = (1.0 / TIP).acos().to_degrees();
                let (from, to) = (way + half, way + 360.0 - half);
                let mut steps = vec![line_to(polar(at, r, from))];
                steps.extend(arc(at, r, from, to));
                steps.push(line_to(polar(at, TIP * r, way)));
                Outline::Path {
                    steps,
                    is_closed: true,
                }
            }
        }
    }

    /// From the middle to the edge, at an angle. Not along the point of an arrow.
    fn reach(&self, angle: f64) -> f64 {
        let first = match self.shape {
            Shape::Hexagon => 0.0,
            Shape::Comb => 30.0,
            _ => return self.r,
        };
        let off = (angle - first + 30.0).rem_euclid(60.0) - 30.0;
        self.r * 30f64.to_radians().cos() / off.to_radians().cos()
    }

    /// Whether an upright box around the middle stays inside, with a little air.
    fn holds(&self, width: f64, height: f64) -> bool {
        let r = self.r - (self.r * 0.08).clamp(1.5, 5.0);
        let (x, y) = (width / 2.0, height / 2.0);
        let (flat, slant) = (r * 0.866, 3f64.sqrt());
        match self.shape {
            Shape::Hexagon => y <= flat && x + y / slant <= r,
            Shape::Comb => x <= flat && y + x / slant <= r,
            _ => x.hypot(y) <= r,
        }
    }

    /// The widest box, at least `least` wide and as high as `high` says for its width.
    fn room(&self, least: f64, high: impl Fn(f64) -> f64) -> Option<(f64, f64)> {
        let mut width = 2.0 * self.r;
        while width >= least {
            let height = high(width);
            if self.holds(width, height) {
                return Some((width, height));
            }
            width -= 2.0;
        }
        None
    }

    fn around(&self, width: f64, height: f64) -> Frame {
        Frame {
            x: self.at.0 - width / 2.0,
            y: self.at.1 - height / 2.0 - 1.0,
            width,
            height: height + 2.0,
        }
    }
}

/// Between an icon and the name under it.
const BELOW_ICON: f64 = 2.0;

/// What stands in one part: an icon, a text, or both.
#[derive(Default)]
struct Content {
    /// Its middle and half its size.
    icon: Option<(Point, f64)>,
    text: Option<(Vec<Paragraph>, Frame)>,
}

/// The parts of a figure and what goes into them.
struct Filling<'a> {
    f: &'a Figure,
    parts: &'a [usize],
    cells: &'a [Cell],
    fills: &'a [u32],
    pictured: Vec<Option<usize>>,
}

impl Filling<'_> {
    fn paragraphs(&self, i: usize, size: f64, with_text: bool, as_number: bool) -> Vec<Paragraph> {
        let row = self.parts[i];
        let rgb = on(self.fills[i]);
        let mut out = if as_number {
            Vec::new()
        } else {
            paragraphs(self.f, row, 0, size, rgb)
        };
        if out.is_empty() {
            out.push(Paragraph {
                text: (i + 1).to_string(),
                size_pt: size,
                rgb,
                is_strong: true,
                source: None,
            });
        }
        if with_text && !as_number {
            let small = (size - 2.0).max(9.0);
            out.extend(paragraphs(self.f, row, 1, small, rgb));
        }
        out
    }

    fn text_only(&self, i: usize, size: f64, with_text: bool, as_number: bool) -> Option<Content> {
        let paragraphs = self.paragraphs(i, size, with_text, as_number);
        let cell = self.cells[i];
        let (width, height) = cell.room(longest_word(&paragraphs) + 1.0, |width| {
            let lines: usize = paragraphs
                .iter()
                .map(|p| wrap(&p.text, p.size_pt, p.is_strong, width).len())
                .sum();
            // A thin column of words reads worse than a text beside.
            let name = paragraphs
                .first()
                .map_or(0, |p| wrap(&p.text, p.size_pt, p.is_strong, width).len());
            if name > 3 || (with_text && lines > 5) {
                f64::INFINITY
            } else {
                height_of(&paragraphs, width)
            }
        })?;
        Some(Content {
            icon: None,
            text: Some((paragraphs, cell.around(width, height))),
        })
    }

    /// An icon with the name under it.
    fn stack(&self, i: usize, icon: f64, size: f64, with_text: bool) -> Option<Content> {
        let paragraphs = self.paragraphs(i, size, with_text, false);
        let cell = self.cells[i];
        let least = icon.max(longest_word(&paragraphs) + 1.0);
        let (width, height) = cell.room(least, |width| {
            let name = paragraphs
                .first()
                .map_or(0, |p| wrap(&p.text, p.size_pt, p.is_strong, width).len());
            if name > 2 {
                f64::INFINITY
            } else {
                icon + BELOW_ICON + height_of(&paragraphs, width)
            }
        })?;
        let top = cell.at.1 - height / 2.0;
        let room = Frame {
            x: cell.at.0 - width / 2.0,
            y: top + icon + BELOW_ICON,
            width,
            height: height - icon - BELOW_ICON + 1.0,
        };
        Some(Content {
            icon: Some(((cell.at.0, top + icon / 2.0), icon / 2.0)),
            text: Some((paragraphs, room)),
        })
    }

    fn every(&self, one: impl Fn(usize) -> Option<Content>) -> Option<Vec<Content>> {
        (0..self.parts.len()).map(one).collect()
    }

    fn smallest(&self) -> f64 {
        self.cells.iter().map(|c| c.r).fold(f64::INFINITY, f64::min)
    }

    /// Names, with their texts or without, in every part: under its icon where it has one.
    fn named(&self, with_text: bool) -> Option<Vec<Content>> {
        let names = [14.0, 13.0, 12.0, 11.0, 10.0];
        if self.pictured.iter().all(Option::is_none) {
            return names
                .into_iter()
                .find_map(|size| self.every(|i| self.text_only(i, size, with_text, false)));
        }
        // Small parts hold an icon or a name, not both.
        if self.parts.len() >= 9 && self.f.family == Family::Hub {
            return None;
        }
        let best = (self.smallest() * 0.55).clamp(16.0, 40.0);
        let sizes = (0..)
            .map(|step| best - 3.0 * f64::from(step))
            .take_while(|&size| size > 16.0)
            .chain([16.0]);
        sizes.into_iter().find_map(|icon| {
            names.into_iter().chain([9.0]).find_map(|size| {
                self.every(|i| match self.pictured[i] {
                    Some(_) => self.stack(i, icon, size, with_text),
                    None => self.text_only(i, size, with_text, false),
                })
            })
        })
    }

    /// The icon alone and larger, or else the number.
    fn bare(&self) -> Vec<Content> {
        let best = (self.smallest() * 0.8).clamp(16.0, 40.0);
        let has_pictures = self.pictured.iter().any(Option::is_some);
        let sizes = (0..)
            .map(|step| best - 2.0 * f64::from(step))
            .take_while(|&size| size >= 8.0)
            .filter(|_| has_pictures);
        let pictures = sizes.into_iter().find_map(|icon| {
            self.every(|i| match self.pictured[i] {
                Some(_) => self.cells[i].holds(icon, icon).then(|| Content {
                    icon: Some((self.cells[i].at, icon / 2.0)),
                    text: None,
                }),
                None => self.text_only(i, 10.0, false, true),
            })
        });
        let numbers = || {
            [14.0, 13.0, 12.0, 11.0, 10.0, 9.0]
                .into_iter()
                .find_map(|size| self.every(|i| self.text_only(i, size, false, true)))
        };
        pictures.or_else(numbers).unwrap_or_else(|| {
            // Too small to hold a number with air around it: it stands there all the same.
            (0..self.parts.len())
                .map(|i| {
                    let paragraphs = self.paragraphs(i, 9.0, false, true);
                    let room = self.cells[i].around(width_of("00", 9.0, true) + 2.0, 10.8);
                    Content {
                        icon: None,
                        text: Some((paragraphs, room)),
                    }
                })
                .collect()
        })
    }
}

/// What the parts show, as shapes: the icons, then the names or numbers. One size and one way for all.
/// Also says whether names, and their texts, are inside.
fn contents(
    f: &Figure,
    parts: &[usize],
    cells: &[Cell],
    fills: &[u32],
    colors: Colors,
    texts: i32,
) -> (Vec<Spot>, bool, bool) {
    let pictured = pictured(f, parts);
    let filling = Filling {
        f,
        parts,
        cells,
        fills,
        pictured,
    };
    let with_texts = (texts == INSIDE).then(|| filling.named(true)).flatten();
    let has_texts = with_texts.is_some();
    let names = with_texts.or_else(|| (texts != BESIDE).then(|| filling.named(false)).flatten());
    let has_names = names.is_some();
    let (mut pictures, mut labels) = (Vec::new(), Vec::new());
    let all = names.unwrap_or_else(|| filling.bare());
    for (i, what) in all.into_iter().enumerate() {
        if let (Some(which), Some((at, half))) = (filling.pictured[i], what.icon) {
            let rgb = icons::color(f.choice("icon_color", 0), colors.style, fills[i]);
            let name = format!("Part {} icon", i + 1);
            pictures.push(icon(which, name, Some(parts[i]), at, half, rgb));
        }
        if let Some((paragraphs, room)) = what.text {
            labels.push(label(
                format!("Part {} name", i + 1),
                Some(parts[i]),
                room,
                Side::Middle,
                0.0,
                paragraphs,
            ));
        }
    }
    pictures.extend(labels);
    (pictures, has_names, has_texts)
}

/// What goes beside part `i`, if anything: its name and text, unless both are inside.
fn beside(
    f: &Figure,
    paint: &Paint,
    colors: Colors,
    (row, hue, chosen): (usize, u32, Option<usize>),
    (has_names, has_texts): (bool, bool),
) -> Option<(Vec<Paragraph>, u32)> {
    let (name, text) = (!f.cell(row, 0).is_empty(), !f.cell(row, 1).is_empty());
    let wanted = if has_names {
        text && !has_texts
    } else {
        name || text
    };
    if !wanted {
        return None;
    }
    let hue = paint.deep(hue);
    let quiet = chosen.is_some_and(|c| c != row);
    let soft = colors.style.soft;
    let name_rgb = readable_on(if quiet { soft } else { hue }, paint.ground);
    let mut said = paragraphs(f, row, 0, 13.0, name_rgb);
    said.extend(paragraphs(f, row, 1, 12.0, paint.ink));
    let line = if quiet {
        mix(paint.ground, soft, 60)
    } else {
        hue
    };
    Some((said, line))
}

fn stroke(name: String, row: usize, from: Point, to: Point, rgb: u32, weight_pt: f64) -> Spot {
    Spot {
        name,
        row: Some(row),
        role: Role::Line,
        own: rgb,
        state: State::Usual,
        outline: open(&[from, to]),
        fill: None,
        line: Some(Line {
            rgb,
            weight_pt,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        }),
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    }
}

fn hub_plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let texts = f.choice("texts", BOTH);
    let any_text = f.parts().iter().any(|&row| !f.cell(row, 1).is_empty());
    let has_sides = texts == BESIDE || (texts == BOTH && any_text);
    let (spots, is_short) = hub(f, area, colors, has_sides);
    // Something did not fit inside: the hub gives way to the columns.
    if is_short && !has_sides {
        hub(f, area, colors, true).0
    } else {
        spots
    }
}

/// True when a text has to go to the side.
fn hub(f: &Figure, area: Frame, colors: Colors, has_sides: bool) -> (Vec<Spot>, bool) {
    let paint = Paint::new(colors);
    let parts = f.parts();
    let n = parts.len();
    let shape = f.choice("shape", 0);
    let chosen = chosen(f, &parts);
    let hue = hues(colors.style, paint.ground)[0];

    // Sizes. The outer edges of all parts lie on one circle.
    let column_least = (area.width * if n > 9 { 0.17 } else { 0.22 }).min(150.0);
    let radius = if has_sides {
        (area.height / 2.0 - 8.0).min(area.width / 2.0 - column_least - TO_TEXT)
    } else {
        (area.height / 2.0 - 1.0).min(area.width / 2.0 - 1.0)
    };
    let center = (area.x + area.width / 2.0, area.y + area.height / 2.0);
    let apart = (radius * 0.03).max(3.0);
    let around = (std::f64::consts::PI / n as f64).sin();
    let most = if shape == ARROWS { 0.26 } else { 0.29 };
    let full = ((radius * around - apart / 2.0) / (1.0 + around)).min(radius * most);
    let far = radius - full;
    let spoke = radius * 0.08;
    let middle = if shape == ARROWS {
        (far - TIP * full - spoke / 2.0).min(radius * 0.36)
    } else {
        (radius - 2.0 * full - spoke).min(radius * 0.38)
    };
    // Among many small parts the middle steps back.
    let middle = middle.min((full * 1.3).max(radius * 0.31));

    // The parts. Two stand left and right, more start at the top.
    let start = if n == 2 { 270.0 } else { 0.0 };
    let angles: Vec<f64> = (0..n)
        .map(|i| (start + 360.0 * i as f64 / n as f64) % 360.0)
        .collect();
    let numbers: Vec<Option<f64>> = parts.iter().map(|&row| number(f.cell(row, 2))).collect();
    let largest = numbers.iter().flatten().fold(0.0, |a: f64, &b| a.max(b));
    let cells: Vec<Cell> = angles
        .iter()
        .zip(&numbers)
        .map(|(&angle, number)| {
            // The area follows the number, from 0.45 of the largest; a part without one is in between.
            let share = match number {
                _ if f.choice("size", 0) == 0 || numbers.iter().all(Option::is_none) => 1.0,
                Some(v) if largest > 0.0 => 0.45 + 0.55 * v / largest,
                Some(_) => 0.45,
                None => 0.72,
            };
            Cell {
                at: polar(center, far, angle),
                r: full * f64::sqrt(share),
                shape: match shape {
                    HEXAGONS => Shape::Hexagon,
                    ARROWS => Shape::Pointer(angle + 180.0),
                    _ => Shape::Circle,
                },
            }
        })
        .collect();

    let mut out = Vec::new();
    let mut shapes = Vec::new();
    let fills: Vec<u32> = parts
        .iter()
        .map(|&row| paint.part(hue, row, chosen))
        .collect();
    for (i, (&row, cell)) in parts.iter().zip(&cells).enumerate() {
        if shape != ARROWS {
            let quiet = chosen.is_some_and(|c| c != row);
            let share = if quiet { 80 } else { 50 };
            out.push(stroke(
                format!("Part {} link", i + 1),
                row,
                polar(center, middle, angles[i]),
                polar(cell.at, cell.reach(angles[i] + 180.0), angles[i] + 180.0),
                mix(paint.deep(hue), paint.ground, share),
                2.0,
            ));
        }
        let name = format!("Part {}", i + 1);
        shapes.push(Spot {
            own: paint.deep(hue),
            ..filled(name, Some(row), cell.outline(), fills[i])
        });
    }
    out.extend(shapes);
    let (inside, has_names, has_texts) =
        contents(f, &parts, &cells, &fills, colors, f.choice("texts", BOTH));
    out.extend(middle_of(f, &paint, colors, center, middle, hue));
    out.extend(inside);

    let entries: Vec<Entry> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, &row)| {
            let what = (row, hue, chosen);
            let (paragraphs, line_rgb) = beside(f, &paint, colors, what, (has_names, has_texts))?;
            Some(Entry {
                key: format!("Part {}", i + 1),
                row,
                angle: angles[i],
                paragraphs,
                line_rgb,
            })
        })
        .collect();
    let is_short = !entries.is_empty();
    if has_sides {
        let column = (area.width / 2.0 - radius - TO_TEXT).min(230.0);
        let full = (area.y, area.y + area.height);
        let (mut lines, texts) = columns(entries, center, radius, column, full, full, paint.ground);
        // The columns expect a round figure: a smaller part has its edge further in.
        for (i, cell) in cells.iter().enumerate() {
            let edge = polar(center, far + cell.reach(angles[i]), angles[i]);
            for spot in &mut lines {
                if spot.name == format!("Part {} line", i + 1) {
                    if let Outline::Path { steps, .. } = &mut spot.outline {
                        steps[0] = line_to(edge);
                    }
                } else if spot.name == format!("Part {} dot", i + 1) {
                    if let Outline::Oval(frame) = &mut spot.outline {
                        frame.x = edge.0 - frame.width / 2.0;
                        frame.y = edge.1 - frame.height / 2.0;
                    }
                }
            }
        }
        out.extend(lines);
        out.extend(texts);
    }
    mark_part(f, &mut out, chosen);
    (out, is_short)
}

/// The disc in the middle of a hub, with its words or its icon.
fn middle_of(
    f: &Figure,
    paint: &Paint,
    colors: Colors,
    center: Point,
    radius: f64,
    hue: u32,
) -> Vec<Spot> {
    let fill = paint.deep(hue);
    let disc = Cell {
        at: center,
        r: radius,
        shape: Shape::Circle,
    };
    let mut spot = filled("Middle".into(), None, disc.outline(), fill);
    spot.role = Role::Core;
    if f.choice("middle", 0) == 1 {
        let which = f.choice("icon", 0).max(0) as usize;
        let rgb = icons::color(f.choice("icon_color", 0), colors.style, fill);
        let picture = icon(which, "Icon".into(), None, center, radius * 0.5, rgb);
        return vec![spot, picture];
    }
    let words = f.words("middle");
    if !words.trim().is_empty() {
        let room = Frame {
            x: center.0 - radius * 0.85,
            y: center.1 - radius * 0.6,
            width: radius * 1.7,
            height: radius * 1.2,
        };
        let paragraphs = |size_pt: f64| -> Vec<Paragraph> {
            let lines = words.split('\n').map(str::trim).filter(|l| !l.is_empty());
            lines
                .map(|l| Paragraph {
                    text: l.into(),
                    size_pt,
                    rgb: on(fill),
                    is_strong: true,
                    source: Some(Source::Words("middle".into())),
                })
                .collect()
        };
        let size = [18.0, 16.0, 14.0, 13.0, 12.0, 11.0, 10.0, 9.0]
            .into_iter()
            .find(|&s| {
                let t = paragraphs(s);
                longest_word(&t) <= room.width && height_of(&t, room.width) <= room.height
            });
        // lean: a text too long for the middle even at 9 pt overflows it; PowerPoint shows it all the same.
        spot.text = Some(Text {
            paragraphs: paragraphs(size.unwrap_or(9.0)),
            room,
            side: Side::Middle,
            stand: Stand::Middle,
        });
    }
    vec![spot]
}

/// How many parts stand in each of `k` rows: as even as it goes, what is left over in the middle first.
fn rows_of(n: usize, k: usize) -> Vec<usize> {
    let mut out = vec![n / k; k];
    let order: &[usize] = match (k, n % k) {
        (3, 1) => &[1],
        (3, _) => &[0, 2],
        (4, _) => &[1, 2, 0],
        _ => &[0, 1],
    };
    for &i in order.iter().take(n % k) {
        out[i] += 1;
    }
    out
}

/// Where each hexagon stands: its place from the left in half steps, and its row. Also the width in half steps.
fn comb(n: usize, k: usize) -> (Vec<(usize, usize)>, usize) {
    let rows = rows_of(n, k);
    let widest = rows.iter().copied().max().unwrap_or(1);
    let starts: Vec<usize> = rows
        .iter()
        .enumerate()
        .map(|(i, &count)| {
            // Centered, and half a step aside from the row above.
            let start = widest - count;
            start + (start + i + widest - rows[0]) % 2
        })
        .collect();
    let least = starts.iter().copied().min().unwrap_or(0);
    let places: Vec<(usize, usize)> = rows
        .iter()
        .zip(&starts)
        .enumerate()
        .flat_map(|(row, (&count, &start))| (0..count).map(move |i| (start - least + 2 * i, row)))
        .collect();
    let wide = places.iter().map(|p| p.0).max().unwrap_or(0) + 2;
    (places, wide)
}

const LARGEST: f64 = 84.0;

/// The radius of the hexagons of a comb that fills `width` by `height` at most.
fn comb_radius(wide: usize, rows: usize, width: f64, height: f64, gap: f64) -> f64 {
    let across = ((width + gap) * 2.0 / wide as f64 - gap) / 3f64.sqrt();
    let below = rows as f64 - 1.0;
    let down = (height - below * gap * 0.866) / (2.0 + 1.5 * below);
    across.min(down).min(LARGEST)
}

/// The names of the groups with their colors, in lines over the comb. Gives the height they take.
fn key(f: &Figure, paint: &Paint, area: Frame, hue_of: impl Fn(usize) -> u32) -> (Vec<Spot>, f64) {
    const SWATCH: f64 = 10.0;
    const BETWEEN: f64 = 18.0;
    let headings: Vec<usize> = (0..f.rows.len()).filter(|&i| f.rows[i].level > 0).collect();
    // Number, row, name, width of the name, height.
    let entries: Vec<(usize, usize, String, f64, f64)> = headings
        .iter()
        .enumerate()
        .filter_map(|(number, &row)| {
            let name = f.cell(row, 0).replace('\n', " ");
            let width = (width_of(&name, 12.0, true) + 2.0).min(area.width - SWATCH - 4.0);
            let high = wrap(&name, 12.0, true, width).len() as f64 * 14.4;
            (!name.is_empty()).then_some((number, row, name, width, high))
        })
        .collect();
    let mut lines: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let wide = SWATCH + 4.0 + entry.3;
        match lines.last_mut() {
            Some((used, line)) if *used + BETWEEN + wide <= area.width => {
                *used += BETWEEN + wide;
                line.push(i);
            }
            _ => lines.push((wide, vec![i])),
        }
    }
    let (mut swatches, mut names, mut y) = (Vec::new(), Vec::new(), area.y);
    for (used, line) in lines {
        let mut x = area.x + (area.width - used) / 2.0;
        let high = line.iter().map(|&i| entries[i].4).fold(0.0, f64::max);
        for &i in &line {
            let (number, row, ref name, width, _) = entries[i];
            let group = format!("Group {}", number + 1);
            let swatch = Outline::Rounded {
                frame: Frame {
                    x,
                    y: y + 2.2,
                    width: SWATCH,
                    height: SWATCH,
                },
                radius: 0.0,
            };
            let hue = paint.deep(hue_of(row));
            swatches.push(Spot {
                role: Role::Mark,
                ..filled(group.clone(), Some(row), swatch, hue)
            });
            let paragraph = Paragraph {
                text: name.clone(),
                size_pt: 12.0,
                rgb: paint.ink,
                is_strong: true,
                source: Some(Source::Cell(row, 0)),
            };
            let room = Frame {
                x: x + SWATCH + 4.0,
                y,
                width,
                height: high,
            };
            let named = format!("{group} name");
            names.push(label(
                named,
                Some(row),
                room,
                Side::Left,
                0.0,
                vec![paragraph],
            ));
            x += SWATCH + 4.0 + width + BETWEEN;
        }
        y += high + 2.0;
    }
    swatches.extend(names);
    let taken = if y > area.y { y - area.y + 6.0 } else { 0.0 };
    (swatches, taken)
}

fn cluster_plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let texts = f.choice("texts", INSIDE);
    let any_text = f.parts().iter().any(|&row| !f.cell(row, 1).is_empty());
    let has_sides = texts == BESIDE || (texts == BOTH && any_text);
    let (spots, is_short) = cluster(f, area, colors, has_sides);
    // Something did not fit inside: the comb gives way to the texts.
    if is_short && !has_sides {
        cluster(f, area, colors, true).0
    } else {
        spots
    }
}

/// From a hexagon to the text above or below it.
const LEAD: f64 = 14.0;

/// True when a text has to go beside.
fn cluster(f: &Figure, area: Frame, colors: Colors, has_sides: bool) -> (Vec<Spot>, bool) {
    let paint = Paint::new(colors);
    let parts = f.parts();
    let n = parts.len();
    let chosen = chosen(f, &parts);
    let hues = hues(colors.style, paint.ground);
    let has_groups = f.rows.iter().any(|r| r.level > 0);
    let hue_of = |row: usize| -> u32 {
        match f.rows[..=row].iter().filter(|r| r.level > 0).count() {
            0 if has_groups => mix(paint.ground, paint.ink, 55),
            0 => hues[0],
            before => hues[(before - 1) % hues.len()],
        }
    };
    let whole = area;
    let (_, taken) = key(f, &paint, whole, hue_of);
    let area = Frame {
        y: whole.y + taken,
        height: whole.height - taken,
        ..whole
    };

    // The comb. With texts beside, every hexagon needs a free edge: two rows at most.
    let gap = (area.height / 90.0).clamp(2.0, 4.0);
    let radius_in = |k: usize| {
        let (_, wide) = comb(n, k);
        // The texts want their share of the height.
        let share = match (has_sides, k) {
            (false, _) => 1.0,
            (true, 1) => 0.45,
            (true, _) => 0.6,
        };
        comb_radius(wide, k, area.width, area.height * share, gap)
    };
    let may = |k: usize| n >= [1, 1, 3, 7, 12][k];
    let rows = if has_sides {
        // Two rows look more like a comb, so they may be a little smaller.
        if may(2) && radius_in(2) >= radius_in(1) * 0.85 {
            2
        } else {
            1
        }
    } else {
        // The most compact comb that is not much smaller than the largest.
        let allowed = || (1..=4).filter(|&k| may(k));
        let best = allowed().map(radius_in).fold(0.0, f64::max);
        allowed()
            .filter(|&k| radius_in(k) >= best * 0.9)
            .last()
            .unwrap_or(1)
    };
    let r = radius_in(rows);
    let (places, wide) = comb(n, rows);
    let step = 3f64.sqrt() * r + gap;
    let tall = 2.0 * r + (rows as f64 - 1.0) * step * 0.866;
    let left = area.x + (area.width - (wide as f64 * step / 2.0 - gap)) / 2.0;
    // One row with its texts below stands a little high.
    let above = if has_sides && rows == 1 { 0.3 } else { 0.5 };
    let top = area.y + (area.height - tall) * above;
    let cells: Vec<Cell> = places
        .iter()
        .map(|&(half, row)| Cell {
            at: (
                left + (half as f64 + 1.0) * step / 2.0 - gap / 2.0,
                top + r + row as f64 * step * 0.866,
            ),
            r,
            shape: Shape::Comb,
        })
        .collect();

    // The key stands right above the comb, or above the texts over it.
    let above = if has_sides { area.y } else { top };
    let over = Frame {
        y: above - taken,
        ..whole
    };
    let (mut out, _) = key(f, &paint, over, hue_of);

    // Full colors, so that the text is white in every group.
    let fills: Vec<u32> = parts
        .iter()
        .map(|&row| match chosen {
            Some(c) if c != row => paint.part(hue_of(row), row, chosen),
            _ => paint.deep(hue_of(row)),
        })
        .collect();
    for (i, (&row, cell)) in parts.iter().zip(&cells).enumerate() {
        let name = format!("Part {}", i + 1);
        out.push(Spot {
            own: paint.deep(hue_of(row)),
            joint: Some(gap),
            ..filled(name, Some(row), cell.outline(), fills[i])
        });
    }
    let texts_choice = f.choice("texts", INSIDE);
    let (inside, has_names, has_texts) = contents(f, &parts, &cells, &fills, colors, texts_choice);
    out.extend(inside);

    let entries: Vec<(usize, Vec<Paragraph>, u32)> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, &row)| {
            let what = (row, hue_of(row), chosen);
            let (paragraphs, line) = beside(f, &paint, colors, what, (has_names, has_texts))?;
            Some((i, paragraphs, line))
        })
        .collect();
    let is_short = !entries.is_empty();
    if has_sides {
        let goes_up = |i: usize| rows == 2 && places[i].1 == 0;
        let space = |up: bool| {
            let edge = if up {
                top - area.y
            } else {
                area.y + area.height - top - tall
            };
            edge - LEAD
        };
        out.extend(callouts(
            entries,
            &parts,
            &cells,
            step - 6.0,
            goes_up,
            space,
            paint.ground,
        ));
    }
    mark_part(f, &mut out, chosen);
    (out, is_short)
}

/// The texts above and below a comb, each with a short line from the corner of its hexagon.
fn callouts(
    mut entries: Vec<(usize, Vec<Paragraph>, u32)>,
    parts: &[usize],
    cells: &[Cell],
    width: f64,
    goes_up: impl Fn(usize) -> bool,
    space: impl Fn(bool) -> f64,
    ground: u32,
) -> Vec<Spot> {
    const DOT: f64 = 6.0;
    // One size for all, the largest with which every text fits.
    let sizes = [
        (13.0, 12.0),
        (12.0, 11.0),
        (11.0, 10.0),
        (10.0, 9.0),
        (9.0, 9.0),
    ];
    for (name_pt, text_pt) in sizes {
        for (_, paragraphs, _) in &mut entries {
            for p in paragraphs {
                p.size_pt = if p.is_strong { name_pt } else { text_pt };
            }
        }
        if entries
            .iter()
            .all(|(i, p, _)| longest_word(p) <= width && height_of(p, width) <= space(goes_up(*i)))
        {
            break;
        }
    }
    let (mut lines, mut dots, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    for (i, mut paragraphs, rgb) in entries {
        let up = goes_up(i);
        // lean: a text too long even at 9 pt loses phrases; a slide with that much text needs another figure.
        while paragraphs.len() > 1 && height_of(&paragraphs, width) > space(up) {
            paragraphs.pop();
        }
        let cell = cells[i];
        let way = if up { -1.0 } else { 1.0 };
        let corner = (cell.at.0, cell.at.1 + way * cell.r);
        let end = (corner.0, corner.1 + way * (LEAD - 3.0));
        let row = parts[i];
        lines.push(stroke(
            format!("Part {} line", i + 1),
            row,
            corner,
            end,
            rgb,
            1.0,
        ));
        let frame = Frame {
            x: corner.0 - DOT / 2.0,
            y: corner.1 - DOT / 2.0,
            width: DOT,
            height: DOT,
        };
        let mut dot = filled(
            format!("Part {} dot", i + 1),
            Some(row),
            Outline::Oval(frame),
            rgb,
        );
        dot.role = Role::Mark;
        dot.line = Some(Line {
            rgb: ground,
            weight_pt: 1.0,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        });
        dots.push(dot);
        let high = height_of(&paragraphs, width).min(space(up));
        let near = corner.1 + way * LEAD;
        let room = Frame {
            x: corner.0 - width / 2.0,
            y: if up { near - high } else { near },
            width,
            height: high,
        };
        let name = format!("Part {} text", i + 1);
        let mut spot = label(name, Some(row), room, Side::Middle, 0.0, paragraphs);
        if let Some(text) = &mut spot.text {
            text.stand = if up { Stand::Bottom } else { Stand::Top };
        }
        texts.push(spot);
    }
    lines.extend(dots);
    lines.extend(texts);
    lines
}
