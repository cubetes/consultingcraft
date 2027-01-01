//! Overlaps: two to four circles, with every region a shape of its own in the mix of their colors, so that no shape needs
//! to be seen through.

use super::common::{paragraphs, words};
use super::draw::{
    arc, height_of, hues, label, line_to, longest_word, on, open, polar, width_of, TO_TEXT,
};
use super::meters::{even, SIZES};
use super::{
    Choice, Colors, End, Family, Figure, Frame, Hooks, Kind, Line, Outline, Paragraph, Point, Role,
    Row, Side, Source, Spot, Stand, State, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static OVERLAPS: Kind = Kind {
    name: "Overlaps",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "circle",
    levels: 0,
    parts: (2, 4),
    words: &[
        "o12", "o13", "o14", "o23", "o24", "o34", "o123", "o124", "o134", "o234", "o1234",
    ],
    start,
    choices,
    plan,
    hooks: Hooks { settle, ..USUAL },
};

fn start() -> Figure {
    let rows = [
        ("Desirable", "People want it"),
        ("Feasible", "We can build it"),
        ("Viable", "It pays for itself"),
    ];
    let words = [
        ("o12", "Test the price"),
        ("o13", "Build the skill"),
        ("o23", "Test demand"),
        ("o123", "Invest here"),
    ];
    Figure {
        family: Family::Overlaps,
        rows: rows
            .iter()
            .map(|&(name, text)| Row {
                cells: vec![name.into(), text.into()],
                ..Row::default()
            })
            .collect(),
        choices: BTreeMap::new(),
        words: words.iter().map(|&(id, w)| (id.into(), w.into())).collect(),
    }
}

/// The overlaps that have a text of their own, each by its circles. With four, those of three are only slivers
/// between the others, and two opposite circles never meet alone.
fn fields(n: usize) -> &'static [&'static str] {
    match n {
        2 => &["o12"],
        3 => &["o12", "o13", "o23", "o123"],
        4 => &["o12", "o23", "o34", "o14", "o1234"],
        _ => &[],
    }
}

/// The texts of the overlaps go where their circles go. Those of a circle that is gone go too.
fn settle(f: &mut Figure, was: &[Option<usize>], at: usize) -> usize {
    // A pasted list has no row from before: the texts stay where they are.
    if was.iter().all(Option::is_none) {
        return at;
    }
    let now = |old: u32| was.iter().position(|&w| w == Some(old as usize - 1));
    f.words = std::mem::take(&mut f.words)
        .into_iter()
        .filter_map(|(id, text)| {
            let mut places = id[1..]
                .chars()
                .map(|c| c.to_digit(10).and_then(now))
                .collect::<Option<Vec<usize>>>()?;
            places.sort_unstable();
            let digits: String = places.iter().map(|p| (p + 1).to_string()).collect();
            Some((format!("o{digits}"), text))
        })
        .collect();
    at
}

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let parts = f.parts();
    let name = |c: char| {
        let n = c.to_digit(10).unwrap_or(1) as usize;
        let cell = parts.get(n - 1).map_or("", |&row| f.cell(row, 0));
        match cell.split('\n').next() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("Circle {n}"),
        }
    };
    fields(parts.len())
        .iter()
        .map(|&id| {
            let circles: Vec<char> = id[1..].chars().collect();
            let label = match circles[..] {
                [a, b] => format!("{} and {}", name(a), name(b)),
                [_, _, _] => "All three".into(),
                _ => "All four".into(),
            };
            words(f, id, label)
        })
        .collect()
}

/// Where the circles stand, around the middle, in radii.
fn places(n: usize) -> &'static [Point] {
    match n {
        2 => &[(-0.6, 0.0), (0.6, 0.0)],
        // 0.664 from the middle at 12, 4 and 8 o'clock.
        3 => &[(0.0, -0.664), (0.575, 0.332), (-0.575, 0.332)],
        // A cross: 12, 3, 6 and 9 o'clock.
        _ => &[(0.0, -0.75), (0.75, 0.0), (0.0, 0.75), (-0.75, 0.0)],
    }
}

