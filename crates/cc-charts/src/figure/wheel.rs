//! The wheel and the loop: parts around a middle, in one to three rings. The loop has ways in and out.

use super::common::{
    filled, icon_color, icon_menu, mark_part, one_part, paragraphs, pick, pictured, words, Paint,
};
use super::draw::{
    arc, closed, columns, height_of, hues, label, line_to, longest_word, on, polar, ring_piece,
    width_of, wrap,
};
use super::draw::{Cut, Entry, Sector, TO_TEXT};
use super::icons::{self, icon};
use super::{
    Choice, Colors, Control, Family, Figure, Frame, Kind, Line, Outline, Paragraph, Point, Role,
    Row, Side, Source, Spot, Stand, State, Text, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static WHEEL: Kind = Kind {
    name: "Wheel",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 2,
    parts: (2, 20),
    words: &["middle"],
    start: || start(Family::Wheel),
    choices,
    plan,
    hooks: USUAL,
};

pub(super) static LOOP: Kind = Kind {
    name: "Loop",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 12),
    words: &["middle", "in1", "in2", "out"],
    start: || start(Family::Loop),
    choices,
    plan,
    hooks: USUAL,
};

fn start(family: Family) -> Figure {
    let row = |level: u8, name: &str, text: &str| Row {
        level,
        cells: vec![name.into(), text.into()],
        ..Row::default()
    };
    let (rows, words): (Vec<Row>, &[(&str, &str)]) = match family {
        Family::Wheel => (
            vec![
                row(1, "Win", ""),
                row(0, "Find", "Know who buys and why"),
                row(0, "Offer", "One clear promise per segment"),
                row(0, "Close", "A quote within two days"),
                row(1, "Keep", ""),
                row(0, "Welcome", "A named contact from day one"),
                row(0, "Serve", "Answers within four hours"),
                row(0, "Grow", "A joint review every quarter"),
            ],
            &[("middle", "Customer growth")],
        ),
        _ => (
            vec![
                row(0, "Listen", "Collect needs every week"),
                row(0, "Choose", "Rank them by value"),
                row(0, "Design", "Sketch and test with users"),
                row(0, "Build", "Small steps, always usable"),
                row(0, "Launch", "Release to one group first"),
                row(0, "Learn", "Measure what changed"),
            ],
            &[
                ("middle", "Better each round"),
                ("in1", "New requests"),
                ("in2", "Market signals"),
                ("out", "Released work"),
            ],
        ),
    };
    let words = words
        .iter()
        .map(|&(id, text)| (id.to_string(), text.to_string()))
        .collect();
    Figure {
        family,
        rows,
        choices: BTreeMap::new(),
        words,
    }
}

/// The choices as they stand, with what is usual filled in.
struct Picked {
    rings: i32,
    shape: i32,
    texts: i32,
    middle: i32,
    icon: i32,
    icons: i32,
    icon_color: i32,
    turn: i32,
    highlight: i32,
    ways_in: i32,
    ways_out: i32,
}

const ARROWS: i32 = 1;
const PETALS: i32 = 2;
const INSIDE: i32 = 0;
const BESIDE: i32 = 1;
const BOTH: i32 = 2;

fn picked(f: &Figure) -> Picked {
    let is_loop = f.family == Family::Loop;
    let ways = |id, most: i32| {
        if is_loop {
            f.choice(id, 1).clamp(0, most)
        } else {
            0
        }
    };
    let highest = f.rows.iter().map(|r| r.level).max().unwrap_or(0).min(2);
    Picked {
        rings: f.choice("rings", i32::from(highest)).clamp(0, 2),
        shape: f
            .choice("shape", i32::from(is_loop))
            .clamp(0, if is_loop { ARROWS } else { PETALS }),
        texts: f.choice("texts", BOTH),
        middle: f.choice("middle", 1),
        icon: f.choice("icon", 0),
        icons: f.choice("icons", 0),
        icon_color: f.choice("icon_color", 0),
        turn: f.choice("turn", 0),
        highlight: f.choice("highlight", 0),
        ways_in: ways("ways_in", 2),
        ways_out: ways("ways_out", 1),
    }
}

