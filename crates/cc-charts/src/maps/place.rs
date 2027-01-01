//! Where areas go that are not in their real place: sized by a number, or as tiles.
//! `docs/sketches/maps/kinds.mjs` is the same in the drawings that were picked.

use super::data::{turn, Area, Atlas, Point, Ring};
use std::collections::BTreeMap;

pub(crate) fn area_of(rings: &[Ring]) -> f64 {
    rings.iter().map(|r| turn(r).abs() / 2.0).sum()
}

pub(crate) fn centroid(rings: &[Ring]) -> Point {
    let (mut x, mut y, mut s) = (0.0, 0.0, 0.0);
    for r in rings {
        for (a, b) in (0..r.len()).map(|i| (r[(i + r.len() - 1) % r.len()], r[i])) {
            let c = a.0 * b.1 - b.0 * a.1;
            (x, y, s) = (x + (a.0 + b.0) * c, y + (a.1 + b.1) * c, s + c);
        }
    }
    (x / (3.0 * s), y / (3.0 * s))
}

/// The part of an area that is sized by its number.
pub(crate) fn near(area: &Area) -> &[Ring] {
    &area.rings[..area.near]
}

/// How far one shape has to move away from another (below zero: how far they are apart), and the direction.
type Push = Option<(f64, f64, f64)>;

/// Moves shapes apart until they are free of each other; neighbors on the ground stay close and on their side.
/// They start far apart and come together slowly, so nobody jumps over a neighbor.
fn settle(start: &[Point], weight: &[f64], friends: &[(usize, usize)], real: &[Point], rounds: usize, blow: f64, mut touch: impl FnMut(usize, usize, Point, bool, f64) -> Push) -> Vec<Point> {
    let n = start.len();
    let c = start.iter().fold((0.0, 0.0), |c, p| (c.0 + p.0 / n as f64, c.1 + p.1 / n as f64));
    let aim = |p: Point, k: f64| (c.0 + (p.0 - c.0) * k, c.1 + (p.1 - c.1) * k);
    let mut at: Vec<Point> = start.iter().map(|p| aim(*p, blow)).collect();
    let mut is_friend = vec![false; n * n];
    friends.iter().for_each(|(a, b)| is_friend[a * n + b] = true);
    // Two that lock into each other may need longer than planned.
    for round in 0..rounds * 3 / 2 {
        let t = round as f64 / rounds as f64;
        let is_last = t > 0.7;
        let mut worst = 0.0f64;
        for a in 0..n {
            for b in a + 1..n {
                let friend = is_friend[a * n + b];
                let light = weight[b] / (weight[a] + weight[b]);
                if friend && t < 0.85 {
                    // A neighbor more than half a radian off its side is turned back.
                    let (x, y) = (at[a].0 - at[b].0, at[a].1 - at[b].1);
                    let (u, v) = (real[a].0 - real[b].0, real[a].1 - real[b].1);
                    let off = (x * v - y * u).atan2(x * u + y * v);
                    let too = off.abs() - 0.5;
                    if too > 0.0 {
                        let k = off.signum() * too.min(0.8) * 0.09;
                        at[a] = (at[a].0 - y * k * light, at[a].1 + x * k * light);
                        at[b] = (at[b].0 + y * k * (1.0 - light), at[b].1 - x * k * (1.0 - light));
                    }
                }
                let Some((d, mut x, mut y)) = touch(a, b, (at[a].0 - at[b].0, at[a].1 - at[b].1), friend, t) else { continue };
                if is_last && d > 0.3 {
                    // Two shapes that lock into each other come free along the line between their middles.
                    let (u, v) = (at[a].0 - at[b].0, at[a].1 - at[b].1);
                    let far = u.hypot(v).max(1e-9);
                    (x, y) = (x + u / far * 0.9, y + v / far * 0.9);
                    let one = x.hypot(y).max(1e-9);
                    (x, y) = (x / one, y / one);
                }
                let share = if is_last { 0.5 } else { light };
                let go = if d > 0.0 { d * 0.55 } else if friend { d.max(-4.0) * 0.12 * (1.0 - t).max(0.0) } else { 0.0 };
                worst = worst.max(d);
                at[a] = (at[a].0 + x * go * share, at[a].1 + y * go * share);
                at[b] = (at[b].0 - x * go * (1.0 - share), at[b].1 - y * go * (1.0 - share));
            }
        }
        if t < 0.8 {
            let k = 1.0 + (blow - 1.0) * (1.0 - t / 0.55).max(0.0);
            let home = 0.06 * (1.0 - t / 0.7).max(0.04);
            for (p, s) in at.iter_mut().zip(start) {
                let to = aim(*s, k);
                *p = (p.0 + (to.0 - p.0) * home, p.1 + (to.1 - p.1) * home);
            }
        } else if worst < 0.03 {
            break;
        }
    }
    at
}

