//! What the panel shows beside the list: where each choice belongs, and pictures of the figure as small as an icon.

use super::draw::{frame_of, lines_of, polygon, steps_of, width_of};
use super::make::area;
use super::{
    Choice, Colors, Control, Edit, Family, Figure, Frame, Outline, Paragraph, Point, Side, Spot,
    Text,
};
use serde::Serialize;

/// The part of the panel that a choice stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// As pictures.
    Looks,
    /// Below the pictures.
    Below,
    /// With the icons.
    Icons,
    More,
}

/// One closed path in one color. Its steps are those of an icon, in a box of 960 x 540.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SmallShape {
    pub rgb: u32,
    pub steps: Vec<[i32; 6]>,
}

const BOX: (f64, f64) = (960.0, 540.0);
/// A picture is shown about 64 pt wide: a point that is off by less is not seen, and a thinner line neither.
const UNSEEN: f64 = 4.0;
const THINNEST: f64 = 8.0;
/// A finer edge is left out where the fill is not that of the slide. The pieces of a jigsaw are only told apart by theirs.
const EDGE_PT: f64 = 2.0;

type Steps = Vec<[Point; 3]>;

impl Choice {
    pub fn place(&self, family: Family) -> Place {
        match (self.id, family) {
            ("icon_color", _) => Place::Icons,
            ("icons", _) | ("steps" | "low" | "high", Family::Meters) => Place::Below,
            ("shape" | "form" | "texts" | "colors" | "heads" | "side" | "size" | "spacing", _)
            | ("names" | "top" | "steps", _) => Place::Looks,
            _ => Place::More,
        }
    }
}

impl Figure {
    /// What each option of a `Pick` would make of the figure. Empty for any other choice.
    // lean: always in Plain, as no style shows at this size; take `drawn` if one ever does.
    pub fn pictures(&self, choice: &Choice, area: Frame, colors: Colors) -> Vec<Vec<SmallShape>> {
        let Control::Pick { options, .. } = &choice.control else {
            return Vec::new();
        };
        let picture = |value| {
            let mut other = self.clone();
            let id = choice.id.into();
            // What is on offer is not refused; if it were, the picture would show the figure as it is.
            let _ = other.apply(&Edit::Choose { id, value });
            small(&other.plan(area, colors), area, colors.ground)
        };
        (0..options.len() as i32).map(picture).collect()
    }
}

pub(super) fn small(spots: &[Spot], area: Frame, ground: u32) -> Vec<SmallShape> {
    let k = (BOX.0 / area.width).min(BOX.1 / area.height);
    let at = |p: Point| {
        (
            BOX.0 / 2.0 + (p.0 - area.x - area.width / 2.0) * k,
            BOX.1 / 2.0 + (p.1 - area.y - area.height / 2.0) * k,
        )
    };
    let mut shapes: Vec<(u32, Vec<Steps>)> = Vec::new();
    let mut add = |rgb: u32, steps: Steps, turned: &dyn Fn(Point) -> Point| {
        let steps = thinned(steps.into_iter().map(|step| step.map(|p| at(turned(p)))));
        if steps.len() < 3 {
            return;
        }
        match shapes.last_mut() {
            Some((last, all)) if *last == rgb => all.push(clockwise(steps)),
            _ => shapes.push((rgb, vec![clockwise(steps)])),
        }
    };
    for spot in spots {
        let frame = frame_of(&spot.outline);
        let (x, y) = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
        let (sin, cos) = spot.turn.to_radians().sin_cos();
        let turned = |p: Point| {
            let (dx, dy) = (p.0 - x, p.1 - y);
            (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
        };
        if let Some(rgb) = spot.fill {
            add(rgb, steps_of(&spot.outline), &turned);
        }
        let is_filled = spot.fill.is_some_and(|rgb| rgb != ground);
        if let Some(line) = spot
            .line
            .filter(|line| !is_filled || line.weight_pt >= EDGE_PT)
        {
            add(
                line.rgb,
                band(&spot.outline, line.weight_pt.max(THINNEST / k)),
                &turned,
            );
        }
        for (rgb, bar) in spot.text.iter().flat_map(bars) {
            add(rgb, steps_of(&bar), &turned);
        }
    }
    // Beside a figure on a dark slide the text is white, so the slide comes along.
    let (w, h) = (BOX.0 as i32, BOX.1 as i32);
    let slide = SmallShape {
        rgb: ground,
        steps: [(0, 0), (w, 0), (w, h), (0, h)]
            .map(|(x, y)| [x, y, x, y, x, y])
            .to_vec(),
    };
    let shape = |(rgb, all)| SmallShape {
        rgb,
        steps: joined(all),
    };
    std::iter::once(slide)
        .chain(shapes.into_iter().map(shape))
        .collect()
}

/// A bar for every line of a text, in its color.
fn bars(text: &Text) -> Vec<(u32, Outline)> {
    let room = text.room;
    let bar = |(top, line, paragraph): (f64, String, &Paragraph)| {
        let size = paragraph.size_pt;
        let width = width_of(&line, size, paragraph.is_strong).min(room.width);
        let free = match text.side {
            Side::Left => 0.0,
            Side::Middle => (room.width - width) / 2.0,
            Side::Right => room.width - width,
        };
        let frame = Frame {
            x: room.x + free,
            y: top + size * 0.3,
            width,
            height: size * 0.6,
        };
        (paragraph.rgb, Outline::Rounded { frame, radius: 0.0 })
    };
    lines_of(text).into_iter().map(bar).collect()
}

/// A line as a shape: along one side of it and back along the other.
fn band(outline: &Outline, width: f64) -> Steps {
    let mut points = polygon(outline);
    if !matches!(
        outline,
        Outline::Path {
            is_closed: false,
            ..
        }
    ) {
        points.extend(points.first().copied());
    }
    points.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 0.01);
    let beside = |side: f64| -> Vec<Point> {
        (0..points.len())
            .map(|i| {
                let (a, b) = (
                    points[i.saturating_sub(1)],
                    points[(i + 1).min(points.len() - 1)],
                );
                let long = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
                let by = side * width / 2.0 / long;
                (
                    points[i].0 - (b.1 - a.1) * by,
                    points[i].1 + (b.0 - a.0) * by,
                )
            })
            .collect()
    };
    let back = beside(-1.0).into_iter().rev();
    beside(1.0)
        .into_iter()
        .chain(back)
        .map(|p| [p; 3])
        .collect()
}

