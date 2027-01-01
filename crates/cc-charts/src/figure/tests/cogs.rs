//! The cogs.

use super::*;
use crate::figure::draw::frame_of;

fn cogs(n: usize) -> Figure {
    with_parts(Family::Cogs, n)
}

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

struct Cog {
    middle: Point,
    tip: f64,
    root: f64,
    points: Vec<Point>,
}

fn drawn(f: &Figure, area: Frame) -> Vec<Cog> {
    let spots = f.plan(area, colors(Look::HOUSE));
    (1..=f.parts().len())
        .map(|n| {
            let name = format!("Part {n}");
            let spot = spots.iter().find(|s| s.name == name).unwrap();
            let points = polygon(&spot.outline);
            // The corners go around evenly enough for their middle to be the axle.
            let sum = points
                .iter()
                .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
            let middle = (sum.0 / points.len() as f64, sum.1 / points.len() as f64);
            let reach = points
                .iter()
                .map(|p| (p.0 - middle.0).hypot(p.1 - middle.1));
            let (root, tip) = reach.fold((f64::MAX, 0.0_f64), |a, r| (a.0.min(r), a.1.max(r)));
            assert!(frame_of(&spot.outline).width > 0.0);
            Cog {
                middle,
                tip,
                root,
                points,
            }
        })
        .collect()
}

fn apart(a: &Cog, b: &Cog) -> f64 {
    (a.middle.0 - b.middle.0).hypot(a.middle.1 - b.middle.1)
}

fn meet(a: &Cog, b: &Cog) -> bool {
    // Along the edges, not only at the corners.
    let near = |from: &Cog, into: &Cog| {
        (0..from.points.len()).any(|i| {
            let (p, q) = (from.points[i], from.points[(i + 1) % from.points.len()]);
            (0..10).any(|k| {
                let t = k as f64 / 10.0;
                is_within(&into.points, (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t))
            })
        })
    };
    near(a, b) || near(b, a)
}

#[test]
fn neighbors_mesh_and_never_overlap() {
    for n in 2..=8 {
        for size in 0..2 {
            for area in [AREA, SMALL] {
                let all = drawn(&chosen(cogs(n), "size", size), area);
                for (i, pair) in all.windows(2).enumerate() {
                    let (a, b) = (&pair[0], &pair[1]);
                    let d = apart(a, b);
                    assert!(
                        d < a.tip + b.tip - 1.0,
                        "{n} cogs: {i} does not reach the next"
                    );
                    assert!(
                        d > a.tip + b.root && d > b.tip + a.root,
                        "{n} cogs: {i} touches bottom"
                    );
                }
                for i in 0..n {
                    for k in i + 1..n {
                        assert!(
                            !meet(&all[i], &all[k]),
                            "{n} cogs size {size}: {i} on {k}, {}",
                            area.width
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn one_big_cog_is_the_first() {
    let all = drawn(&chosen(cogs(4), "size", 1), AREA);
    assert!(all[0].tip > all[1].tip * 1.2);
    assert!((all[1].tip - all[3].tip).abs() < 0.5);
}

#[test]
fn a_pulled_cog_no_longer_reaches_its_neighbors() {
    for n in [2, 5, 8] {
        for k in 1..=n {
            for area in [AREA, SMALL] {
                let f = chosen(cogs(n), "pulled", k as i32);
                check(&f, area, Look::HOUSE, true);
                let all = drawn(&f, area);
                for i in [k.wrapping_sub(2), k] {
                    if i < n {
                        let (a, b) = (&all[i], &all[k - 1]);
                        assert!(apart(a, b) > a.tip + b.tip, "{n} cogs, {k} pulled, {i}");
                    }
                }
            }
        }
    }
}

#[test]
fn names_stand_in_the_cogs_and_texts_beside_with_a_line() {
    let f = Family::Cogs.start();
    let spots = f.plan(AREA, colors(Look::HOUSE));
    for n in 1..=f.parts().len() {
        for what in ["name", "text", "line", "dot"] {
            let name = format!("Part {n} {what}");
            assert!(spots.iter().any(|s| s.name == name), "{name}");
        }
    }
}

#[test]
fn cogs_with_icons_show_each_its_own_over_its_name() {
    let f = chosen(Family::Cogs.start(), "icons", 1);
    let spots = f.plan(AREA, colors(Look::HOUSE));
    for n in 1..=f.parts().len() {
        for what in ["icon", "name"] {
            let name = format!("Part {n} {what}");
            assert!(spots.iter().any(|s| s.name == name), "{name}");
        }
    }
    check(&f, AREA, Look::HOUSE, true);
}