/// The middles of circles with these radii.
fn circles(mid: &[Point], radius: &[f64], friends: &[(usize, usize)], gap: f64, rounds: usize) -> Vec<Point> {
    let weight: Vec<f64> = radius.iter().map(|r| r * r).collect();
    settle(mid, &weight, friends, mid, rounds, 2.3, |a, b, (x, y), friend, _| {
        let need = radius[a] + radius[b] + gap;
        let d2 = x * x + y * y;
        if !friend && d2 > need * need {
            return None;
        }
        let d = d2.sqrt().max(1e-6);
        Some((need - d, x / d, y / d))
    })
}

/// A shape as it is pushed: a rough outline is enough for that.
struct Rough {
    points: Vec<Point>,
    sides: Vec<(Point, Point)>,
    bounds: [f64; 4],
}

impl Rough {
    /// One point every `coarse` points around the middle, without the islands that are smaller than such a step.
    fn new(rings: &[Ring], mid: Point, k: f64, coarse: f64) -> Self {
        let large: Vec<&Ring> = rings.iter().filter(|r| area_of(std::slice::from_ref(r)) * k * k > coarse * 0.2).collect();
        let used = if large.is_empty() { vec![&rings[0]] } else { large };
        let (mut points, mut sides, mut b) = (Vec::new(), Vec::new(), [f64::MAX, f64::MAX, f64::MIN, f64::MIN]);
        for ring in used {
            let mut own: Vec<Point> = Vec::new();
            for p in ring.iter().map(|p| ((p.0 - mid.0) * k, (p.1 - mid.1) * k)) {
                b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
                if own.last().is_none_or(|l: &Point| (l.0 - p.0).hypot(l.1 - p.1) > coarse) {
                    own.push(p);
                }
            }
            sides.extend((0..own.len()).map(|i| (own[(i + own.len() - 1) % own.len()], own[i])));
            points.extend(own);
        }
        Rough { points, sides, bounds: b }
    }
}

/// The point of `a` that lies deepest in `b`, or else nearest to it, when `a` stands at (x, y) from `b`.
fn deepest(a: &Rough, b: &Rough, (x, y): Point, reach: f64, sides: &mut Vec<(Point, Point)>) -> Push {
    let to = [b.bounds[0] - reach, b.bounds[1] - reach, b.bounds[2] + reach, b.bounds[3] + reach];
    let meets = |p: &Point| p.0 + x > to[0] && p.0 + x < to[2] && p.1 + y > to[1] && p.1 + y < to[3];
    let (top, bottom) = (a.bounds[1] + y - reach, a.bounds[3] + y + reach);
    let left = a.bounds[0] + x - reach;
    // Only sides beside or to the right of `a` count: the others are neither near nor crossed by a line to the right.
    sides.clear();
    sides.extend(b.sides.iter().filter(|(p, q)| p.1.max(q.1) > top && p.1.min(q.1) < bottom && p.0.max(q.0) > left));
    if sides.is_empty() {
        return None;
    }
    let mut best: Push = None;
    for p in a.points.iter().filter(|p| meets(p)) {
        let (px, py) = (p.0 + x, p.1 + y);
        let (mut near, mut nx, mut ny, mut is_in) = (f64::MAX, 0.0, 0.0, false);
        for ((ax, ay), (bx, by)) in sides.iter() {
            let (ex, ey) = (bx - ax, by - ay);
            if (*by > py) != (*ay > py) && px < (ax - bx) * (py - by) / (ay - by) + bx {
                is_in = !is_in;
            }
            let t = (((px - ax) * ex + (py - ay) * ey) / (ex * ex + ey * ey + 1e-12)).clamp(0.0, 1.0);
            let (dx, dy) = (ax + t * ex - px, ay + t * ey - py);
            let d = dx * dx + dy * dy;
            if d < near {
                (near, nx, ny) = (d, dx, dy);
            }
        }
        let d = near.sqrt().max(1e-6);
        let side = if is_in { 1.0 } else { -1.0 };
        if best.is_none_or(|b| d * side > b.0) {
            best = Some((d * side, nx * side / d, ny * side / d));
        }
    }
    best
}