fn choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let p = picked(f);
    let is_loop = f.family == Family::Loop;
    let words = |id, label| words(f, id, label);
    let mut out = Vec::new();
    if !is_loop {
        out.push(pick("rings", "Rings", &["1", "2", "3"], p.rings));
    }
    let shapes: &[&str] = if is_loop {
        &["Blocks", "Arrows"]
    } else {
        &["Blocks", "Arrows", "Petals"]
    };
    out.push(pick("shape", "Parts", shapes, p.shape));
    out.push(pick(
        "texts",
        "Texts",
        &["Inside", "Beside", "Both"],
        p.texts,
    ));
    out.push(pick("icons", "Icons", &["Off", "On"], p.icons));
    if p.icons == 1 || p.middle == 2 {
        out.push(icon_color(f, colors));
    }
    out.push(pick(
        "middle",
        "Middle",
        &["Empty", "Text", "Icon"],
        p.middle,
    ));
    if p.middle == 1 {
        out.push(words("middle", "Text in the middle"));
    } else if p.middle == 2 {
        out.push(icon_menu(f));
    }
    if p.ways_in == 0 && p.ways_out == 0 {
        out.push(Choice {
            id: "turn",
            label: "Turn".into(),
            control: Control::Slide {
                least: 0,
                most: 345,
                step: 15,
                unit: "°",
                value: p.turn,
            },
        });
    }
    out.push(one_part(f, "highlight", "Highlight"));
    if is_loop {
        out.push(pick("ways_in", "Ways in", &["None", "1", "2"], p.ways_in));
        if p.ways_in > 0 {
            out.push(words("in1", "First way in"));
        }
        if p.ways_in > 1 {
            out.push(words("in2", "Second way in"));
        }
        out.push(pick("ways_out", "Ways out", &["None", "1"], p.ways_out));
        if p.ways_out > 0 {
            out.push(words("out", "Way out"));
        }
    }
    out
}

/// A leaf from the middle outwards: narrow inside, wide near its rounded end. `half` is half its angle.
fn petal(center: Point, inner: f64, outer: f64, mid: f64, half: f64) -> (Outline, f64) {
    let shoulder = inner + (outer - inner) * 0.7;
    let round = shoulder * half.to_radians().sin() * 0.55;
    let tip = outer - (outer.hypot(round) - outer) * 0.6;
    let at = |r: f64, a: f64| polar(center, r, mid + a);
    let tangent = |p: Point, by: f64| {
        let (s, c) = mid.to_radians().sin_cos();
        (p.0 + c * by, p.1 + s * by)
    };
    let bulge = (tip - shoulder) * 0.8;
    let side = |way: f64| {
        let shoulder_point = at(shoulder, way * half);
        let out = polar(shoulder_point, bulge, mid + way * half);
        (shoulder_point, out)
    };
    let ((b, b_out), (d, d_out)) = (side(-1.0), side(1.0));
    let narrow = half * 0.4;
    let mut steps = vec![line_to(at(inner, -narrow))];
    steps.push([
        at(inner + (shoulder - inner) * 0.3, -half * 0.65),
        at(inner + (shoulder - inner) * 0.65, -half),
        b,
    ]);
    steps.push([b_out, tangent(at(tip, 0.0), -round), at(tip, 0.0)]);
    steps.push([tangent(at(tip, 0.0), round), d_out, d]);
    steps.push([
        at(inner + (shoulder - inner) * 0.65, half),
        at(inner + (shoulder - inner) * 0.3, half * 0.65),
        at(inner, narrow),
    ]);
    steps.extend(arc(center, inner, mid + narrow, mid - narrow));
    (
        Outline::Path {
            steps,
            is_closed: true,
        },
        tip,
    )
}

/// Where a part sits, and how its ends look.
#[derive(Clone, Copy)]
struct Slot {
    from: f64,
    to: f64,
    notch: f64,
    tip: f64,
    /// Cut level along a way, at its start and at its end.
    is_level: [bool; 2],
}

impl Slot {
    fn mid(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
}

/// The room for a text in a part, and how far it is turned.
struct Spaces {
    center: Point,
    inner: f64,
    outer: f64,
    gap: f64,
    shape: i32,
    /// How far above or below the center a level cut runs.
    level: f64,
}

impl Spaces {
    /// Where an upright thing may stand in a part, and the radius it would like best.
    fn sector(&self, slot: Slot) -> (Sector, f64) {
        let across = self.outer - self.inner;
        let edge = (self.gap / 2.0 / self.inner).to_degrees();
        let (from, to) = (
            slot.from + slot.notch / 2.0 + edge,
            slot.to - slot.tip / 2.0 - edge,
        );
        let between = (
            if slot.is_level[1] {
                self.center.1 - self.level + 2.0
            } else {
                f64::NEG_INFINITY
            },
            if slot.is_level[0] {
                self.center.1 + self.level - 2.0
            } else {
                f64::INFINITY
            },
        );
        // Leaves too short to narrow the room any further hold their number like a block.
        if self.shape != PETALS || across < 40.0 {
            return (
                Sector {
                    center: self.center,
                    inner: self.inner,
                    outer: self.outer,
                    from,
                    to,
                    between,
                },
                self.inner + across * 0.52,
            );
        }
        let half = ((to - from) / 2.0).min(40.0) * 0.85;
        let (from, to) = (slot.mid() - half, slot.mid() + half);
        let (inner, outer) = (self.inner + across * 0.2, self.outer - across * 0.05);
        (
            Sector {
                center: self.center,
                inner,
                outer,
                from,
                to,
                between,
            },
            self.inner + across * 0.68,
        )
    }