/// Half the width and half the height of the circles together, in radii.
fn reach(n: usize) -> Point {
    places(n).iter().fold((0.0, 0.0), |(w, h), p| {
        (f64::max(w, p.0.abs() + 1.0), f64::max(h, p.1.abs() + 1.0))
    })
}

/// A piece of a circle's edge, walked with its region on the right.
#[derive(Clone, Copy)]
struct Edge {
    center: Point,
    from: f64,
    to: f64,
}

/// The regions of circles of one radius, each by the circles it lies in, with its closed outline.
fn regions(centers: &[Point], r: f64) -> BTreeMap<u32, Outline> {
    let mut edges: BTreeMap<u32, Vec<Edge>> = BTreeMap::new();
    for (i, &c) in centers.iter().enumerate() {
        let mut cuts: Vec<f64> = centers
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != i)
            .flat_map(|(_, &o)| {
                let (dx, dy) = (o.0 - c.0, o.1 - c.1);
                let apart = dx.hypot(dy);
                let to_other = dx.atan2(-dy).to_degrees();
                let half = (apart / 2.0 / r).acos().to_degrees();
                let cuts = [to_other - half, to_other + half].map(|a| a.rem_euclid(360.0));
                cuts.into_iter().filter(move |_| apart < 2.0 * r)
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for (k, &from) in cuts.iter().enumerate() {
            let to = match cuts.get(k + 1) {
                Some(&next) => next,
                None => cuts[0] + 360.0,
            };
            let mid = polar(c, r, (from + to) / 2.0);
            let others: u32 = (0..centers.len())
                .filter(|&j| j != i && (mid.0 - centers[j].0).hypot(mid.1 - centers[j].1) < r)
                .fold(0, |mask, j| mask | 1 << j);
            edges.entry(others | 1 << i).or_default().push(Edge {
                center: c,
                from,
                to,
            });
            if others != 0 {
                edges.entry(others).or_default().push(Edge {
                    center: c,
                    from: to,
                    to: from,
                });
            }
        }
    }
    edges
        .into_iter()
        .map(|(mask, mut left)| {
            let mut next = left.remove(0);
            let mut steps = vec![line_to(polar(next.center, r, next.from))];
            loop {
                steps.extend(arc(next.center, r, next.from, next.to));
                let end = polar(next.center, r, next.to);
                let follows = left.iter().position(|e| {
                    let start = polar(e.center, r, e.from);
                    (start.0 - end.0).hypot(start.1 - end.1) < 0.01
                });
                match follows {
                    Some(at) => next = left.remove(at),
                    None => break,
                }
            }
            let outline = Outline::Path {
                steps,
                is_closed: true,
            };
            (mask, outline)
        })
        .collect()
}

/// "12" for the circles 1 and 2.
fn digits(mask: u32) -> String {
    (0..4)
        .filter(|i| mask & 1 << i != 0)
        .map(|i| (i + 1).to_string())
        .collect()
}

/// Where a horizontal line runs inside the polygon.
fn spans(polygon: &[Point], y: f64) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = (0..polygon.len())
        .filter_map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            ((a.1 <= y) != (b.1 <= y)).then(|| a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0))
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

/// A region that has to hold an upright text.
struct Region {
    polygon: Vec<Point>,
    frame: Frame,
    /// Of its area.
    middle: Point,
}

impl Region {
    fn new(outline: &Outline) -> Region {
        let polygon = super::draw::polygon(outline);
        let (mut twice, mut x, mut y) = (0.0, 0.0, 0.0);
        for (i, a) in polygon.iter().enumerate() {
            let b = polygon[(i + 1) % polygon.len()];
            let cross = a.0 * b.1 - b.0 * a.1;
            twice += cross;
            x += (a.0 + b.0) * cross;
            y += (a.1 + b.1) * cross;
        }
        Region {
            frame: super::frame_of(outline),
            middle: (x / (3.0 * twice), y / (3.0 * twice)),
            polygon,
        }
    }