/// The middles of true shapes, each as many times larger as `scale` says. `start` is where circles of that size stand.
fn shapes(areas: &[&Area], mid: &[Point], start: &[Point], scale: &[f64], friends: &[(usize, usize)], gap: f64, rounds: usize) -> Vec<Point> {
    let rough = |coarse: f64| -> Vec<Rough> { areas.iter().zip(mid).zip(scale).map(|((a, m), k)| Rough::new(near(a), *m, *k, coarse)).collect() };
    // Very rough while they come together, better when it counts.
    let (first, then) = (rough(5.0), rough(1.6));
    let weight: Vec<f64> = areas.iter().zip(scale).map(|(a, k)| area_of(near(a)) * k * k + 5.0).collect();
    // Islands that lie far from each other look like a part of whoever is near: they keep a wider gap, where there is room.
    let is_loose: Vec<bool> = areas.iter().map(|a| areas.len() <= 60 && near(a).iter().map(|r| area_of(std::slice::from_ref(r))).fold(0.0, f64::max) < area_of(near(a)) / 2.0).collect();
    let mut kept = Vec::new();
    settle(start, &weight, friends, mid, rounds, 1.25, |a, b, (x, y), friend, t| {
        let all = if t < 0.6 { &first } else { &then };
        let (p, q) = (&all[a], &all[b]);
        let gap = if is_loose[a] || is_loose[b] { gap * 16.0 } else { gap };
        let reach = if friend && t < 0.8 { gap.max(10.0) } else { gap };
        if p.bounds[0] + x > q.bounds[2] + reach || p.bounds[2] + x < q.bounds[0] - reach || p.bounds[1] + y > q.bounds[3] + reach || p.bounds[3] + y < q.bounds[1] - reach {
            return None;
        }
        let one = deepest(p, q, (x, y), reach, &mut kept);
        let other = deepest(q, p, (-x, -y), reach, &mut kept).map(|(d, x, y)| (d, -x, -y));
        let (d, x, y) = match (one, other) {
            (Some(m), Some(o)) => if m.0 >= o.0 { m } else { o },
            (m, o) => m.or(o)?,
        };
        (d + gap > 0.0 || friend).then_some((d + gap, x, y))
    })
}