    fn fit(&self, slot: Slot, paragraphs: &[Paragraph], is_radial: bool) -> Option<(Frame, f64)> {
        let (sector, ideal) = self.sector(slot);
        if !is_radial {
            let high = |width| height_of(paragraphs, width);
            return sector
                .room(longest_word(paragraphs) + 1.0, high, ideal)
                .map(|room| (room, 0.0));
        }
        let mid = slot.mid().rem_euclid(360.0);
        let half = ((sector.to - sector.from) / 2.0).to_radians().tan();
        let air = ((sector.outer - sector.inner) / 12.0).min(3.0);
        let mut long = sector.outer - sector.inner - 2.0 * air;
        while long >= longest_word(paragraphs) + 1.0 {
            let high = height_of(paragraphs, long) + 2.0;
            let least = (sector.inner + air + long / 2.0).max(high / 2.0 / half + long / 2.0);
            let most = (sector.outer * sector.outer - high * high / 4.0)
                .max(0.0)
                .sqrt()
                - air
                - long / 2.0;
            if least <= most {
                let c = polar(self.center, ideal.clamp(least, most), slot.mid());
                let turn = if mid < 180.0 { mid - 90.0 } else { mid + 90.0 };
                let (sin, cos) = turn.to_radians().sin_cos();
                let reach = (long / 2.0 * sin).abs() + (high / 2.0 * cos).abs();
                if c.1 - reach >= sector.between.0 && c.1 + reach <= sector.between.1 {
                    return Some((
                        Frame {
                            x: c.0 - long / 2.0,
                            y: c.1 - high / 2.0,
                            width: long,
                            height: high,
                        },
                        turn,
                    ));
                }
            }
            long -= 4.0;
        }
        None
    }

    /// An icon with its name under it: the middle of the icon, and the room for the name.
    fn stack(&self, slot: Slot, size: f64, paragraphs: &[Paragraph]) -> Option<(Point, Frame)> {
        let (sector, ideal) = self.sector(slot);
        let high = |width: f64| {
            let name = paragraphs
                .first()
                .map_or(0, |p| wrap(&p.text, p.size_pt, p.is_strong, width).len());
            if name > 2 {
                f64::INFINITY
            } else {
                size + BELOW_ICON + height_of(paragraphs, width)
            }
        };
        let room = sector.room(size.max(longest_word(paragraphs) + 1.0), high, ideal)?;
        let top = room.y + 1.0;
        let text = Frame {
            y: top + size + BELOW_ICON,
            height: room.height - 1.0 - size - BELOW_ICON,
            ..room
        };
        Some(((room.x + room.width / 2.0, top + size / 2.0), text))
    }