    /// An upright room of this size inside the region, with a little air, as near to its middle as it goes.
    fn holds(&self, width: f64, height: f64) -> Option<Frame> {
        let (air_x, air_y) = (2.0, 1.0);
        let (wide, high) = (width + 2.0 * air_x, height + 2.0 * air_y);
        let mut best: Option<(f64, Frame)> = None;
        let mut top = self.frame.y;
        while top + high <= self.frame.y + self.frame.height {
            let mut open = vec![(f64::MIN, f64::MAX)];
            let rows = (high / 3.0).ceil();
            for k in 0..=rows as usize {
                let y = top + high * k as f64 / rows;
                let line = spans(&self.polygon, y);
                open = open
                    .iter()
                    .flat_map(|a| line.iter().map(move |b| (a.0.max(b.0), a.1.min(b.1))))
                    .filter(|s| s.1 - s.0 >= wide)
                    .collect();
                if open.is_empty() {
                    break;
                }
            }
            for (from, to) in open {
                let x = self.middle.0.clamp(from + wide / 2.0, to - wide / 2.0);
                let y = top + high / 2.0;
                let off = (x - self.middle.0).hypot(y - self.middle.1);
                if best.is_none_or(|(least, _)| off < least) {
                    let room = Frame {
                        x: x - width / 2.0,
                        y: y - height / 2.0,
                        width,
                        height,
                    };
                    best = Some((off, room));
                }
            }
            top += 3.0;
        }
        best.map(|b| b.1)
    }

    /// The room for a text, in as few lines as the region allows and then in even ones.
    fn room(&self, paragraphs: &[Paragraph]) -> Option<Frame> {
        let natural = paragraphs
            .iter()
            .map(|p| width_of(&p.text, p.size_pt, p.is_strong))
            .fold(0.0, f64::max);
        let least = longest_word(paragraphs) + 1.0;
        let mut width = (natural + 1.0).min(self.frame.width - 8.0);
        while width >= least {
            let width_even = even(paragraphs, width);
            let height = height_of(paragraphs, width_even) + 2.0;
            if let Some(room) = self.holds(width_even, height) {
                return Some(room);
            }
            width = width_even - 6.0;
        }
        None
    }
}