/// Areas as large as their number: how many times as large, and how far to move, so that `rings × k + by` is the shape.
/// Circles have their radius and their middle instead. All in the points of the map.
pub(crate) fn sized(atlas: &Atlas, sizes: &[(usize, f64)], is_round: bool) -> Vec<(f64, Point)> {
    let areas: Vec<&Area> = sizes.iter().map(|(a, _)| &atlas.areas[*a]).collect();
    let mid: Vec<Point> = areas.iter().map(|a| centroid(near(a))).collect();
    let at = |a: usize| sizes.iter().position(|s| s.0 == a);
    let friends: Vec<(usize, usize)> = atlas.neighbors.iter().filter_map(|(a, b)| Some((at(*a)?, at(*b)?))).map(|(a, b)| (a.min(b), a.max(b))).collect();
    // A third of the frame is covered: more, and nobody finds a place near the real one.
    let per = 0.33 * atlas.size.0 * atlas.size.1 / sizes.iter().map(|s| s.1).sum::<f64>();
    let radius: Vec<f64> = sizes.iter().map(|s| (s.1 * per / std::f64::consts::PI).sqrt()).collect();
    let many = sizes.len() > 60;
    let round = circles(&mid, &radius, &friends, if is_round && !many { 2.4 } else { 1.2 }, if many { 2400 } else { 1200 });
    if is_round {
        return radius.into_iter().zip(round).collect();
    }
    let scale: Vec<f64> = areas.iter().zip(sizes).map(|(a, s)| (s.1 * per / area_of(near(a))).sqrt()).collect();
    let placed = shapes(&areas, &mid, &round, &scale, &friends, if many { 1.6 } else { 2.6 }, if many { 200 } else { 260 });
    scale.iter().zip(placed).zip(&mid).map(|((k, p), m)| (*k, (p.0 - m.0 * k, p.1 - m.1 * k))).collect()
}

/// One tile each, as near as possible to the real place and to the real neighbors.
fn plan(atlas: &Atlas) -> Vec<[i32; 2]> {
    let n = atlas.areas.len();
    let mid: Vec<Point> = atlas.areas.iter().map(|a| centroid(near(a))).collect();
    let land: f64 = atlas.areas.iter().map(|a| area_of(near(a))).sum();
    let one = (land / n as f64).sqrt();
    let want: Vec<Point> = mid.iter().map(|m| (m.0 / one + 1.0, m.1 / one + 1.0)).collect();
    let (cols, rows) = ((atlas.size.0 / one).ceil() as i32 + 2, (atlas.size.1 / one).ceil() as i32 + 2);
    let mut of = vec![Vec::new(); n];
    atlas.neighbors.iter().for_each(|(a, b)| {
        of[*a].push(*b);
        of[*b].push(*a);
    });
    let mut grid = vec![usize::MAX; (cols * rows) as usize];
    let mut at = vec![[0; 2]; n];
    let cell = |p: [i32; 2]| (p[1] * cols + p[0]) as usize;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| std::cmp::Reverse(of[*i].len()));
    for i in order {
        let far = |p: &[i32; 2]| (f64::from(p[0]) - want[i].0).powi(2) + (f64::from(p[1]) - want[i].1).powi(2);
        let free = (0..cols * rows).map(|c| [c % cols, c / cols]).filter(|p| grid[cell(*p)] == usize::MAX);
        at[i] = free.min_by(|a, b| far(a).total_cmp(&far(b))).expect("more cells than areas");
        grid[cell(at[i])] = i;
    }
    let cost = |i: usize, at: &[[i32; 2]]| {
        let (x, y) = (f64::from(at[i][0]), f64::from(at[i][1]));
        let mut c = ((x - want[i].0).powi(2) + (y - want[i].1).powi(2)) * 0.35;
        for j in &of[i] {
            let (dx, dy) = (f64::from(at[*j][0]) - x, f64::from(at[*j][1]) - y);
            let far = dx.abs().max(dy.abs()) + if dx != 0.0 && dy != 0.0 { 0.35 } else { 0.0 } - 1.0;
            let (rx, ry) = (want[*j].0 - want[i].0, want[*j].1 - want[i].1);
            c += 2.2 * far + 1.6 * (1.0 - (dx * rx + dy * ry) / (dx.hypot(dy) * rx.hypot(ry)).max(1e-9));
        }
        c
    };
    // The same numbers every time, so that a map is the same map tomorrow.
    let mut seed = 3u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / 4_294_967_296.0
    };
    let turns = 250_000;
    for t in 0..turns {
        let heat = 3.0 * (1.0 - f64::from(t) / f64::from(turns)).powi(2) + 0.01;
        let i = (random() * n as f64) as usize;
        let r = if heat > 1.0 { 3 } else { 1 };
        let mut step = |from: i32| from + (random() * f64::from(2 * r + 1)) as i32 - r;
        let (old, new) = (at[i], [step(at[i][0]), step(at[i][1])]);
        if new[0] < 0 || new[1] < 0 || new[0] >= cols || new[1] >= rows || new == old {
            continue;
        }
        let j = grid[cell(new)];
        let both = |at: &[[i32; 2]]| cost(i, at) + if j == usize::MAX { 0.0 } else { cost(j, at) };
        let was = both(&at);
        let mut put = |at: &mut [[i32; 2]], i_at: [i32; 2], j_at: [i32; 2]| {
            at[i] = i_at;
            grid[cell(i_at)] = i;
            grid[cell(j_at)] = j;
            if j != usize::MAX {
                at[j] = j_at;
            }
        };
        put(&mut at, new, old);
        let now = both(&at);
        if now > was && random() > ((was - now) / heat).exp() {
            put(&mut at, old, new);
        }
    }
    at
}