    /// An icon on its own.
    fn alone(&self, slot: Slot, size: f64) -> Option<Point> {
        let (sector, ideal) = self.sector(slot);
        let room = sector.room(size, |_| size, ideal)?;
        Some((room.x + room.width / 2.0, room.y + room.height / 2.0))
    }
}

/// Between an icon and the name under it.
const BELOW_ICON: f64 = 2.0;

/// What stands in one part: an icon, a text, or both.
struct Inside {
    /// Its middle and half its size.
    icon: Option<(Point, f64)>,
    text: Option<(Vec<Paragraph>, Frame, f64)>,
}

/// The name of a group along its band, turned with it and never upside down. Nothing when the band is too short.
fn along_band(
    center: Point,
    inner: f64,
    outer: f64,
    from: f64,
    to: f64,
    name: &str,
) -> Option<(Frame, f64, f64)> {
    let (mid, half) = (
        (from + to) / 2.0,
        ((to - from) / 2.0).min(85.0).to_radians(),
    );
    let halves = name
        .match_indices(' ')
        .map(|(i, _)| (&name[..i], &name[i + 1..]));
    let longer = halves
        .map(|(a, b)| width_of(a, 1.0, true).max(width_of(b, 1.0, true)))
        .fold(f64::INFINITY, f64::min);
    let sizes = [13.0, 12.0, 11.0, 10.0, 9.0];
    let one = sizes.map(|size| (size, width_of(name, size, true) + 2.0, 1.2 * size));
    let two = sizes.map(|size| (size, longer * size + 2.0, 2.4 * size));
    one.into_iter()
        .chain(two)
        .filter(|(_, long, _)| long.is_finite())
        .find_map(|(size, long, high)| {
            let least = inner + high / 2.0;
            let most = (outer * outer - long * long / 4.0).max(0.0).sqrt() - high / 2.0;
            let fits = least <= most && (long / 2.0).atan2(least - high / 2.0) <= half - 0.01;
            fits.then(|| {
                let c = polar(center, (least + most) / 2.0, mid);
                let turn = mid.rem_euclid(360.0);
                let turn = if turn > 90.0 && turn < 270.0 {
                    turn - 180.0
                } else {
                    turn
                };
                (
                    Frame {
                        x: c.0 - long / 2.0,
                        y: c.1 - high / 2.0,
                        width: long,
                        height: high,
                    },
                    turn,
                    size,
                )
            })
        })
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let p = picked(f);
    let any_text = f.parts().iter().any(|&row| !f.cell(row, 1).is_empty());
    let has_sides = p.texts == BESIDE || (p.texts == BOTH && any_text);
    let (spots, is_short) = draw(f, &p, area, colors, has_sides);
    // Something did not fit inside: the wheel gives way to the columns.
    if is_short && !has_sides {
        draw(f, &p, area, colors, true).0
    } else {
        spots
    }
}

/// True when a text has to go to the side.
fn draw(f: &Figure, p: &Picked, area: Frame, colors: Colors, has_sides: bool) -> (Vec<Spot>, bool) {
    let ground = colors.ground;
    let style = colors.style;
    let palette = Paint::new(colors);
    let parts = f.parts();
    let n = parts.len();
    let is_loop = f.family == Family::Loop;

    // Sizes.
    // Many parts need the figure more than the columns do, where both cannot be wide.
    let column_least = (area.width * if n > 9 { 0.17 } else { 0.22 }).min(150.0);
    let radius = if has_sides {
        (area.height / 2.0 - 8.0).min(area.width / 2.0 - column_least - TO_TEXT)
    } else {
        (area.height / 2.0 - 1.0).min(area.width / 2.0 - 1.0)
    };
    let center = (area.x + area.width / 2.0, area.y + area.height / 2.0);
    let gap = (radius / 63.0).clamp(1.2, 3.0);

    // Groups.
    let mut levels: Vec<u8> = f.rows.iter().map(|r| r.level).filter(|&l| l > 0).collect();
    levels.sort_unstable();
    levels.dedup();
    let shown = &levels[..levels.len().min(p.rings as usize)];
    let band = (radius * 0.14).max(11.5);
    let part_outer = radius - shown.len() as f64 * (band + gap);
    // In a small figure the middle gives way, so that a part still holds a number.
    // Under two bands the middle is smaller, so that the parts keep room for their names.
    let share = if is_loop {
        0.62
    } else if shown.len() > 1 && n <= 12 {
        0.36
    } else {
        0.45
    };
    let core = (radius * share).min(part_outer - 20.0);
    let hues = hues(style, ground);
    let innermost = levels.first().copied().unwrap_or(1);
    let groups = f.rows.iter().filter(|r| r.level == innermost).count();
    // The hue of the group a row is in: one for each group, and never the same for the first and the last.
    let hue_of = |row: usize| -> u32 {
        let before = f.rows[..=row]
            .iter()
            .filter(|r| r.level == innermost)
            .count();
        match before {
            0 if groups > 0 => mix(ground, palette.ink, 55),
            0 => hues[0],
            _ if before == groups
                && groups > 1
                && (groups - 1) % hues.len() == 0
                && hues.len() > 1 =>
            {
                hues[1]
            }
            _ => hues[(before - 1) % hues.len()],
        }
    };

    // Angles.
    let ways = p.ways_in + p.ways_out;
    let turn = if ways == 0 { f64::from(p.turn) } else { 0.0 };
    let middle = (core + part_outer) / 2.0;
    let deep = part_outer - core;
    let depth = (deep * 0.2).min(0.3 * std::f64::consts::TAU * middle / n as f64);
    let point = (depth / middle).to_degrees();
    let tip = if p.shape == ARROWS { point } else { 0.0 };
    // Next to a way a part ends level with its band. Measured at the middle of the ring, this is the angle it gives up.
    let level = core - gap;
    let given = (level / middle).acos().to_degrees();
    let (after_out, before_in) = (180.0 + given, 360.0 - given);
    let arcs: Vec<(f64, f64)> = match (p.ways_in > 0, p.ways_out > 0) {
        (false, false) => vec![(turn, turn + 360.0)],
        (true, false) => vec![(0.0, before_in)],
        (false, true) => vec![(after_out, 540.0)],
        (true, true) => vec![(0.0, 180.0), (after_out, before_in)],
    };
    // Two arcs share the parts by their length.
    let second = if arcs.len() > 1 {
        let long = |a: (f64, f64)| a.1 - a.0;
        ((n as f64 * long(arcs[1]) / (long(arcs[0]) + long(arcs[1]))).round() as usize)
            .clamp(1, n - 1)
    } else {
        0
    };
    let counts = [n - second, second];
    let mut slots: Vec<Slot> = arcs
        .iter()
        .zip(counts)
        .flat_map(|(&(from, to), count)| {
            let each = (to - from) / count as f64;
            (0..count).map(move |i| {
                let (from, to) = (from + each * i as f64, from + each * (i + 1) as f64);
                Slot {
                    from,
                    to,
                    notch: tip,
                    tip,
                    is_level: [
                        p.ways_out > 0 && from == after_out,
                        p.ways_in > 0 && to >= before_in - 0.01,
                    ],
                }
            })
        })
        .collect();
    // A single way in points into the first part, two lanes end in front of it.
    if p.ways_in > 0 {
        slots[0].notch = if p.ways_in == 1 { point } else { 0.0 };
    }

    let mut fills = Vec::new();
    let mut texts = Vec::new();
    let mut entries = Vec::new();
    let mut is_short = false;
    let chosen = usize::try_from(p.highlight - 1)
        .ok()
        .and_then(|i| parts.get(i).copied());

    // Parts.
    // Petals end short of the radius: with no bands around them, the lines to the texts start at the leaf.
    let mut reach = radius;
    let mut part_fill = Vec::new();
    for (i, (&row, &slot)) in parts.iter().zip(&slots).enumerate() {
        let hue = hue_of(row);
        let fill = palette.part(hue, row, chosen);
        let outline = if p.shape == PETALS {
            let half = (180.0 / n as f64 - (gap / core).to_degrees() / 2.0).min(40.0);
            let (outline, end) = petal(center, core, part_outer, slot.mid(), half);
            if shown.is_empty() {
                reach = end;
            }
            outline
        } else {
            let cut = |is_level: bool, slant: f64| match (is_level, slant == 0.0) {
                (true, _) => Cut::Level(level),
                (false, true) => Cut::Radius,
                (false, false) => Cut::Point(slant),
            };
            let (start, end) = (
                cut(slot.is_level[0], slot.notch),
                cut(slot.is_level[1], slot.tip),
            );
            ring_piece(
                center, core, part_outer, slot.from, slot.to, gap, start, end,
            )
        };
        fills.push(Spot {
            own: palette.deep(hue),
            joint: Some(gap),
            ..filled(format!("Part {}", i + 1), Some(row), outline, fill)
        });
        part_fill.push(fill);
    }

    // Texts in the parts: what stands in one stands in all, in one size and one way. Names, or else numbers.
    let spaces = Spaces {
        center,
        inner: core,
        outer: part_outer,
        gap,
        shape: p.shape,
        level,
    };
    let inside = |i: usize, size: f64, with_text: bool, as_number: bool| -> Vec<Paragraph> {
        let row = parts[i];
        let rgb = on(part_fill[i]);
        let mut out = if as_number {
            Vec::new()
        } else {
            paragraphs(f, row, 0, size, rgb)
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
            out.extend(paragraphs(f, row, 1, (size - 1.0).max(9.0), rgb));
        }
        out
    };
    let pictured = pictured(f, &parts);
    let has_pictures = pictured.iter().any(Option::is_some);
    let text_only = |i: usize,
                     size: f64,
                     with_text: bool,
                     as_number: bool,
                     is_radial: bool|
     -> Option<Inside> {
        let paragraphs = inside(i, size, with_text, as_number);
        let (room, angle) = spaces.fit(slots[i], &paragraphs, is_radial)?;
        // A text in a tall thin column of words reads worse than one beside.
        let lines: usize = paragraphs
            .iter()
            .map(|p| wrap(&p.text, p.size_pt, p.is_strong, room.width).len())
            .sum();
        if with_text && lines > 4 {
            return None;
        }
        Some(Inside {
            icon: None,
            text: Some((paragraphs, room, angle)),
        })
    };
    let every =
        |one: &dyn Fn(usize) -> Option<Inside>| (0..n).map(one).collect::<Option<Vec<Inside>>>();
    // Names, with their texts or without, in every part: under its icon where it has one.
    let named = |with_text: bool| -> Option<Vec<Inside>> {
        let names = [14.0, 13.0, 12.0, 11.0, 10.0];
        if !has_pictures {
            let ways = [false, true]
                .into_iter()
                .flat_map(|is_radial| names.map(move |size| (size, is_radial)));
            return ways.into_iter().find_map(|(size, is_radial)| {
                every(&|i| text_only(i, size, with_text, false, is_radial))
            });
        }
        // Small parts hold an icon or a name, not both.
        if n >= 9 {
            return None;
        }
        // A leaf has less room than a block: a smaller icon leaves it for the name.
        let best = (deep * if p.shape == PETALS { 0.28 } else { 0.34 }).clamp(16.0, 40.0);
        let sizes = (0..)
            .map(|step| best - 3.0 * f64::from(step))
            .take_while(|&size| size > 16.0)
            .chain([16.0]);
        sizes.into_iter().find_map(|icon| {
            names.into_iter().chain([9.0]).find_map(|size| {
                every(&|i| {
                    if pictured[i].is_none() {
                        return text_only(i, size, with_text, false, false);
                    }
                    let paragraphs = inside(i, size, with_text, false);
                    let (center, room) = spaces.stack(slots[i], icon, &paragraphs)?;
                    Some(Inside {
                        icon: Some((center, icon / 2.0)),
                        text: Some((paragraphs, room, 0.0)),
                    })
                })
            })
        })
    };
    // Else the icon alone and larger, or the number.
    let bare = || -> Option<Vec<Inside>> {
        let best = (deep * 0.42).clamp(16.0, 40.0);
        let sizes = (0..)
            .map(|step| best - 2.0 * f64::from(step))
            .take_while(|&size| size >= 8.0)
            .filter(|_| has_pictures);
        let pictures = sizes.into_iter().find_map(|icon| {
            every(&|i| match pictured[i] {
                Some(_) => spaces.alone(slots[i], icon).map(|center| Inside {
                    icon: Some((center, icon / 2.0)),
                    text: None,
                }),
                None => text_only(i, 10.0, false, true, false),
            })
        });
        pictures.or_else(|| {
            let sizes = [14.0, 13.0, 12.0, 11.0, 10.0, 9.0];
            let ways = [false, true]
                .into_iter()
                .flat_map(|is_radial| sizes.map(move |size| (size, is_radial)));
            ways.into_iter().find_map(|(size, is_radial)| {
                every(&|i| text_only(i, size, false, true, is_radial))
            })
        })
    };
    let with_texts = (p.texts == INSIDE).then(|| named(true)).flatten();
    let has_texts = with_texts.is_some();
    let names = with_texts.or_else(|| (p.texts != BESIDE).then(|| named(false)).flatten());
    let has_names = names.is_some();
    // Numbers only fail where there is hardly a figure left to see.
    for (i, what) in names
        .or_else(bare)
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        if let (Some(which), Some((at, half))) = (pictured[i], what.icon) {
            let rgb = icons::color(p.icon_color, style, part_fill[i]);
            fills.push(icon(
                which,
                format!("Part {} icon", i + 1),
                Some(parts[i]),
                at,
                half,
                rgb,
            ));
        }
        if let Some((paragraphs, room, angle)) = what.text {
            texts.push(label(
                format!("Part {} name", i + 1),
                Some(parts[i]),
                room,
                Side::Middle,
                angle,
                paragraphs,
            ));
        }
    }
    for (i, (&row, &slot)) in parts.iter().zip(&slots).enumerate() {
        let (name, text) = (!f.cell(row, 0).is_empty(), !f.cell(row, 1).is_empty());
        let wanted = if has_names {
            text && !has_texts
        } else {
            name || text
        };
        if wanted {
            let hue = palette.deep(hue_of(row));
            let quiet = chosen.is_some_and(|c| c != row);
            let name_rgb = readable_on(if quiet { style.soft } else { hue }, ground);
            let mut said = paragraphs(f, row, 0, 13.0, name_rgb);
            said.extend(paragraphs(f, row, 1, 12.0, palette.ink));
            let line_rgb = if quiet {
                mix(ground, style.soft, 60)
            } else {
                hue
            };
            // The line starts on the part; next to a way its middle angle can lie past the outer edge.
            let mut angle = slot.mid();
            let edge = (level / radius).acos().to_degrees() + 3.0;
            if slot.is_level[0] {
                angle = angle.max(180.0 + edge);
            }
            if slot.is_level[1] {
                angle = angle.min(360.0 - edge);
            }
            entries.push(Entry {
                key: format!("Part {}", i + 1),
                row,
                angle,
                paragraphs: said,
                line_rgb,
            });
            is_short = true;
        }
    }

