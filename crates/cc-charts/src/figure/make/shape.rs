//! The corners of an outline and the gaps between parts.

use super::super::draw::{closed, polygon};
use super::super::{Frame, Outline, Point};

/// A turn this small, in degrees, is no corner.
const LEAST_TURN: f64 = 14.0;

/// One edge of a path: from, two handles, to. A straight one has its handles on the way.
#[derive(Clone, Copy)]
struct Edge {
    p: [Point; 4],
    is_straight: bool,
}

/// The outline with its edge moved out by `by` (in, when negative) and its corners rounded by `radius`, but for those
/// at the points of `sharp`.
pub(super) fn reshaped(outline: &Outline, by: f64, radius: f64, sharp: &[Point]) -> Outline {
    if by == 0.0 && radius == 0.0 {
        return outline.clone();
    }
    // About how thick the shape is, also when it bends: no edge moves in further than a sixth of it.
    let points = polygon(outline);
    let around: f64 = pairs(&points).map(|(a, b)| distance(a, b)).sum();
    let by = by.max(-area(&points).abs() / around.max(1e-9) / 3.0);
    let grown = |f: &Frame| Frame {
        x: f.x - by,
        y: f.y - by,
        width: f.width + 2.0 * by,
        height: f.height + 2.0 * by,
    };
    match outline {
        Outline::Rounded { .. } if !sharp.is_empty() => {
            reshaped(&closed(&points), by, radius, sharp)
        }
        Outline::Rounded { frame, radius: own } => {
            let frame = grown(frame);
            let radius = own.max(radius).min(frame.width.min(frame.height) / 2.0);
            Outline::Rounded { frame, radius }
        }
        Outline::Oval(frame) => Outline::Oval(grown(frame)),
        Outline::Path {
            steps,
            is_closed: true,
        } => {
            let mut edges = edges(steps);
            if edges.len() < 2 {
                return outline.clone();
            }
            let corners: Vec<Point> = edges.iter().map(|e| e.p[3]).collect();
            if by != 0.0 {
                edges = moved(&edges, by * area(&points).signum());
            }
            // Before the edges moved.
            let is_sharp = |i: usize| sharp.iter().any(|&p| distance(p, corners[i]) < 1.0);
            path(&edges, radius, is_sharp)
        }
        Outline::Path { .. } => outline.clone(),
    }
}

fn pairs(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(&a, &b)| (a, b))
}

/// Above 0 when the points go clockwise on the slide.
pub(in super::super) fn area(points: &[Point]) -> f64 {
    pairs(points)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum::<f64>()
        / 2.0
}