/// Where the line to a circle's name leaves it, and on which side the name stands.
fn outwards(n: usize) -> &'static [(f64, f64)] {
    match n {
        2 => &[(270.0, -1.0), (90.0, 1.0)],
        3 => &[(60.0, 1.0), (100.0, 1.0), (260.0, -1.0)],
        _ => &[(60.0, 1.0), (90.0, 1.0), (240.0, -1.0), (270.0, -1.0)],
    }
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let style = colors.style;
    let ground = colors.ground;
    let ink = readable_on(style.ink, ground);
    let parts = f.parts();
    let n = parts.len();
    if !(2..=4).contains(&n) {
        return Vec::new();
    }
    let middle = (area.x + area.width / 2.0, area.y + area.height / 2.0);
    let reach = reach(n);
    let circles = |r: f64| {
        let centers: Vec<Point> = places(n)
            .iter()
            .map(|p| (middle.0 + p.0 * r, middle.1 + p.1 * r))
            .collect();
        let shapes = regions(&centers, r);
        (centers, shapes)
    };
    let sizes: Vec<(f64, f64)> = SIZES
        .into_iter()
        .filter(|s| s.0 >= 10.0 || area.width < 600.0)
        .collect();
    let smallest = sizes[sizes.len() - 1];
    let named = |row: usize, s: (f64, f64), name: u32, text: u32| {
        let mut out = paragraphs(f, row, 0, s.0, name);
        out.extend(paragraphs(f, row, 1, s.1, text));
        out
    };
    let hues = hues(style, ground);
    let average_of = |mask: u32| {
        let chosen: Vec<u32> = (0..n)
            .filter(|i| mask & 1 << i != 0)
            .map(|i| hues[i % hues.len()])
            .collect();
        [16, 8, 0].iter().fold(0, |out, shift| {
            let sum: u32 = chosen.iter().map(|c| c >> shift & 0xFF).sum();
            out | (sum / chosen.len() as u32) << shift
        })
    };
    let fill_of = |mask: u32| {
        let share = [80, 63, 50, 38][mask.count_ones() as usize - 1];
        mix(average_of(mask), ground, share)
    };

    // Names stand in the circles when all of them fit there at a good size, or else all beside.
    let full = (area.width / 2.0 / reach.0).min(area.height / 2.0 / reach.1);
    let (centers, shapes) = circles(full);
    let is_small = area.width < 600.0;
    let in_circles = |s: (f64, f64), with_texts: bool| {
        let rooms: Option<Vec<(Vec<Paragraph>, Frame)>> = (0..n)
            .map(|i| {
                let fill = fill_of(1 << i);
                let mut paragraphs = named(parts[i], s, on(fill), on(fill));
                if !with_texts {
                    paragraphs.truncate(1);
                }
                let room = Region::new(&shapes[&(1 << i)]).room(&paragraphs)?;
                Some((paragraphs, room))
            })
            .collect();
        rooms.map(|rooms| (s, rooms))
    };
    let good = |s: &&(f64, f64)| is_small || s.0 >= 12.0;
    let inside = sizes
        .iter()
        .filter(good)
        .find_map(|&s| in_circles(s, true))
        // A small figure keeps its size: better the names alone than circles too small for their overlaps.
        .or_else(|| {
            let alone = sizes.iter().find_map(|&s| in_circles(s, false));
            alone.filter(|_| is_small)
        });
    // No wider than the longest line beside needs, so that the circles stay large.
    let longest = parts
        .iter()
        .flat_map(|&row| named(row, sizes[0], 0, 0))
        .map(|p| width_of(&p.text, p.size_pt, p.is_strong) + 2.0)
        .fold(0.0, f64::max);
    let column = longest.min(area.width * 0.27).min(210.0);
    let (r, centers, shapes) = if inside.is_some() {
        (full, centers, shapes)
    } else {
        let r = ((area.width / 2.0 - column - TO_TEXT / 2.0) / reach.0)
            .min(area.height / 2.0 / reach.1);
        let (centers, shapes) = circles(r);
        (r, centers, shapes)
    };

    let mut fills = Vec::new();
    for (&mask, outline) in &shapes {
        let alone = mask.is_power_of_two();
        let row = alone.then(|| parts[mask.trailing_zeros() as usize]);
        fills.push(Spot {
            name: match row {
                Some(_) => format!("Part {}", mask.trailing_zeros() + 1),
                None => format!("Overlap {}", digits(mask)),
            },
            row,
            role: Role::Area,
            own: average_of(mask),
            state: State::Usual,
            outline: outline.clone(),
            fill: Some(fill_of(mask)),
            // A hairline of the slide between the regions.
            line: Some(Line {
                rgb: ground,
                weight_pt: 1.5,
                is_dashed: false,
                ends: [End::Plain; 2],
                clear: 0.0,
            }),
            turn: 0.0,
            joint: None,
            gradient: None,
            text: None,
        });
    }

    // All texts of the overlaps have one size, the largest at which the most of them fit.
    let written: Vec<(u32, &str, Region)> = fields(n)
        .iter()
        .filter(|id| !f.words(id).trim().is_empty())
        .filter_map(|&id| {
            let mask = id[1..]
                .chars()
                .filter_map(|c| c.to_digit(10))
                .fold(0, |m, c| m | 1 << (c - 1));
            Some((mask, id, Region::new(shapes.get(&mask)?)))
        })
        .collect();
    let laid = |size_pt: f64| -> Vec<(u32, Vec<Paragraph>, Option<Frame>)> {
        written
            .iter()
            .map(|(mask, id, region)| {
                let rgb = on(fill_of(*mask));
                let paragraphs: Vec<Paragraph> = f
                    .words(id)
                    .split('\n')
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(|line| Paragraph {
                        text: line.into(),
                        size_pt,
                        rgb,
                        is_strong: mask.count_ones() as usize == n,
                        source: Some(Source::Words(id.to_string())),
                    })
                    .collect();
                let room = region.room(&paragraphs);
                (*mask, paragraphs, room)
            })
            .collect()
    };
    let mut overlap_texts = Vec::new();
    for s in &sizes {
        overlap_texts = laid(s.1);
        if overlap_texts.iter().all(|t| t.2.is_some()) {
            break;
        }
    }
    let mut texts = Vec::new();
    // lean: a text too long for its region even at the smallest size is not shown, and stays in the panel. Give it a
    // line to the side if that happens in use.
    for (mask, paragraphs, room) in overlap_texts {
        let Some(room) = room else { continue };
        let name = format!("Overlap {} words", digits(mask));
        texts.push(label(name, None, room, Side::Middle, 0.0, paragraphs));
    }

    let mut lines = Vec::new();
    let mut dots = Vec::new();
    if let Some((_, rooms)) = inside {
        for (i, (paragraphs, room)) in rooms.into_iter().enumerate() {
            let name = format!("Part {} name", i + 1);
            texts.push(label(
                name,
                Some(parts[i]),
                room,
                Side::Middle,
                0.0,
                paragraphs,
            ));
        }
    } else {
        // Two names never stand closer above each other than their circles.
        let most = r * 0.95;
        let width = |side: f64| {
            let edge = middle.0 + side * (reach.0 * r + TO_TEXT / 2.0);
            let free = if side > 0.0 {
                area.x + area.width - edge
            } else {
                edge - area.x
            };
            (edge, free.min(column.max(150.0) + 40.0))
        };
        let fits = |s| {
            (0..n).all(|i| {
                let paragraphs = named(parts[i], s, 0, 0);
                let room = width(outwards(n)[i].1).1;
                longest_word(&paragraphs) <= room && height_of(&paragraphs, room) <= most
            })
        };
        let size = sizes.iter().copied().find(|&s| fits(s)).unwrap_or(smallest);
        for (i, &(angle, side)) in outwards(n).iter().enumerate() {
            let row = parts[i];
            let mut paragraphs = named(row, size, ink, readable_on(style.soft, ground));
            let (edge, room_width) = width(side);
            while paragraphs.len() > 1 && height_of(&paragraphs, room_width) > most {
                paragraphs.pop();
            }
            if paragraphs.is_empty() {
                continue;
            }
            let wide = even(&paragraphs, room_width);
            let high = height_of(&paragraphs, wide).min(most);
            let from = polar(centers[i], r, angle);
            let y = from.1.clamp(
                area.y + high / 2.0 + 1.0,
                area.y + area.height - high / 2.0 - 1.0,
            );
            let hue = readable_on(hues[i % hues.len()], ground);
            lines.push(Spot {
                name: format!("Part {} line", i + 1),
                row: Some(row),
                role: Role::Line,
                own: hue,
                state: State::Usual,
                outline: open(&[from, (edge - side * 4.0, from.1)]),
                fill: None,
                line: Some(Line {
                    rgb: hue,
                    weight_pt: 1.0,
                    is_dashed: false,
                    ends: [End::Plain; 2],
                    clear: 0.0,
                }),
                turn: 0.0,
                joint: None,
                gradient: None,
                text: None,
            });
            dots.push(Spot {
                name: format!("Part {} dot", i + 1),
                row: Some(row),
                role: Role::Mark,
                own: hue,
                state: State::Usual,
                outline: Outline::Oval(Frame {
                    x: from.0 - 3.0,
                    y: from.1 - 3.0,
                    width: 6.0,
                    height: 6.0,
                }),
                fill: Some(hue),
                line: Some(Line {
                    rgb: ground,
                    weight_pt: 1.0,
                    is_dashed: false,
                    ends: [End::Plain; 2],
                    clear: 0.0,
                }),
                turn: 0.0,
                joint: None,
                gradient: None,
                text: None,
            });
            let room = Frame {
                x: if side > 0.0 { edge } else { edge - wide },
                y: y - high / 2.0 - 1.0,
                width: wide,
                height: high + 2.0,
            };
            let text_side = if side > 0.0 { Side::Left } else { Side::Right };
            let name = format!("Part {} name", i + 1);
            let mut spot = label(name, Some(row), room, text_side, 0.0, paragraphs);
            if let Some(text) = &mut spot.text {
                text.stand = Stand::Middle;
            }
            texts.push(spot);
        }
    }
    fills.extend(lines);
    fills.extend(dots);
    fills.extend(texts);
    fills
}