    // Bands.
    let headings: Vec<usize> = (0..f.rows.len()).filter(|&i| f.rows[i].level > 0).collect();
    for (number, &row) in headings.iter().enumerate() {
        let level = f.rows[row].level;
        let Some(ring) = shown.iter().position(|&l| l == level) else {
            continue;
        };
        let block = f.rows[row + 1..]
            .iter()
            .take_while(|r| r.level < level)
            .count();
        let members: Vec<usize> = (0..n)
            .filter(|&i| parts[i] > row && parts[i] <= row + block)
            .collect();
        let (Some(&first), Some(&last)) = (members.first(), members.last()) else {
            continue;
        };
        let outer = radius - (shown.len() - 1 - ring) as f64 * (band + gap);
        let inner = outer - band;
        let (from, to) = (slots[first].from, slots[last].to);
        let holds_chosen = chosen.is_some_and(|c| c > row && c <= row + block);
        // The outer of two bands is quiet: it holds groups of several hues.
        let hue = if level == innermost {
            hue_of(row)
        } else {
            mix(ground, palette.ink, if palette.is_light { 82 } else { 30 })
        };
        let fill = if chosen.is_some() && !holds_chosen {
            palette.part(hue, 0, Some(1))
        } else {
            palette.deep(hue)
        };
        let group = format!("Group {}", number + 1);
        let is_back = chosen.is_some() && !holds_chosen;
        let outline = ring_piece(
            center,
            inner,
            outer,
            from,
            to,
            gap,
            Cut::Radius,
            Cut::Radius,
        );
        fills.push(Spot {
            role: Role::Ring,
            own: if level == innermost {
                palette.deep(hue)
            } else {
                palette.ink
            },
            state: if is_back { State::Back } else { State::Usual },
            joint: Some(gap),
            ..filled(group.clone(), Some(row), outline, fill)
        });
        let name = f.cell(row, 0).replace('\n', " ");
        if name.is_empty() {
            continue;
        }
        let paragraph = |size_pt, rgb| Paragraph {
            text: name.clone(),
            size_pt,
            rgb,
            is_strong: true,
            source: Some(Source::Cell(row, 0)),
        };
        match along_band(center, inner, outer, from, to, &name) {
            Some((room, angle, size)) => {
                texts.push(label(
                    format!("{group} name"),
                    Some(row),
                    room,
                    Side::Middle,
                    angle,
                    vec![paragraph(size, on(fill))],
                ));
            }
            None => {
                let line_rgb = readable_on(palette.deep(hue), ground);
                entries.push(Entry {
                    key: group,
                    row,
                    angle: (from + to) / 2.0,
                    paragraphs: vec![paragraph(13.0, line_rgb)],
                    line_rgb,
                });
                is_short = true;
            }
        }
    }

