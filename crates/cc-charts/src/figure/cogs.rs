//! The cogs: a chain that winds up and down, each cog meshing with the next. Names in the cogs, texts above and below.

use super::common::{deep, mark_part, paragraphs};
use super::draw::{closed, height_of, label, open, polar, polygon};
use super::jigsaw::{
    fill_parts, pulled, shared_choices, started, tones, Space, Tones, BESIDE, BOTH,
};
use super::{
    Choice, Colors, Control, End, Family, Figure, Frame, Kind, Line, Outline, Paragraph, Point,
    Role, Side, Spot, Stand, State, USUAL,
};

pub(super) static COGS: Kind = Kind {
    name: "Cogs",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "cog",
    levels: 0,
    parts: (2, 8),
    words: &[],
    start,
    choices,
    plan,
    hooks: USUAL,
};

fn start() -> Figure {
    started(
        Family::Cogs,
        &[
            ("Demand", "One forecast, agreed every month"),
            ("Design", "Products built to be made"),
            ("Supply", "Two sources for every key part"),
            ("Delivery", "On time in nine of ten orders"),
            ("Service", "Feedback back into the design"),
        ],
    )
}

fn choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let mut out = vec![Choice {
        id: "size",
        label: "Sizes".into(),
        control: Control::Pick {
            options: vec!["All the same".into(), "One big".into()],
            value: f.choice("size", 0),
        },
    }];
    out.extend(shared_choices(f, colors, BOTH));
    out
}

/// Teeth of a cog, and of the big one. All teeth have one size, so more of them make a larger cog.
const TEETH: usize = 16;
const BIG: usize = 22;
/// The radius at which two cogs roll on each other is 1; the tip and the root of the teeth, in teeth of the module 2/16.
const ADDENDUM: f64 = 0.9 * 2.0 / TEETH as f64;
const DEDENDUM: f64 = 1.15 * 2.0 / TEETH as f64;
/// How far a pulled cog moves away from the chain.
const PULL: f64 = 0.6;

#[derive(Clone, Copy)]
struct Cog {
    /// Its middle, and the radius at which it rolls.
    at: Point,
    radius: f64,
    teeth: usize,
    /// The direction of its first tooth, clockwise from 12 o'clock.
    phase: f64,
    /// Its text stands above the chain.
    is_above: bool,
}

/// The chain with the small cogs' rolling radius 1, going up and down at `slant` degrees.
fn chain(f: &Figure, slant: f64) -> Vec<Cog> {
    let n = f.parts().len();
    let (sin, cos) = slant.to_radians().sin_cos();
    let out = pulled(f);
    let mut cogs: Vec<Cog> = Vec::new();
    for i in 0..n {
        let teeth = if i == 0 && f.choice("size", 0) == 1 {
            BIG
        } else {
            TEETH
        };
        let radius = teeth as f64 / TEETH as f64;
        let is_above = i % 2 == 1;
        let (at, phase) = match cogs.last() {
            None => ((0.0, 0.0), 0.0),
            Some(last) => {
                let apart = last.radius + radius;
                let up = if is_above { -1.0 } else { 1.0 };
                let at = (last.at.0 + apart * cos, last.at.1 + up * apart * sin);
                // Where the line of the two middles meets the last cog: a tooth there needs a gap here.
                let toward = (at.0 - last.at.0).atan2(last.at.1 - at.1).to_degrees();
                let part = ((toward - last.phase) * last.teeth as f64 / 360.0).rem_euclid(1.0);
                let pitch = 360.0 / teeth as f64;
                (at, toward + 180.0 - pitch * (0.5 - part))
            }
        };
        cogs.push(Cog {
            at,
            radius,
            teeth,
            phase,
            is_above,
        });
    }
    // Moved only after the phases are set: the others keep their teeth.
    if let Some(cog) = out.and_then(|i| cogs.get_mut(i)) {
        cog.at.1 += if cog.is_above { -PULL } else { PULL };
    }
    cogs
}