fn along(a: Point, b: Point, t: f64) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn distance(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn direction(a: Point, b: Point) -> Point {
    let long = distance(a, b).max(1e-9);
    ((b.0 - a.0) / long, (b.1 - a.1) / long)
}

impl Edge {
    fn line(a: Point, b: Point) -> Edge {
        Edge {
            p: [a, along(a, b, 1.0 / 3.0), along(a, b, 2.0 / 3.0), b],
            is_straight: true,
        }
    }

    /// The way it leaves its start.
    fn leaves(&self) -> Point {
        let [from, a, b, to] = self.p;
        let next = [a, b].into_iter().find(|&q| distance(from, q) > 0.01);
        direction(from, next.unwrap_or(to))
    }

    /// The way it reaches its end.
    fn arrives(&self) -> Point {
        let [from, a, b, to] = self.p;
        let last = [b, a].into_iter().find(|&q| distance(q, to) > 0.01);
        direction(last.unwrap_or(from), to)
    }

    fn length(&self) -> f64 {
        let at = |i: i32| self.between(f64::from(i) / 8.0, 1.0).p[0];
        (0..8).map(|i| distance(at(i), at(i + 1))).sum()
    }

    /// The part between two places on it, from 0 to 1.
    fn between(&self, from: f64, to: f64) -> Edge {
        // The blossom of the curve: de Casteljau with a place of its own for every round.
        let at = |t: [f64; 3]| {
            let mut p = self.p;
            for (round, t) in t.into_iter().enumerate() {
                for i in 0..3 - round {
                    p[i] = along(p[i], p[i + 1], t);
                }
            }
            p[0]
        };
        Edge {
            p: [
                at([from; 3]),
                at([from, from, to]),
                at([from, to, to]),
                at([to; 3]),
            ],
            ..*self
        }
    }
}

/// The edges of a closed path, the closing one too, without those of no length.
fn edges(steps: &[[Point; 3]]) -> Vec<Edge> {
    let Some(&[_, _, start]) = steps.first() else {
        return Vec::new();
    };
    let mut from = start;
    let mut out = Vec::new();
    for &[a, b, to] in steps[1..].iter().chain([&[start; 3]]) {
        if a == to && b == to {
            if distance(from, to) <= 0.02 {
                continue;
            }
            out.push(Edge::line(from, to));
        } else {
            out.push(Edge {
                p: [from, a, b, to],
                is_straight: false,
            });
        }
        from = to;
    }
    out
}

/// There and back on the same line, as between the two circles of a whole ring.
fn is_seam(edge: &Edge, edges: &[Edge]) -> bool {
    let [from, .., to] = edge.p;
    edge.is_straight
        && edges.iter().any(|other| {
            let [a, .., b] = other.p;
            other.is_straight && distance(from, b) < 0.01 && distance(to, a) < 0.01
        })
}

/// Every edge moved along its normal; `by` is above 0 for outward on a clockwise path. Right for small steps.
fn moved(edges: &[Edge], by: f64) -> Vec<Edge> {
    let seams: Vec<bool> = edges.iter().map(|e| is_seam(e, edges)).collect();
    let normal = |i: usize, way: Point| {
        if seams[i] {
            (0.0, 0.0)
        } else {
            (way.1, -way.0)
        }
    };
    let n = edges.len();
    // Where each edge starts now: on the middle line between it and the one before.
    let joints: Vec<Point> = (0..n)
        .map(|i| {
            let before = (i + n - 1) % n;
            let a = normal(before, edges[before].arrives());
            let b = normal(i, edges[i].leaves());
            let m = (1.0 + a.0 * b.0 + a.1 * b.1).max(0.23);
            let p = edges[i].p[0];
            (p.0 + (a.0 + b.0) / m * by, p.1 + (a.1 + b.1) / m * by)
        })
        .collect();
    (0..n)
        .map(|i| {
            let [from, a, b, to] = edges[i].p;
            let (p, q) = (joints[i], joints[(i + 1) % n]);
            if edges[i].is_straight {
                return Edge::line(p, q);
            }
            // The handles grow with the way between the ends, so the curve keeps its form.
            let f = (distance(p, q) / distance(from, to).max(0.01)).clamp(0.2, 3.0);
            Edge {
                p: [
                    p,
                    (p.0 + (a.0 - from.0) * f, p.1 + (a.1 - from.1) * f),
                    (q.0 + (b.0 - to.0) * f, q.1 + (b.1 - to.1) * f),
                    q,
                ],
                is_straight: false,
            }
        })
        .collect()
}

/// A closed path from the edges, with a curve in place of every corner. `is_sharp` asks for the one at the end of an edge.
fn path(edges: &[Edge], radius: f64, is_sharp: impl Fn(usize) -> bool) -> Outline {
    let n = edges.len();
    let lengths: Vec<f64> = edges.iter().map(Edge::length).collect();
    // For the corner at the end of each edge: how far back it starts, and how long its handles are.
    let corners: Vec<Option<(f64, f64)>> = (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            let (u, v) = (edges[i].arrives(), edges[j].leaves());
            let turn = (u.0 * v.0 + u.1 * v.1).clamp(-1.0, 1.0).acos();
            if turn < LEAST_TURN.to_radians()
                || is_sharp(i)
                || is_seam(&edges[i], edges)
                || is_seam(&edges[j], edges)
            {
                return None;
            }
            // A pointed corner keeps its point.
            let k = (turn / 2.0).tan();
            let back = (radius * k.min(1.0 / k))
                .min(0.45 * lengths[i])
                .min(0.45 * lengths[j]);
            (back > 0.3).then(|| (back, 4.0 / 3.0 * (turn / 4.0).tan() * back / k))
        })
        .collect();
    let cut: Vec<Edge> = (0..n)
        .map(|i| {
            let start = corners[(i + n - 1) % n].map_or(0.0, |c| c.0 / lengths[i]);
            let end = corners[i].map_or(0.0, |c| c.0 / lengths[i]);
            edges[i].between(start, 1.0 - end)
        })
        .collect();
    let mut steps = vec![[cut[0].p[0]; 3]];
    for (i, edge) in cut.iter().enumerate() {
        let [_, a, b, to] = edge.p;
        steps.push(if edge.is_straight {
            [to; 3]
        } else {
            [a, b, to]
        });
        if let Some((_, handle)) = corners[i] {
            let next = &cut[(i + 1) % n];
            let (u, v, end) = (edge.arrives(), next.leaves(), next.p[0]);
            steps.push([
                (to.0 + u.0 * handle, to.1 + u.1 * handle),
                (end.0 - v.0 * handle, end.1 - v.1 * handle),
                end,
            ]);
        }
    }
    Outline::Path {
        steps,
        is_closed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::draw::frame_of;
    use super::super::super::{Colors, Family, Row};
    use super::*;
    use crate::style::Look;

    fn square() -> Outline {
        super::super::super::draw::closed(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)])
    }

    fn near(a: Frame, b: [f64; 4]) -> bool {
        let a = [a.x, a.y, a.width, a.height];
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
    }

    #[test]
    fn nothing_asked_nothing_changed() {
        let frame = Frame {
            x: 1.0,
            y: 2.0,
            width: 30.0,
            height: 10.0,
        };
        for o in [
            square(),
            Outline::Oval(frame),
            Outline::Rounded {
                frame,
                radius: 20.0,
            },
        ] {
            assert_eq!(reshaped(&o, 0.0, 0.0, &[]), o);
        }
    }

    #[test]
    fn a_square_moves_by_what_was_asked() {
        let out = reshaped(&square(), 2.0, 0.0, &[]);
        assert!(near(frame_of(&out), [-2.0, -2.0, 104.0, 104.0]));
        let inward = reshaped(&square(), -2.0, 0.0, &[]);
        assert!(near(frame_of(&inward), [2.0, 2.0, 96.0, 96.0]));
    }

    #[test]
    fn a_corner_is_round() {
        let out = reshaped(&square(), 0.0, 8.0, &[]);
        let Outline::Path { steps, .. } = &out else {
            panic!("not a path");
        };
        assert_eq!(steps.len(), 9);
        for corner in [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)] {
            assert!(steps.iter().all(|s| distance(s[2], corner) > 1.0));
        }
        assert!(near(frame_of(&out), [0.0, 0.0, 100.0, 100.0]));
    }

    #[test]
    fn a_sharp_corner_stays() {
        let frame = Frame {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let square = Outline::Rounded { frame, radius: 0.0 };
        let out = reshaped(
            &square,
            0.0,
            8.0,
            &[(0.0, 100.0), (100.0, 100.0), (50.0, 100.0)],
        );
        let has = |p: Point| polygon(&out).iter().any(|q| distance(p, *q) < 0.01);
        assert!(has((0.0, 100.0)) && has((100.0, 100.0)));
        assert!(!has((0.0, 0.0)) && !has((100.0, 0.0)));
    }

    fn crosses(p: &[Point]) -> bool {
        let side = |a: Point, b: Point, c: Point| {
            let s = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if s.abs() < 1e-6 {
                0.0
            } else {
                s.signum()
            }
        };
        let edges: Vec<(Point, Point)> = pairs(p).collect();
        edges.iter().enumerate().any(|(i, &(a, b))| {
            edges[i + 1..].iter().any(|&(c, d)| {
                side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
            })
        })
    }

    fn off(p: Point, old: &[Point]) -> f64 {
        pairs(old)
            .map(|(a, b)| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let t = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12);
                distance(p, along(a, b, t.clamp(0.0, 1.0)))
            })
            .fold(f64::MAX, f64::min)
    }

    #[test]
    fn real_outlines_stay_whole() {
        let area_of_figure = Frame {
            x: 44.0,
            y: 110.0,
            width: 872.0,
            height: 390.0,
        };
        let style = Look::HOUSE.style();
        let colors = Colors {
            style,
            ground: style.ground,
        };
        let mut seen = Vec::new();
        let mut broken = Vec::new();
        for family in Family::ALL {
            let start = family.start();
            let parts: Vec<Row> = start
                .rows
                .iter()
                .filter(|r| r.level == 0)
                .cloned()
                .collect();
            let mut figures = vec![start.clone()];
            for n in [3, 6, 12] {
                let mut f = start.clone();
                let n = n.clamp(family.parts().0, family.parts().1);
                f.rows = parts.iter().cycle().take(n).cloned().collect();
                figures.push(f);
            }
            for spot in figures.iter().flat_map(|f| f.plan(area_of_figure, colors)) {
                let outline = spot.outline;
                if !matches!(
                    outline,
                    Outline::Path {
                        is_closed: true,
                        ..
                    }
                ) || seen.contains(&format!("{outline:?}"))
                {
                    continue;
                }
                seen.push(format!("{outline:?}"));
                let old = polygon(&outline);
                for by in [-1.5, 0.0, 3.5] {
                    for radius in [0.0, 3.0, 8.0] {
                        let new = polygon(&reshaped(&outline, by, radius, &[]));
                        let far = new.iter().map(|&p| off(p, &old)).fold(0.0, f64::max);
                        let fault = if crosses(&new) && !crosses(&old) {
                            "crosses"
                        } else if area(&new) * area(&old) <= 0.0 {
                            "turned over"
                        } else if far > by.abs() * 3.0 + radius + 0.01 {
                            "too far"
                        } else {
                            continue;
                        };
                        broken.push(format!(
                            "{family:?} {} by {by} radius {radius}: {fault}",
                            spot.name
                        ));
                    }
                }
            }
        }
        assert!(seen.len() > 50);
        assert!(broken.is_empty(), "{} {broken:#?}", broken.len());
    }
}