    // Ways in and out, as wide as the ring.
    let lighter = mix(
        palette.deep(hues[0]),
        ground,
        if palette.is_light { 32 } else { 42 },
    );
    let mut way =
        |name: &str, id: &str, outline: Outline, from: f64, to: f64, top: f64, high: f64| {
            fills.push(Spot {
                role: Role::Flow,
                own: palette.deep(hues[0]),
                joint: Some(gap),
                ..filled(name.into(), None, outline, lighter)
            });
            let words = f.words(id).replace('\n', " ");
            if words.trim().is_empty() {
                return;
            }
            let fits = |size: f64| {
                let lines = wrap(&words, size, true, to - from);
                lines.len() as f64 * size * 1.2 <= high
                    && lines.iter().all(|l| width_of(l, size, true) <= to - from)
            };
            // Words too long even at 9 pt stay in the list only.
            let Some(size) = [13.0, 12.0, 11.0, 10.0, 9.0].into_iter().find(|&s| fits(s)) else {
                return;
            };
            let paragraph = Paragraph {
                text: words.clone(),
                size_pt: size,
                rgb: on(lighter),
                is_strong: true,
                source: Some(Source::Words(id.into())),
            };
            let room = Frame {
                x: from,
                y: top,
                width: to - from,
                height: high,
            };
            texts.push(label(
                format!("{name} words"),
                None,
                room,
                Side::Left,
                0.0,
                vec![paragraph],
            ));
        };
    let wide = radius - core;
    let words_end = center.0 - radius * 0.35;
    let top = center.1 - radius;
    if p.ways_in == 1 {
        let off = |r: f64| (gap / 2.0 / r).to_degrees();
        let shape = closed(&[
            (area.x, top),
            polar(center, radius, -point / 2.0 - off(radius)),
            polar(
                center,
                core + wide / 2.0,
                point / 2.0 - off(core + wide / 2.0),
            ),
            polar(center, core, -point / 2.0 - off(core)),
            (area.x, center.1 - core),
        ]);
        way(
            "Way in 1",
            "in1",
            shape,
            area.x + 10.0,
            words_end,
            top,
            wide,
        );
    }
    if p.ways_in == 2 {
        let lane = (wide - gap) / 2.0;
        for (i, (name, id)) in [("Way in 1", "in1"), ("Way in 2", "in2")]
            .into_iter()
            .enumerate()
        {
            let y = top + i as f64 * (lane + gap);
            let (end, head) = (center.0 - gap / 2.0, lane * 0.35);
            let shape = closed(&[
                (area.x, y),
                (end - head, y),
                (end, y + lane / 2.0),
                (end - head, y + lane),
                (area.x, y + lane),
            ]);
            way(name, id, shape, area.x + 10.0, words_end, y, lane);
        }
    }
    if p.ways_out == 1 {
        let off = |r: f64| (gap / 2.0 / r).to_degrees();
        let head = wide * 0.35;
        let bottom = center.1 + radius;
        let mut corners = vec![polar(center, radius, 180.0 - tip / 2.0 + off(radius))];
        if p.shape == ARROWS {
            corners.push(polar(
                center,
                core + wide / 2.0,
                180.0 + tip / 2.0 + off(core + wide / 2.0),
            ));
        }
        corners.extend([
            polar(center, core, 180.0 - tip / 2.0 + off(core)),
            (area.x + head, center.1 + core),
            (area.x, center.1 + core + wide / 2.0),
            (area.x + head, bottom),
        ]);
        way(
            "Way out",
            "out",
            closed(&corners),
            area.x + head + 4.0,
            words_end,
            center.1 + core,
            wide,
        );
    }