fn around(cogs: &[Cog]) -> Frame {
    let edge = |of: fn(&Cog) -> f64, way: f64| {
        cogs.iter()
            .map(|c| way * (of(c) + way * (c.radius + ADDENDUM)))
            .fold(f64::MIN, f64::max)
            * way
    };
    let (left, right) = (edge(|c| c.at.0, -1.0), edge(|c| c.at.0, 1.0));
    let (top, bottom) = (edge(|c| c.at.1, -1.0), edge(|c| c.at.1, 1.0));
    Frame {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// The chain as large as the board takes it, in the middle of it. Gives it with the radius of a small cog.
fn laid(f: &Figure, board: Frame) -> (Vec<Cog>, f64) {
    let size = |slant: f64| {
        let frame = around(&chain(f, slant));
        (board.width / frame.width)
            .min(board.height / frame.height)
            .min(96.0)
    };
    // The largest cogs; among equals the gentle zigzag.
    let score = |slant: f64| size(slant) * (1.0 - (slant - 32.0).abs() / 1000.0);
    let slant = (25..=50)
        .map(f64::from)
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))
        .unwrap_or(32.0);
    let mut cogs = chain(f, slant);
    let unit = size(slant);
    let frame = around(&cogs);
    let middle = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
    for cog in &mut cogs {
        cog.at = (
            board.x + board.width / 2.0 + (cog.at.0 - middle.0) * unit,
            board.y + board.height / 2.0 + (cog.at.1 - middle.1) * unit,
        );
    }
    (cogs, unit)
}

fn outline(cog: Cog, unit: f64) -> Outline {
    let pitch = 360.0 / cog.teeth as f64;
    let rolling = cog.radius * unit;
    let (tip, root) = (rolling + ADDENDUM * unit, rolling - DEDENDUM * unit);
    let tooth = [
        (-0.32, root),
        (-0.22, rolling),
        (-0.13, tip),
        (0.0, tip),
        (0.13, tip),
        (0.22, rolling),
        (0.32, root),
        (0.5, root),
    ];
    let points: Vec<Point> = (0..cog.teeth)
        .flat_map(|i| {
            tooth.map(|(share, radius)| {
                polar(cog.at, radius, cog.phase + pitch * (i as f64 + share))
            })
        })
        .collect();
    closed(&points)
}

/// Where the upright line through the middle leaves the cog, above or below.
fn rim(outline: &Outline, x: f64, is_above: bool) -> f64 {
    let points = polygon(outline);
    let heights = (0..points.len()).filter_map(|i| {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        ((a.0 <= x) != (b.0 <= x)).then(|| a.1 + (x - a.0) / (b.0 - a.0) * (b.1 - a.1))
    });
    if is_above {
        heights.fold(f64::MAX, f64::min)
    } else {
        heights.fold(f64::MIN, f64::max)
    }
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let texts = f.choice("texts", BOTH);
    let any_text = f.parts().iter().any(|&row| !f.cell(row, 1).is_empty());
    let has_sides = texts == BESIDE || (texts == BOTH && any_text);
    let (spots, is_short) = draw(f, area, colors, texts, has_sides);
    // Something did not fit inside: the cogs make room for the texts.
    if is_short && !has_sides {
        draw(f, area, colors, texts, true).0
    } else {
        spots
    }
}

/// From the chain to the texts above and below it.
const LEAD: f64 = 12.0;

/// True when a text has to go above or below.
fn draw(f: &Figure, area: Frame, colors: Colors, texts: i32, has_sides: bool) -> (Vec<Spot>, bool) {
    let parts = f.parts();
    let tones = tones(colors);
    let band = if has_sides {
        (area.height * 0.18).clamp(34.0, 66.0)
    } else {
        0.0
    };
    let board = Frame {
        y: area.y + band,
        height: area.height - 2.0 * band,
        ..area
    };
    let (cogs, unit) = laid(f, board);
    let out = pulled(f);
    let (mut shapes, mut spaces, mut fills) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (&row, &cog)) in parts.iter().zip(&cogs).enumerate() {
        let fill = if out == Some(i) {
            tones.pulled
        } else {
            tones.part
        };
        shapes.push(Spot {
            name: format!("Part {}", i + 1),
            row: Some(row),
            role: Role::Part,
            own: if out == Some(i) { fill } else { deep(colors) },
            state: State::Usual,
            outline: outline(cog, unit),
            fill: Some(fill),
            line: None,
            turn: 0.0,
            joint: Some(0.0),
            gradient: None,
            text: None,
        });
        fills.push(fill);
        let root = (cog.radius - DEDENDUM) * unit;
        spaces.push(Space::Round(cog.at, root - (root / 16.0).min(4.0)));
    }
    let filled = fill_parts(f, colors, &spaces, &fills, texts);
    let listed: Vec<usize> = (0..parts.len())
        .filter(|&i| {
            let (name, text) = (
                !f.cell(parts[i], 0).is_empty(),
                !f.cell(parts[i], 1).is_empty(),
            );
            if filled.has_names {
                text && !filled.has_texts
            } else {
                name || text
            }
        })
        .collect();
    let chosen = out.map(|i| parts[i]);
    if !has_sides {
        let is_short = !listed.is_empty();
        shapes.extend(filled.spots);
        mark_part(f, &mut shapes, chosen);
        return (shapes, is_short);
    }
    let sides = sides(f, colors, &tones, area, &cogs, &shapes, &listed);
    shapes.extend(filled.spots);
    shapes.extend(sides);
    mark_part(f, &mut shapes, chosen);
    (shapes, false)
}