/// How far a point is from the straight way between two others.
fn off(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9);
    let t = along.clamp(0.0, 1.0);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}

/// Without the points that make no difference.
fn thinned(steps: impl Iterator<Item = [Point; 3]>) -> Steps {
    let mut out: Steps = Vec::new();
    // The points since the last one that stays: so far a straight line runs close to all of them.
    let mut passed: Vec<Point> = Vec::new();
    for [a, b, to] in steps {
        let Some(&[_, _, kept]) = out.last() else {
            out.push([to; 3]);
            continue;
        };
        let from = passed.last().copied().unwrap_or(kept);
        let is_straight = off(a, from, to) < UNSEEN && off(b, from, to) < UNSEEN;
        if !is_straight || passed.iter().any(|&p| off(p, kept, to) >= UNSEEN) {
            out.extend(passed.last().map(|&p| [p; 3]));
            passed.clear();
        }
        if is_straight {
            passed.push(to);
        } else {
            out.push([a, b, to]);
        }
    }
    out.extend(passed.last().map(|&p| [p; 3]));
    out
}

/// All one way around, so that two of one color that overlap do not leave a hole.
fn clockwise(steps: Steps) -> Steps {
    let outline = Outline::Path {
        steps,
        is_closed: true,
    };
    let is_so = area(&polygon(&outline)) >= 0.0;
    let steps = steps_of(&outline);
    if is_so {
        return steps;
    }
    let ends = steps.iter().map(|s| s[2]).rev().skip(1);
    let back = steps.iter().rev().zip(ends).map(|(s, to)| {
        if s[0] == s[2] && s[1] == s[2] {
            [to; 3]
        } else {
            [s[1], s[0], to]
        }
    });
    steps
        .last()
        .map(|s| [s[2]; 3])
        .into_iter()
        .chain(back)
        .collect()
}

/// One path through all of them. The ways between them are walked there and back, so they have no width.
fn joined(all: Vec<Steps>) -> Vec<[i32; 6]> {
    let starts: Vec<[Point; 3]> = all
        .iter()
        .filter_map(|steps| steps.first().copied())
        .collect();
    let mut path = Steps::new();
    for (steps, start) in all.into_iter().zip(&starts) {
        path.extend(steps);
        path.push(*start);
    }
    // Back through the starts. The last one is reached already, and to the first one the path closes by itself.
    path.extend(starts.iter().rev().skip(1));
    path.pop();
    path.into_iter()
        .map(|[a, b, to]| [a.0, a.1, b.0, b.1, to.0, to.1].map(|v| v.round() as i32))
        .collect()
}