    // The middle.
    let disc = core - gap - (radius * 0.02).max(1.5);
    let frame = Frame {
        x: center.0 - disc,
        y: center.1 - disc,
        width: 2.0 * disc,
        height: 2.0 * disc,
    };
    let mut hub = filled("Middle".into(), None, Outline::Oval(frame), ground);
    hub.role = Role::Core;
    hub.line = Some(Line {
        rgb: mix(ground, palette.ink, 16),
        weight_pt: 1.0,
        is_dashed: false,
        ends: Default::default(),
        clear: 0.0,
    });
    let words = f.words("middle");
    if p.middle == 1 && !words.trim().is_empty() {
        let paragraphs = |size_pt: f64| -> Vec<Paragraph> {
            let lines = words.split('\n').map(str::trim).filter(|l| !l.is_empty());
            let source = Some(Source::Words("middle".into()));
            lines
                .map(|l| Paragraph {
                    text: l.into(),
                    size_pt,
                    rgb: palette.ink,
                    is_strong: true,
                    source: source.clone(),
                })
                .collect()
        };
        // A small disc gives a long word its whole width.
        let width = (disc * 1.7)
            .max(longest_word(&paragraphs(9.0)))
            .min(disc * 2.0);
        let room = Frame {
            x: center.0 - width / 2.0,
            y: center.1 - disc * 0.52,
            width,
            height: disc * 1.04,
        };
        let size = [18.0, 16.0, 14.0, 13.0, 12.0, 11.0, 10.0, 9.0]
            .into_iter()
            .find(|&s| {
                let t = paragraphs(s);
                s <= (radius * 0.09).max(9.0)
                    && longest_word(&t) <= room.width
                    && height_of(&t, room.width) <= room.height
            });
        // lean: a text too long for the middle even at 9 pt overflows it; PowerPoint shows it all the same.
        hub.text = Some(Text {
            paragraphs: paragraphs(size.unwrap_or(9.0)),
            room,
            side: Side::Middle,
            stand: Stand::Middle,
        });
    }
    fills.push(hub);
    if p.middle == 2 {
        let rgb = icons::color(p.icon_color, style, ground);
        fills.push(icon(
            p.icon.max(0) as usize,
            "Icon".into(),
            None,
            center,
            disc * 0.45,
            rgb,
        ));
    }

    // Columns. A way takes its height from the left one.
    let column = (area.width / 2.0 - radius - TO_TEXT).min(230.0);
    let full = (area.y, area.y + area.height);
    let left = (
        if p.ways_in > 0 {
            center.1 - core + 2.0
        } else {
            full.0
        },
        if p.ways_out > 0 {
            center.1 + core - 2.0
        } else {
            full.1
        },
    );
    let mut lines = Vec::new();
    if has_sides {
        let (l, side_texts) = columns(entries, center, reach, column, left, full, ground);
        lines = l;
        texts.extend(side_texts);
    }
    fills.extend(lines);
    fills.extend(texts);
    mark_part(f, &mut fills, chosen);
    (fills, is_short)
}