/// Name and text above or below each cog, all above at one height and all below at another, each with an upright line.
fn sides(
    f: &Figure,
    colors: Colors,
    tones: &Tones,
    area: Frame,
    cogs: &[Cog],
    shapes: &[Spot],
    listed: &[usize],
) -> Vec<Spot> {
    const SIZES: [(f64, f64); 5] = [
        (13.0, 12.0),
        (12.0, 11.0),
        (11.0, 10.0),
        (10.0, 9.0),
        (9.0, 9.0),
    ];
    let parts = f.parts();
    let frames: Vec<Frame> = shapes.iter().map(|s| super::frame_of(&s.outline)).collect();
    let top = frames.iter().map(|f| f.y).fold(f64::MAX, f64::min) - LEAD;
    let bottom = frames
        .iter()
        .map(|f| f.y + f.height)
        .fold(f64::MIN, f64::max)
        + LEAD;
    // As wide as the next cog on the same side and the edges of the area allow.
    let mut width: f64 = 220.0;
    for (i, a) in cogs.iter().enumerate() {
        width = width.min(2.0 * (a.at.0 - area.x).min(area.x + area.width - a.at.0));
        if let Some(b) = cogs.get(i + 2) {
            width = width.min(b.at.0 - a.at.0 - 10.0);
        }
    }
    let high = |is_above: bool| {
        if is_above {
            top - area.y
        } else {
            area.y + area.height - bottom
        }
    };
    let entry = |i: usize, (name_pt, text_pt): (f64, f64)| {
        let mut p = paragraphs(f, parts[i], 0, name_pt, tones.deep);
        p.extend(paragraphs(f, parts[i], 1, text_pt, tones.ink));
        p
    };
    let fits = |p: &[Paragraph], i: usize| {
        height_of(p, width) <= high(cogs[i].is_above) && super::draw::longest_word(p) <= width
    };
    let size = SIZES
        .into_iter()
        .find(|&size| listed.iter().all(|&i| fits(&entry(i, size), i)))
        .unwrap_or((9.0, 9.0));
    let (mut lines, mut dots, mut out) = (Vec::new(), Vec::new(), Vec::new());
    for &i in listed {
        let (cog, row) = (cogs[i], parts[i]);
        let mut p = entry(i, size);
        // lean: a text too long for its place even at 9 pt loses its last phrases, and then lines of the name.
        while p.len() > 1 && height_of(&p, width) > high(cog.is_above) {
            p.pop();
        }
        let height = height_of(&p, width).min(high(cog.is_above));
        let room = Frame {
            x: cog.at.0 - width / 2.0,
            y: if cog.is_above { top - height } else { bottom },
            width,
            height,
        };
        let name = format!("Part {} text", i + 1);
        let mut spot = label(name, Some(row), room, Side::Middle, 0.0, p);
        if let Some(text) = &mut spot.text {
            text.stand = if cog.is_above {
                Stand::Bottom
            } else {
                Stand::Top
            };
        }
        out.push(spot);
        let start = (cog.at.0, rim(&shapes[i].outline, cog.at.0, cog.is_above));
        let end = (
            cog.at.0,
            if cog.is_above {
                top + 3.0
            } else {
                bottom - 3.0
            },
        );
        let line_rgb = tones.deep;
        let line = |rgb, weight_pt| Line {
            rgb,
            weight_pt,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        };
        lines.push(Spot {
            name: format!("Part {} line", i + 1),
            row: Some(row),
            role: Role::Line,
            own: line_rgb,
            state: State::Usual,
            outline: open(&[start, end]),
            fill: None,
            line: Some(line(line_rgb, 1.0)),
            turn: 0.0,
            joint: None,
            gradient: None,
            text: None,
        });
        let dot = Frame {
            x: start.0 - 3.0,
            y: start.1 - 3.0,
            width: 6.0,
            height: 6.0,
        };
        dots.push(Spot {
            name: format!("Part {} dot", i + 1),
            row: Some(row),
            role: Role::Mark,
            own: line_rgb,
            state: State::Usual,
            outline: Outline::Oval(dot),
            fill: Some(line_rgb),
            line: Some(line(colors.ground, 1.0)),
            turn: 0.0,
            joint: None,
            gradient: None,
            text: None,
        });
    }
    lines.into_iter().chain(dots).chain(out).collect()
}