/// The column and the row of every tile: the first plan that has all areas of the sheet, or one made from the real places.
/// An area that is on no plan gets the free cell that fits its place best.
pub(crate) fn tiles(atlas: &'static Atlas, entered: &[usize]) -> BTreeMap<usize, [i32; 2]> {
    let holds = |p: &&BTreeMap<String, [i32; 2]>| entered.iter().all(|a| p.contains_key(&atlas.areas[*a].code));
    let Some(plan) = atlas.plans.iter().find(holds).or(atlas.plans.last()) else {
        return atlas.own_plan.get_or_init(|| plan(atlas)).iter().copied().enumerate().collect();
    };
    let mut at: BTreeMap<usize, [i32; 2]> = plan.iter().filter_map(|(code, p)| Some((atlas.find(code)?, *p))).collect();
    let known: Vec<(Point, [i32; 2])> = at.iter().map(|(a, p)| (centroid(near(&atlas.areas[*a])), *p)).collect();
    // How many tiles a point of the map is, across and down.
    let slope = |axis: fn(&(Point, [i32; 2])) -> (f64, f64)| {
        let n = known.len() as f64;
        let (mx, my) = known.iter().map(axis).fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
        let (xy, xx) = known.iter().map(axis).fold((0.0, 1e-9), |s, p| (s.0 + (p.0 - mx) * (p.1 - my), s.1 + (p.0 - mx).powi(2)));
        xy / xx
    };
    let (kx, ky) = (slope(|p| (p.0 .0, f64::from(p.1[0]))), slope(|p| (p.0 .1, f64::from(p.1[1]))));
    for a in entered {
        if at.contains_key(a) {
            continue;
        }
        let c = centroid(near(&atlas.areas[*a]));
        let mut by_way: Vec<&(Point, [i32; 2])> = known.iter().collect();
        by_way.sort_by(|p, q| (p.0 .0 - c.0).hypot(p.0 .1 - c.1).total_cmp(&(q.0 .0 - c.0).hypot(q.0 .1 - c.1)));
        let want = by_way.iter().take(3).fold((0.0, 0.0), |w, (p, t)| (w.0 + (f64::from(t[0]) + (c.0 - p.0) * kx) / 3.0, w.1 + (f64::from(t[1]) + (c.1 - p.1) * ky) / 3.0));
        let (x, y) = (want.0.round() as i32, want.1.round() as i32);
        let far = |p: &[i32; 2]| (f64::from(p[0]) - want.0).hypot(f64::from(p[1]) - want.1);
        let free = (-30..=30).flat_map(|i| (-30..=30).map(move |j| [x + i, y + j])).filter(|p| !at.values().any(|t| t == p));
        if let Some(p) = free.min_by(|p, q| far(p).total_cmp(&far(q))) {
            at.insert(*a, p);
        }
    }
    at
}
