use super::draw::{hues, longest_word, polygon, width_of, wrap};
mod board;
mod cards;
mod cogs;
mod hub;
mod jigsaw;
mod layers;
mod meters;
mod overlaps;
mod route;
mod small;
mod streams;
use super::*;
use crate::style::{mix, Look};

pub(super) const AREA: Frame = Frame {
    x: 44.0,
    y: 110.0,
    width: 872.0,
    height: 390.0,
};
pub(super) const SMALL: Frame = Frame {
    x: 300.0,
    y: 140.0,
    width: 360.0,
    height: 260.0,
};

fn colors(look: Look) -> Colors<'static> {
    Colors {
        style: look.style(),
        ground: look.style().ground,
    }
}

/// A figure with `n` parts, with short texts.
fn with_parts(family: Family, n: usize) -> Figure {
    let mut f = family.start();
    f.rows = (1..=n)
        .map(|i| {
            let mut cells = vec![format!("Part {i}"), format!("Short note {i}")];
            if family == Family::Route {
                let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
                    + chrono::Days::new(26 * (i as u64 - 1));
                cells.insert(0, day.format("%-d %b %Y").to_string());
            }
            Row {
                level: 0,
                cells,
                ..Row::default()
            }
        })
        .collect();
    if family == Family::Layers {
        // At most six layers.
        return grouped(f, n.div_ceil(6), 1);
    }
    f
}

/// The same parts in groups of `size`, and with `levels` 2 in groups of groups.
fn grouped(mut f: Figure, size: usize, levels: u8) -> Figure {
    let parts = std::mem::take(&mut f.rows);
    for (i, part) in parts.into_iter().enumerate() {
        if levels > 1 && i % (2 * size) == 0 {
            f.rows.push(Row {
                level: 2,
                cells: vec![format!("Area {}", i / size / 2 + 1), String::new()],
                ..Row::default()
            });
        }
        if i % size == 0 {
            f.rows.push(Row {
                level: 1,
                cells: vec![format!("Team {}", i / size + 1), String::new()],
                ..Row::default()
            });
        }
        f.rows.push(part);
    }
    f
}

/// Every value of every choice, one at a time. Turns and highlights are thinned to a few, to keep the run short.
fn variants(base: &Figure) -> Vec<Figure> {
    let mut out = vec![base.clone()];
    for choice in base.choices(colors(Look::HOUSE)) {
        let values: Vec<i32> = match &choice.control {
            Control::Pick { options, .. } => (0..options.len() as i32).collect(),
            Control::Menu { options, .. } if choice.id == "highlight" => {
                vec![1, options.len() as i32 - 1]
            }
            Control::Menu { options, .. } => (0..options.len() as i32).collect(),
            Control::Slide { least, most, .. } => [*least, *most, 15, 45, 90, 180, 345]
                .into_iter()
                .filter(|v| (*least..=*most).contains(v))
                .collect(),
            Control::Words { .. } => continue,
            Control::Colors { options, .. } => (0..options.len() as i32).step_by(4).collect(),
        };
        for value in values {
            let mut f = base.clone();
            let applied = f.apply(&Edit::Choose {
                id: choice.id.into(),
                value,
            });
            // A fork takes a stop more for its second way, which a full route does not have.
            if choice.id == "fork" && applied.is_err() {
                continue;
            }
            applied.unwrap();
            // The icons of the parts, with the choices that move things.
            if choice.id == "icons" && value == 1 {
                for (id, other) in [
                    ("shape", 1),
                    ("shape", 2),
                    ("texts", 0),
                    ("texts", 1),
                    ("turn", 15),
                    ("highlight", 1),
                    ("ways_in", 2),
                ] {
                    let mut g = f.clone();
                    if g.apply(&Edit::Choose {
                        id: id.into(),
                        value: other,
                    })
                    .is_ok()
                    {
                        out.push(g);
                    }
                }
            }
            if choice.id == "middle" && value == 2 {
                for icon in [1, 2] {
                    let mut g = f.clone();
                    g.apply(&Edit::Choose {
                        id: "icon".into(),
                        value: icon,
                    })
                    .unwrap();
                    out.push(g);
                }
            }
            if choice.id == "ways_in" {
                for way_out in 0..2 {
                    let mut g = f.clone();
                    g.apply(&Edit::Choose {
                        id: "ways_out".into(),
                        value: way_out,
                    })
                    .unwrap();
                    out.push(g);
                }
            }
            out.push(f);
        }
    }
    out
}

/// The first variant and every fifth of the others, a different fifth for each number of parts: every value of every
/// choice still meets many numbers, and the run stays short.
fn some(all: Vec<Figure>, n: usize) -> impl Iterator<Item = (usize, Figure)> {
    all.into_iter()
        .enumerate()
        .filter(move |(i, _)| *i == 0 || (i + n) % 5 == 0)
}

fn turned(spot: &Spot, p: Point) -> Point {
    let f = frame_of(&spot.outline);
    let (cx, cy) = (f.x + f.width / 2.0, f.y + f.height / 2.0);
    let (s, c) = spot.turn.to_radians().sin_cos();
    (
        cx + (p.0 - cx) * c - (p.1 - cy) * s,
        cy + (p.0 - cx) * s + (p.1 - cy) * c,
    )
}

fn corners(f: Frame) -> Vec<Point> {
    vec![
        (f.x, f.y),
        (f.x + f.width, f.y),
        (f.x + f.width, f.y + f.height),
        (f.x, f.y + f.height),
    ]
}

/// What belongs together and may lie on each other.
fn owner(spot: &Spot) -> String {
    match spot.row {
        Some(row) => format!("row {row}"),
        None if spot.name.starts_with("Icon") || spot.name == "Middle" => "Middle".into(),
        None => spot.name.trim_end_matches(" words").into(),
    }
}

/// Where a horizontal line runs inside the polygon.
fn spans(poly: &[Point], y: f64) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = (0..poly.len())
        .filter_map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            ((a.1 <= y) != (b.1 <= y)).then(|| a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0))
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.chunks(2).map(|c| (c[0], c[1])).collect()
}

/// More than 0.5 pt inside the polygon, up and down and to the sides.
fn is_within(poly: &[Point], p: Point) -> bool {
    [p.1 - 0.5, p.1, p.1 + 0.5].iter().all(|&y| {
        spans(poly, y)
            .iter()
            .any(|s| s.0 + 0.5 < p.0 && p.0 < s.1 - 0.5)
    })
}

const STEP: f64 = 3.0;

/// The points of a grid that lie within the polygon.
fn covered(poly: &[Point], mut each: impl FnMut(usize, usize)) {
    let (top, bottom) = poly
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    for j in (top / STEP).ceil() as usize..=(bottom / STEP) as usize {
        let y = j as f64 * STEP;
        let (up, down) = (spans(poly, y - 0.5), spans(poly, y + 0.5));
        for (a, b) in spans(poly, y) {
            let mut i = ((a + 0.5) / STEP).ceil();
            while i * STEP < b - 0.5 {
                let x = i * STEP;
                if [&up, &down]
                    .iter()
                    .all(|line| line.iter().any(|s| s.0 < x && x < s.1))
                {
                    each(i as usize, j);
                }
                i += 1.0;
            }
        }
    }
}

/// Names are unique, all stays in the area, and only what belongs together lies on each other.
fn check_places(spots: &[Spot], area: Frame, what: &str) {
    let mut names = std::collections::BTreeSet::new();
    let mut grid = std::collections::HashMap::new();
    for spot in spots {
        assert!(
            names.insert(spot.name.clone()),
            "{what}: two shapes are called {}",
            spot.name
        );
        let room = spot.text.as_ref().map(|t| t.room);
        for p in corners(frame_of(&spot.outline))
            .into_iter()
            .chain(room.into_iter().flat_map(corners))
        {
            let p = turned(spot, p);
            assert!(
                p.0.is_finite() && p.1.is_finite(),
                "{what}: {} has no number",
                spot.name
            );
            let inside = p.0 >= area.x - 1.0
                && p.0 <= area.x + area.width + 1.0
                && p.1 >= area.y - 1.0
                && p.1 <= area.y + area.height + 1.0;
            assert!(inside, "{what}: {} leaves the area at {p:?}", spot.name);
        }
        // The dot of a line lies on the edge of what the line names.
        // The boxes of a layer lie on its ground.
        if spot.name.ends_with(" dot") || spot.name.ends_with(" ground") {
            continue;
        }
        let mine = owner(spot);
        let mut shapes = Vec::new();
        if spot.fill.is_some() {
            shapes.push(
                polygon(&spot.outline)
                    .into_iter()
                    .map(|p| turned(spot, p))
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(room) = room {
            shapes.push(corners(room).into_iter().map(|p| turned(spot, p)).collect());
        }
        for poly in shapes {
            covered(&poly, |i, j| {
                let other: &mut (String, String) = grid
                    .entry((i, j))
                    .or_insert_with(|| (mine.clone(), spot.name.clone()));
                let at = (i as f64 * STEP, j as f64 * STEP);
                assert!(
                    other.0 == mine,
                    "{what}: {} lies on {} at {at:?}",
                    spot.name,
                    other.1
                );
            });
        }
    }
}

/// Lines to the texts cross neither each other nor a filled shape or a text.
fn check_leaders(spots: &[Spot], what: &str) {
    let leaders: Vec<(&str, Vec<Point>)> = spots
        .iter()
        .filter(|s| s.name.ends_with(" line"))
        .map(|s| (s.name.as_str(), polygon(&s.outline)))
        .collect();
    let turn = |a: Point, b: Point, c: Point| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let others: Vec<(&str, Vec<Point>)> = spots
        .iter()
        .filter(|spot| !spot.name.ends_with(" dot"))
        .filter_map(|spot| match &spot.text {
            Some(t) if spot.fill.is_none() => Some((
                spot.name.as_str(),
                corners(t.room)
                    .into_iter()
                    .map(|p| turned(spot, p))
                    .collect(),
            )),
            _ => spot
                .fill
                .map(|_| (spot.name.as_str(), polygon(&spot.outline))),
        })
        .collect();
    for (i, (name, path)) in leaders.iter().enumerate() {
        for (other, second) in &leaders[i + 1..] {
            for a in path.windows(2) {
                for b in second.windows(2) {
                    let cross = turn(a[0], a[1], b[0]) * turn(a[0], a[1], b[1]) < -0.01
                        && turn(b[0], b[1], a[0]) * turn(b[0], b[1], a[1]) < -0.01;
                    assert!(!cross, "{what}: {name} crosses {other}");
                }
            }
        }
        for a in path.windows(2) {
            for k in 0..=50 {
                let t = k as f64 / 50.0;
                let p = (
                    a[0].0 + (a[1].0 - a[0].0) * t,
                    a[0].1 + (a[1].1 - a[0].1) * t,
                );
                for (other, poly) in &others {
                    assert!(!is_within(poly, p), "{what}: {name} runs over {other}");
                }
            }
        }
    }
}

/// Widths at 14 pt as PIL reads them from Aptos.ttf and, for strong text, Aptos-SemiBold.ttf.
#[test]
fn a_word_is_as_wide_as_powerpoint_draws_it() {
    for (word, is_strong, real) in [
        ("demand", false, 50.18),
        ("management", false, 80.23),
        ("communication", false, 95.94),
        ("Illiquid", false, 41.15),
        ("WWW", false, 37.46),
        ("2027", false, 29.90),
        ("Overlaps", false, 54.36),
        ("Delivery", true, 50.53),
    ] {
        let estimate = width_of(word, 14.0, is_strong);
        assert!(
            estimate >= real && estimate <= 1.04 * real,
            "{word}: {estimate:.2} for {real}"
        );
    }
}

/// Every text is large enough, can be read on what is behind it, and fits its room.
fn check_texts(spots: &[Spot], ground: u32, what: &str) {
    for (n, spot) in spots.iter().enumerate() {
        let Some(text) = &spot.text else { continue };
        let mid = (
            text.room.x + text.room.width / 2.0,
            text.room.y + text.room.height / 2.0,
        );
        let behind = spots[..=n].iter().rev().find(|s| {
            s.fill.is_some()
                && spans(&polygon(&s.outline), mid.1)
                    .iter()
                    .any(|x| x.0 <= mid.0 && mid.0 <= x.1)
        });
        let behind = behind.and_then(|s| s.fill).unwrap_or(ground);
        let mut height = 0.0;
        for p in &text.paragraphs {
            assert!(
                p.size_pt >= 9.0,
                "{what}: {} is {} pt",
                spot.name,
                p.size_pt
            );
            let least = if p.size_pt >= 14.0 && p.is_strong {
                3.0
            } else {
                4.5
            };
            let contrast = crate::palette::contrast_ratio(p.rgb, behind);
            assert!(
                contrast >= least,
                "{what}: {} {:06X} on {behind:06X} is {contrast:.1}",
                spot.name,
                p.rgb
            );
            height += wrap(&p.text, p.size_pt, p.is_strong, text.room.width).len() as f64
                * p.size_pt
                * 1.2;
        }
        let word = longest_word(&text.paragraphs);
        assert!(
            word <= text.room.width + 0.01,
            "{what}: {} cuts a word: {word:.1} in {:.1}",
            spot.name,
            text.room.width
        );
        assert!(
            height <= text.room.height + 0.5,
            "{what}: {} does not fit: {height:.0} in {:.0}",
            spot.name,
            text.room.height
        );
    }
}

fn check(f: &Figure, area: Frame, look: Look, with_places: bool) {
    let spots = f.plan(area, colors(look));
    let rows: Vec<u8> = f.rows.iter().map(|r| r.level).collect();
    let what = format!(
        "{} {:?} {:?} {}x{} {}",
        f.family.name(),
        rows,
        f.choices,
        area.width,
        area.height,
        look.id()
    );
    if with_places {
        check_places(&spots, area, &what);
        check_leaders(&spots, &what);
    }
    check_texts(&spots, look.style().ground, &what);
}

#[test]
fn every_figure_is_tidy_with_every_number_of_parts_and_every_choice() {
    for family in Family::ALL {
        for n in family.parts().0..=family.parts().1 {
            for (i, f) in some(variants(&with_parts(family, n)), n) {
                for area in [AREA, SMALL] {
                    check(&f, area, Look::HOUSE, true);
                    // Places do not depend on the colors.
                    check(&f, area, Look::SLATE, i == 0);
                }
            }
        }
    }
}

#[test]
fn groups_and_groups_of_groups_are_tidy() {
    // The headings of a route are its two ways, tested with the route.
    for family in Family::ALL
        .into_iter()
        .filter(|&f| f.levels() > 0 && f != Family::Route && f != Family::Layers)
    {
        for (n, size) in [
            (2, 1),
            (4, 2),
            (6, 3),
            (7, 2),
            (9, 3),
            (12, 3),
            (16, 4),
            (20, 3),
            (8, 8),
        ] {
            for levels in 1..=family.levels() {
                for (_, f) in some(variants(&grouped(with_parts(family, n), size, levels)), n) {
                    for area in [AREA, SMALL] {
                        check(&f, area, Look::HOUSE, true);
                    }
                    check(&f, AREA, Look::SLATE, false);
                }
            }
        }
    }
}

#[test]
fn the_start_figures_are_tidy_and_show_all_their_texts() {
    for family in Family::ALL {
        let f = family.start();
        for look in Look::ALL {
            check(&f, AREA, look, true);
        }
        let spots = f.plan(AREA, colors(Look::HOUSE));
        let shown: String = spots
            .iter()
            .filter_map(|s| s.text.as_ref())
            .flat_map(|t| &t.paragraphs)
            .map(|p| p.text.clone() + "|")
            .collect();
        for row in &f.rows {
            for cell in row
                .cells
                .iter()
                .flat_map(|c| c.split('\n'))
                .filter(|c| !c.is_empty())
            {
                assert!(shown.contains(cell), "{cell} is missing");
            }
        }
    }
}

/// In every part stands its name, or in every part its number: never a part without either.
fn check_parts_are_alike(f: &Figure, area: Frame) {
    let spots = f.plan(area, colors(Look::HOUSE));
    let what = format!(
        "{} {} parts {:?} {}",
        f.family.name(),
        f.parts().len(),
        f.choices,
        area.width
    );
    let kinds: Vec<bool> = (1..=f.parts().len())
        .filter_map(|n| {
            let spot = spots.iter().find(|s| s.name == format!("Part {n} name"));
            let has_icon = spots.iter().any(|s| s.name == format!("Part {n} icon"));
            assert!(spot.is_some() || has_icon, "{what}: part {n} is blank");
            spot.and_then(|s| s.text.as_ref())
                .map(|t| t.paragraphs[0].source.is_some())
        })
        .collect();
    assert!(
        kinds.windows(2).all(|k| k[0] == k[1]),
        "{what}: names in some, numbers in others"
    );
}

#[test]
fn names_stand_in_all_parts_or_in_none() {
    for family in Family::ALL {
        for n in family.parts().0..=family.parts().1 {
            let mut long = with_parts(family, n);
            long.rows[0].cells[family.name_column()] =
                "Extraordinarily comprehensive capability".into();
            for base in [with_parts(family, n), long] {
                for (_, f) in some(variants(&base), n) {
                    for area in [AREA, SMALL] {
                        check_parts_are_alike(&f, area);
                    }
                }
            }
        }
    }
    let rings = grouped(with_parts(Family::Wheel, 12), 3, 2);
    for f in variants(&rings) {
        check_parts_are_alike(&f, AREA);
        check_parts_are_alike(&f, SMALL);
    }
}

/// The part next to a way is cut along it, without a point or a notch that would stick out.
#[test]
fn parts_next_to_a_way_end_straight() {
    for n in [2, 6, 12] {
        for ways_in in 0..3 {
            let mut f = with_parts(Family::Loop, n);
            f.apply(&Edit::Choose {
                id: "ways_in".into(),
                value: ways_in,
            })
            .unwrap();
            let spots = f.plan(AREA, colors(Look::HOUSE));
            let middle = AREA.y + AREA.height / 2.0;
            // The first part after the way out has a level edge just above its band.
            let level = |spot: &Spot, side: f64| {
                let points = polygon(&spot.outline);
                let edge = points
                    .iter()
                    .map(|p| (p.1 - middle) * side)
                    .fold(f64::MIN, f64::max);
                points
                    .iter()
                    .filter(|p| ((p.1 - middle) * side - edge).abs() < 0.01)
                    .count()
                    >= 2
            };
            let parts: Vec<&Spot> = (1..=n)
                .map(|i| {
                    spots
                        .iter()
                        .find(|s| s.name == format!("Part {i}"))
                        .unwrap()
                })
                .collect();
            let flat_after_out = parts
                .iter()
                .filter(|s| level(s, 1.0) && frame_of(&s.outline).x < AREA.x + AREA.width / 2.0)
                .count();
            assert_eq!(flat_after_out, 1, "{n} parts, {ways_in} ways in");
            if ways_in > 0 {
                let flat_before_in = parts
                    .iter()
                    .filter(|s| {
                        level(s, -1.0) && frame_of(&s.outline).x < AREA.x + AREA.width / 2.0
                    })
                    .count();
                assert_eq!(flat_before_in, 1, "{n} parts, {ways_in} ways in");
            }
        }
    }
}

#[test]
fn long_texts_stay_inside_and_apart() {
    for family in Family::ALL {
        for n in [family.parts().0, 6, family.parts().1] {
            let mut f = with_parts(family, n);
            for row in &mut f.rows {
                let name = family.name_column();
                row.cells[name] = "Extraordinarily comprehensive capability".into();
                row.cells[name + 1] = "A very long explanation that goes on and on about everything\nand then has a second phrase too".into();
            }
            for area in [AREA, SMALL] {
                check_places(&f.plan(area, colors(Look::HOUSE)), area, "long texts");
            }
        }
    }
}

#[test]
fn a_part_added_and_deleted_gives_back_the_same_figure() {
    for family in Family::ALL {
        for after in [None, Some(0), Some(2)] {
            let start = family.start();
            let mut f = start.clone();
            let row = f.apply(&Edit::AddPart { after }).unwrap().unwrap();
            assert_eq!(f.parts().len(), start.parts().len() + 1);
            f.apply(&Edit::Delete { row }).unwrap();
            assert_eq!(f, start);
            assert_eq!(
                f.plan(AREA, colors(Look::HOUSE)),
                start.plan(AREA, colors(Look::HOUSE))
            );
        }
    }
}

#[test]
fn a_figure_saved_and_read_again_is_the_same() {
    for family in Family::ALL {
        let mut f = family.start();
        // Not every family places its texts by choice.
        let _ = f.apply(&Edit::Choose {
            id: "texts".into(),
            value: 0,
        });
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Figure>(&json).unwrap(), f);
    }
}

#[test]
fn a_choice_as_usual_is_not_stored() {
    let mut f = Family::Wheel.start();
    f.apply(&Edit::Choose {
        id: "shape".into(),
        value: 1,
    })
    .unwrap();
    f.apply(&Edit::Choose {
        id: "shape".into(),
        value: 0,
    })
    .unwrap();
    assert!(f.choices.is_empty());
}

/// The texts of the shapes as PowerPoint would give them back.
fn live(spots: &[Spot]) -> BTreeMap<String, String> {
    let texts = |t: &Text| {
        t.paragraphs
            .iter()
            .map(|p| p.text.clone() + "\r")
            .collect::<String>()
    };
    spots
        .iter()
        .filter_map(|s| s.text.as_ref().map(|t| (s.name.clone(), texts(t))))
        .collect()
}

#[test]
fn the_untouched_slide_changes_nothing_in_the_list() {
    for family in Family::ALL {
        for mut f in variants(&family.start()) {
            let spots = f.plan(AREA, colors(Look::HOUSE));
            let before = f.clone();
            assert!(!f.adopt(&spots, &live(&spots)));
            assert!(!f.adopt(&spots, &BTreeMap::new()));
            assert_eq!(f, before);
        }
    }
}

/// A spot as a family may write it: a number of its own, then what comes from the list.
fn numbered(sources: &[(&str, Option<(usize, usize)>)]) -> Spot {
    let room = Frame {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 60.0,
    };
    let paragraphs = sources
        .iter()
        .map(|&(text, at)| Paragraph {
            text: text.into(),
            size_pt: 10.0,
            rgb: 0,
            is_strong: false,
            source: at.map(|(r, c)| Source::Cell(r, c)),
        })
        .collect();
    let text = Text {
        paragraphs,
        room,
        side: Side::Left,
        stand: Stand::Top,
    };
    Spot {
        name: "Part 1 text".into(),
        row: Some(0),
        role: Role::Words,
        own: 0,
        state: State::Usual,
        outline: Outline::Oval(room),
        fill: None,
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: Some(text),
    }
}

#[test]
fn what_the_figure_writes_itself_is_never_taken_for_a_name() {
    for (typed, name) in [
        ("1\rNew name\r", "New name"),
        ("1\rNew\rname\r", "New\nname"),
    ] {
        let mut f = with_parts(Family::Wheel, 2);
        let spot = numbered(&[("1", None), ("Part 1", Some((0, 0)))]);
        assert!(f.adopt(
            &[spot],
            &BTreeMap::from([("Part 1 text".to_string(), typed.to_string())])
        ));
        assert_eq!(f.rows[0].cells[0], name, "{typed}");
    }
}

/// A full column shows only the first phrases; the others must not be lost.
#[test]
fn phrases_that_are_not_shown_stay_in_the_list() {
    let mut f = with_parts(Family::Wheel, 2);
    f.rows[0].cells[1] = "a\nb\nc".into();
    let spot = numbered(&[
        ("Part 1", Some((0, 0))),
        ("a", Some((0, 1))),
        ("b", Some((0, 1))),
    ]);
    assert!(f.adopt(
        &[spot],
        &BTreeMap::from([("Part 1 text".to_string(), "Part 1\rnew\rb\r".to_string())])
    ));
    assert_eq!(f.rows[0].cells[1], "new\nb\nc");
}

#[test]
fn what_is_typed_on_the_slide_lands_in_its_cell() {
    for family in Family::ALL {
        for texts in 0..3 {
            let mut start = family.start();
            // Not every family has the choice.
            let _ = start.apply(&Edit::Choose {
                id: "texts".into(),
                value: texts,
            });
            let spots = start.plan(AREA, colors(Look::HOUSE));
            for spot in &spots {
                let Some(text) = &spot.text else { continue };
                for (n, p) in text.paragraphs.iter().enumerate() {
                    let Some(source) = &p.source else { continue };
                    let mut now = live(&spots);
                    let mut paragraphs: Vec<String> =
                        text.paragraphs.iter().map(|p| p.text.clone()).collect();
                    paragraphs[n] = "Typed\u{b}here ".into();
                    now.insert(spot.name.clone(), paragraphs.join("\r") + "\r");
                    let mut f = start.clone();
                    assert!(f.adopt(&spots, &now), "{}", spot.name);
                    let written = |f: &Figure| match source {
                        Source::Cell(row, column) => f.rows[*row].cells[*column].clone(),
                        Source::Words(id) => f.words(id).to_string(),
                    };
                    // A cell of several phrases keeps the others.
                    let wanted = written(&start).replacen(&p.text, "Typed here", 1);
                    assert_eq!(written(&f), wanted, "{}", spot.name);
                }
            }
        }
    }
}

#[test]
fn a_new_paragraph_typed_in_a_text_stays_with_the_last_cell() {
    let mut f = Family::Wheel.start();
    let spots = f.plan(AREA, colors(Look::HOUSE));
    let mut now = live(&spots);
    now.insert(
        "Part 1 text".into(),
        "Seek\rFirst phrase\rSecond phrase\r".into(),
    );
    assert!(f.adopt(&spots, &now));
    assert_eq!(f.rows[1].cells, ["Seek", "First phrase\nSecond phrase"]);
}

fn names(f: &Figure) -> Vec<(u8, String, String)> {
    f.rows
        .iter()
        .map(|r| {
            (
                r.level,
                r.cells[0].clone(),
                r.cells.get(1).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

fn row(level: u8, name: &str, text: &str) -> (u8, String, String) {
    (level, name.into(), text.into())
}

fn pasted(family: Family, text: &str) -> Vec<(u8, String, String)> {
    let mut f = family.start();
    f.apply(&Edit::Paste { text: text.into() }).unwrap();
    names(&f)
}

#[test]
fn a_pasted_list_replaces_the_rows() {
    for text in [
        "One\r\n\r\nTwo\r\n",
        "• One\n• Two",
        "•\tOne\n•\tTwo",
        "1. One\n2. Two",
        "- One\n* Two",
    ] {
        assert_eq!(
            pasted(Family::Wheel, text),
            [row(0, "One", ""), row(0, "Two", "")],
            "{text}"
        );
    }
}

#[test]
fn outer_lines_of_a_pasted_outline_become_groups() {
    let wanted = [
        row(1, "Win", ""),
        row(0, "Find", ""),
        row(1, "Keep", ""),
        row(0, "Grow", ""),
    ];
    for text in [
        "Win\n\tFind\nKeep\n\tGrow",
        "Win\n    Find\nKeep\n    Grow",
        "Win\n- Find\nKeep\n- Grow",
    ] {
        assert_eq!(pasted(Family::Wheel, text), wanted, "{text}");
    }
    let flat = [
        row(0, "Win", ""),
        row(0, "Find", ""),
        row(0, "Keep", ""),
        row(0, "Grow", ""),
    ];
    assert_eq!(pasted(Family::Loop, "Win\n\tFind\nKeep\n\tGrow"), flat);
    let deep = pasted(Family::Wheel, "All\n\tWin\n\t\tFind\n\t\tOffer");
    assert_eq!(
        deep,
        [
            row(2, "All", ""),
            row(1, "Win", ""),
            row(0, "Find", ""),
            row(0, "Offer", "")
        ]
    );
}

#[test]
fn a_table_from_excel_gives_names_texts_and_groups() {
    assert_eq!(
        pasted(Family::Wheel, "One\tfirst\nTwo\tsecond\n"),
        [row(0, "One", "first"), row(0, "Two", "second")]
    );
    let table = "Win\tFind\tWho buys\n\tOffer\t\"One \"\"clear\"\" promise\nfor each\"\nKeep\tGrow\tMore\nKeep\tServe\t";
    let wanted = [
        row(1, "Win", ""),
        row(0, "Find", "Who buys"),
        row(0, "Offer", "One \"clear\" promise\nfor each"),
        row(1, "Keep", ""),
        row(0, "Grow", "More"),
        row(0, "Serve", ""),
    ];
    assert_eq!(pasted(Family::Wheel, table), wanted);
}

#[test]
fn what_cannot_be_done_says_so_and_leaves_the_list() {
    let mut f = with_parts(Family::Wheel, 2);
    let before = f.clone();
    let many = (1..=21)
        .map(|i| format!("Line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let bad = [
        Edit::Delete { row: 0 },
        Edit::Delete { row: 9 },
        Edit::SetCell {
            row: 9,
            column: 0,
            text: "x".into(),
        },
        Edit::SetCell {
            row: 0,
            column: 2,
            text: "x".into(),
        },
        Edit::AddPart { after: Some(9) },
        Edit::AddGroup { after: Some(9) },
        Edit::Move { row: 0, to: 9 },
        Edit::Move { row: 9, to: 0 },
        Edit::Choose {
            id: "nothing".into(),
            value: 0,
        },
        Edit::Choose {
            id: "shape".into(),
            value: 3,
        },
        Edit::Choose {
            id: "turn".into(),
            value: 7,
        },
        Edit::SetWords {
            id: "in1".into(),
            text: "x".into(),
        },
        Edit::Paste {
            text: "Only one".into(),
        },
        Edit::Paste { text: many },
        Edit::Paste {
            text: "  \n".into(),
        },
    ];
    for edit in bad {
        let error = f.apply(&edit).unwrap_err();
        assert!(error.ends_with('.'), "{error}");
        assert_eq!(f, before, "{edit:?}");
    }
    assert_eq!(
        f.apply(&Edit::Delete { row: 0 }).unwrap_err(),
        "A wheel has at least 2 parts."
    );
    let mut full = with_parts(Family::Loop, 12);
    assert!(full.apply(&Edit::AddPart { after: None }).is_err());
    assert!(full.apply(&Edit::AddGroup { after: None }).is_err());
}

fn levels(f: &Figure) -> Vec<u8> {
    f.rows.iter().map(|r| r.level).collect()
}

#[test]
fn groups_are_added_moved_and_deleted_whole() {
    let mut f = with_parts(Family::Wheel, 3);
    assert_eq!(
        f.apply(&Edit::AddGroup { after: Some(0) }).unwrap(),
        Some(4)
    );
    assert_eq!(levels(&f), [1, 0, 0, 0, 1, 0]);
    assert_eq!(
        (f.cell(0, 0), f.cell(4, 0), f.cell(5, 0)),
        ("Group 1", "Group 2", "Part 4")
    );
    assert_eq!(f.apply(&Edit::Move { row: 4, to: 0 }).unwrap(), Some(0));
    assert_eq!((f.cell(0, 0), f.cell(2, 0)), ("Group 2", "Group 1"));
    assert_eq!(
        f.apply(&Edit::Delete { row: 2 }).unwrap_err(),
        "A wheel has at least 2 parts."
    );
    f.apply(&Edit::AddPart { after: Some(0) }).unwrap();
    assert_eq!(f.cell(1, 0), "Part 5");
    assert_eq!(
        f.apply(&Edit::Delete { row: 3 }).unwrap(),
        Some(2),
        "the new last row"
    );
    assert_eq!(levels(&f), [1, 0, 0]);
    f.apply(&Edit::AddGroup { after: None }).unwrap();
    f.apply(&Edit::Move { row: 4, to: 1 }).unwrap();
    assert_eq!(
        levels(&f),
        [1, 0, 0, 0],
        "a heading without parts goes away"
    );
}

#[test]
fn choosing_more_rings_puts_a_heading_over_everything() {
    let mut f = with_parts(Family::Wheel, 4);
    f.apply(&Edit::Choose {
        id: "rings".into(),
        value: 1,
    })
    .unwrap();
    assert_eq!((levels(&f), f.choices.len()), (vec![1, 0, 0, 0, 0], 0));
    f.apply(&Edit::Choose {
        id: "rings".into(),
        value: 2,
    })
    .unwrap();
    assert_eq!((levels(&f), f.choices.len()), (vec![2, 1, 0, 0, 0, 0], 0));
    f.apply(&Edit::Choose {
        id: "rings".into(),
        value: 0,
    })
    .unwrap();
    assert_eq!((f.rows.len(), f.choices.len()), (6, 1));
    let mut g = with_parts(Family::Wheel, 4);
    g.apply(&Edit::Choose {
        id: "rings".into(),
        value: 2,
    })
    .unwrap();
    assert_eq!(levels(&g), [2, 1, 0, 0, 0, 0]);
}

#[test]
fn the_highlight_follows_its_part() {
    let mut f = with_parts(Family::Wheel, 4);
    let chosen = |f: &Figure| {
        f.parts()
            .get((f.choice("highlight", 0) - 1) as usize)
            .map(|&r| f.cell(r, 0).to_string())
    };
    f.apply(&Edit::Choose {
        id: "highlight".into(),
        value: 3,
    })
    .unwrap();
    f.apply(&Edit::Move { row: 2, to: 0 }).unwrap();
    assert_eq!(chosen(&f).unwrap(), "Part 3");
    f.apply(&Edit::AddPart { after: None }).unwrap();
    f.apply(&Edit::AddGroup { after: None }).unwrap();
    assert_eq!(chosen(&f).unwrap(), "Part 3");
    let other = f.rows.iter().position(|r| r.cells[0] == "Part 1").unwrap();
    f.apply(&Edit::Delete { row: other }).unwrap();
    assert_eq!(chosen(&f).unwrap(), "Part 3");
    let at = f.rows.iter().position(|r| r.cells[0] == "Part 3").unwrap();
    f.apply(&Edit::Delete { row: at }).unwrap();
    assert_eq!(f.choice("highlight", 0), 0);
    assert!(f.rows.iter().all(|r| r.cells.len() == 2));
}

#[test]
fn the_icons_are_all_different_and_within_their_square() {
    let icons = with_parts(Family::Wheel, 2).icons().unwrap();
    let ids: std::collections::BTreeSet<&str> = icons.iter().map(|i| i.id).collect();
    assert!(icons.len() >= 20 && ids.len() == icons.len());
    for icon in &icons {
        assert!(icon.steps.len() > 2, "{}", icon.id);
        assert!(
            icon.steps.iter().flatten().all(|v| v.abs() <= 1.0),
            "{} leaves its square",
            icon.id
        );
    }
}

fn icons_of(f: &Figure) -> Vec<Option<String>> {
    f.parts().iter().map(|&r| f.rows[r].icon.clone()).collect()
}

#[test]
fn switching_icons_on_gives_every_part_one_of_its_own_and_keeps_them() {
    let mut f = Family::Wheel.start();
    f.apply(&Edit::Choose {
        id: "icons".into(),
        value: 1,
    })
    .unwrap();
    let given = icons_of(&f);
    let different: std::collections::BTreeSet<_> = given.iter().collect();
    assert!(given.iter().all(Option::is_some) && different.len() == given.len());
    f.apply(&Edit::Choose {
        id: "icons".into(),
        value: 0,
    })
    .unwrap();
    assert_eq!(icons_of(&f), given);
    assert!(f
        .plan(AREA, colors(Look::HOUSE))
        .iter()
        .all(|s| !s.name.ends_with(" icon")));
}

#[test]
fn an_icon_stays_with_its_part_and_headings_have_none() {
    let mut f = Family::Wheel.start();
    assert!(f
        .apply(&Edit::SetIcon {
            row: 1,
            icon: Some("nothing".into())
        })
        .is_err());
    assert!(f.apply(&Edit::SetIcon { row: 0, icon: None }).is_err());
    f.apply(&Edit::Choose {
        id: "icons".into(),
        value: 1,
    })
    .unwrap();
    let last = f.icons().unwrap().last().unwrap().id.to_string();
    f.apply(&Edit::SetIcon {
        row: 2,
        icon: Some(last.clone()),
    })
    .unwrap();
    f.apply(&Edit::Move { row: 2, to: 1 }).unwrap();
    assert_eq!(f.rows[1].icon, Some(last));
    let row = f.apply(&Edit::AddPart { after: None }).unwrap().unwrap();
    assert!(f.rows[row].icon.is_some());
}

#[test]
fn a_figure_from_before_the_icons_still_opens() {
    let old = r#"{"family":"wheel","rows":[{"cells":["One",""]},{"cells":["Two",""]}]}"#;
    let f: Figure = serde_json::from_str(old).unwrap();
    assert_eq!(icons_of(&f), [None, None]);
}

fn with_icons() -> impl Iterator<Item = Family> {
    Family::ALL.into_iter().filter(|f| {
        let choices = f.start().choices(colors(Look::HOUSE));
        choices.iter().any(|c| c.id == "icons")
    })
}

/// The slide keeps its color, so the words and the parts are chosen for it.
#[test]
fn every_figure_reads_on_a_slide_of_another_color() {
    for look in Look::ALL {
        for ground in [0x000000, 0x12263F, 0x3A0A1B, 0x5A6B7C, 0xFFFFFF] {
            let colors = Colors {
                style: look.style_on(ground),
                ground,
            };
            let is_dark = crate::palette::contrast_ratio(ground, 0) < 4.5;
            let hues = hues(colors.style, ground);
            assert!(
                !is_dark
                    || hues
                        .iter()
                        .all(|&c| crate::palette::contrast_ratio(c, ground) >= 2.2),
                "{} on {ground:06X}: {hues:06X?}",
                look.id()
            );
            for family in Family::ALL {
                for f in variants(&family.start()) {
                    let what = format!(
                        "{} {:?} {} on {ground:06X}",
                        family.name(),
                        f.choices,
                        look.id()
                    );
                    check_texts(&f.plan(AREA, colors), ground, &what);
                }
            }
        }
    }
}

/// Whatever is picked, and whatever part is highlighted, an icon can be seen.
#[test]
fn every_icon_reads_on_what_is_behind_it() {
    for look in Look::ALL {
        for family in with_icons() {
            let mut f = family.start();
            f.apply(&Edit::Choose {
                id: "icons".into(),
                value: 1,
            })
            .unwrap();
            // Not every family has a middle or a highlight.
            let _ = f.apply(&Edit::Choose {
                id: "middle".into(),
                value: 2,
            });
            for highlight in [0, 2] {
                let _ = f.apply(&Edit::Choose {
                    id: "highlight".into(),
                    value: highlight,
                });
                let choices = f.choices(colors(look));
                let Some(Control::Colors { options, .. }) = choices
                    .iter()
                    .find(|c| c.id == "icon_color")
                    .map(|c| &c.control)
                else {
                    panic!("no icon color")
                };
                assert!(options.len() > 3 && options[0].rgb.is_none());
                let dark = options[2].rgb.unwrap();
                assert!(
                    options[2].name == "Dark"
                        && crate::palette::contrast_ratio(dark, 0xFFFFFF) > 7.0
                );
                for value in 0..options.len() as i32 {
                    let mut g = f.clone();
                    g.apply(&Edit::Choose {
                        id: "icon_color".into(),
                        value,
                    })
                    .unwrap();
                    let spots = g.plan(AREA, colors(look));
                    let icons: Vec<&Spot> = spots
                        .iter()
                        .filter(|s| s.name == "Icon" || s.name.ends_with(" icon"))
                        .collect();
                    assert!(icons.len() > 1);
                    for icon in icons {
                        let part = icon.name.strip_suffix(" icon").unwrap_or("Middle");
                        let under = spots
                            .iter()
                            .find(|s| s.name == part)
                            .and_then(|s| s.fill)
                            .unwrap();
                        let contrast = crate::palette::contrast_ratio(icon.fill.unwrap(), under);
                        assert!(
                            contrast >= 3.0,
                            "{} {} color {value}: {contrast:.1}",
                            look.id(),
                            icon.name
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn no_name_is_lost_with_icons_on() {
    for family in with_icons() {
        for n in family.parts().0..=family.parts().1 {
            for area in [AREA, SMALL] {
                let mut f = with_parts(family, n);
                f.apply(&Edit::Choose {
                    id: "icons".into(),
                    value: 1,
                })
                .unwrap();
                let spots = f.plan(area, colors(Look::HOUSE));
                let shown: Vec<&str> = spots
                    .iter()
                    .filter_map(|s| s.text.as_ref())
                    .flat_map(|t| &t.paragraphs)
                    .map(|p| p.text.as_str())
                    .collect();
                for row in &f.rows {
                    assert!(
                        shown.contains(&row.cells[0].as_str()),
                        "{} of {n} is missing at {}",
                        row.cells[0],
                        area.width
                    );
                }
            }
        }
    }
}

#[test]
fn a_loop_offers_no_turn_while_it_has_a_way_in_or_out() {
    let mut f = Family::Loop.start();
    let has = |f: &Figure, id: &str| f.choices(colors(Look::HOUSE)).iter().any(|c| c.id == id);
    assert!(!has(&f, "turn") && has(&f, "in1") && !has(&f, "in2") && has(&f, "out"));
    f.apply(&Edit::Choose {
        id: "ways_in".into(),
        value: 0,
    })
    .unwrap();
    f.apply(&Edit::Choose {
        id: "ways_out".into(),
        value: 0,
    })
    .unwrap();
    assert!(has(&f, "turn") && !has(&f, "in1") && !has(&f, "out"));
}

#[test]
fn the_frame_of_a_path_is_the_tight_box_of_its_curves() {
    let steps = vec![[(0.0, 0.0); 3], [(0.0, 10.0), (10.0, 10.0), (10.0, 0.0)]];
    let f = frame_of(&Outline::Path {
        steps,
        is_closed: false,
    });
    assert!((f.height - 7.5).abs() < 1e-9 && f.width == 10.0, "{f:?}");
}

#[test]
fn the_picture_shows_every_text() {
    let f = Family::Loop.start();
    let picture = svg(&f.plan(AREA, colors(Look::HOUSE)), 0xFFFFFF, "Aptos");
    assert!(picture.starts_with("<svg") && picture.ends_with("</svg>\n"));
    assert!(picture.contains("Listen") && picture.contains("viewBox=\"0 0 960 540\""));
}

fn looks() -> [Look; 3] {
    [Look::HOUSE, Look::SLATE, Look::CRIMSON]
}

/// The variants with few and many parts, and in groups where the family has them.
pub(super) fn all_figures(family: Family) -> Vec<Figure> {
    let (least, most) = family.parts();
    let mut bases = vec![family.start()];
    for n in [least, 5.clamp(least, most), most] {
        bases.push(with_parts(family, n));
    }
    if family.levels() > 0 && family != Family::Route && family != Family::Layers {
        for levels in 1..=family.levels() {
            bases.push(grouped(with_parts(family, 6.min(most)), 3, levels));
        }
    }
    bases.iter().flat_map(variants).collect()
}

#[test]
fn a_highlight_marks_one_and_sets_the_others_back() {
    let mut families = 0;
    for family in Family::ALL {
        let start = family.start().choices(colors(Look::HOUSE));
        let Some(id) = start
            .iter()
            .map(|c| c.id)
            .find(|&id| ["highlight", "strong", "pulled"].contains(&id))
        else {
            continue;
        };
        families += 1;
        for (mut f, look) in all_figures(family)
            .into_iter()
            .flat_map(|f| looks().map(|look| (f.clone(), look)))
        {
            f.choices.remove(id);
            for spot in f.plan(AREA, colors(look)) {
                assert!(
                    matches!(spot.state, State::Usual | State::Empty),
                    "{family:?} {}",
                    spot.name
                );
            }
            f.apply(&Edit::Choose {
                id: id.into(),
                value: 2,
            })
            .unwrap();
            let spots = f.plan(AREA, colors(look));
            // The row of a part, or with layers the heading of its layer.
            let group = |row: usize| {
                if family == Family::Layers {
                    (0..=row).rfind(|&i| f.rows[i].level > 0).unwrap_or(row)
                } else {
                    row
                }
            };
            let marked: Vec<usize> = spots
                .iter()
                .filter(|s| s.state == State::Marked)
                .map(|s| group(s.row.unwrap()))
                .collect();
            let what = format!("{family:?} {:?} {}", f.choices, look.id());
            assert!(!marked.is_empty(), "{what}: nothing marked");
            assert!(marked.iter().all(|&m| m == marked[0]), "{what}: {marked:?}");
            for spot in spots.iter().filter(|s| s.fill.is_some()) {
                let Some(row) = spot.row else { continue };
                let level = f.rows[row].level;
                if family == Family::Layers || level == 0 {
                    if group(row) != marked[0] && spot.state != State::Empty {
                        assert_eq!(spot.state, State::Back, "{what}: {}", spot.name);
                    }
                } else {
                    let holds = marked[0] > row
                        && f.rows[row + 1..=marked[0]].iter().all(|r| r.level < level);
                    let back = spot.role == Role::Ring && !holds;
                    let wanted = if back { State::Back } else { State::Usual };
                    assert_eq!(spot.state, wanted, "{what}: {}", spot.name);
                }
            }
        }
    }
    assert_eq!(families, 8);
}

#[test]
fn the_open_steps_of_a_meter_are_empty() {
    for f in variants(&with_parts(Family::Meters, 3)) {
        for value in [0.0_f64, 34.0, 50.0, 100.0] {
            let mut f = f.clone();
            for row in &mut f.rows {
                row.cells[1] = format!("{value}%");
            }
            let steps = match f.choice("steps", 10) {
                0 | 1 => 0,
                n => n as usize,
            };
            for look in looks() {
                let spots = f.plan(AREA, colors(look));
                for row in 0..3 {
                    let (empty, full): (Vec<&Spot>, Vec<&Spot>) = spots
                        .iter()
                        .filter(|s| s.row == Some(row) && s.fill.is_some())
                        .partition(|s| s.state == State::Empty);
                    let what = format!("{:?} {value} {}", f.choices, look.id());
                    if steps > 0 {
                        let shown = (value / 100.0 * steps as f64).round() as usize;
                        assert_eq!(full.len(), shown, "{what}");
                        assert_eq!(empty.len(), steps - shown, "{what}");
                    } else {
                        assert_eq!(full.len(), usize::from(value > 0.0), "{what}");
                        assert_eq!(empty.len(), usize::from(value < 100.0), "{what}");
                    }
                    assert!(
                        empty.iter().all(|e| full.iter().all(|s| s.fill != e.fill)),
                        "{what}"
                    );
                }
            }
        }
    }
}

#[test]
fn every_shape_has_the_role_of_its_kind() {
    use Role::*;
    let roles: [(Family, &[Role]); 14] = [
        (Family::Wheel, &[Part, Ring, Core, Line, Mark, Icon, Words]),
        (Family::Loop, &[Part, Core, Flow, Line, Mark, Icon, Words]),
        (Family::Route, &[Road, Line, Mark, Words]),
        (Family::Hub, &[Part, Core, Line, Mark, Icon, Words]),
        (Family::Cluster, &[Part, Line, Mark, Icon, Words]),
        (Family::Cards, &[Heading, Body, Icon, Words]),
        (Family::Ribbons, &[Heading, Fold, Words]),
        (Family::Board, &[Heading, Body, Measure, Words]),
        (Family::Layers, &[Layer, Tile, Line, Mark, Words]),
        (Family::Jigsaw, &[Part, Mark, Icon, Words]),
        (Family::Cogs, &[Part, Line, Mark, Icon, Words]),
        (Family::Meters, &[Part, Words]),
        (Family::Streams, &[Part, Core, Flow, Line, Words]),
        (Family::Overlaps, &[Area, Line, Mark, Words]),
    ];
    for (family, wanted) in roles {
        let mut shown = std::collections::HashSet::new();
        // Long texts send some of them to the side, with lines and dots.
        let mut long = family.start();
        for row in &mut long.rows {
            if let Some(cell) = row.cells.last_mut() {
                *cell = "A longer note that needs room of its own ".repeat(3);
            }
        }
        for f in all_figures(family).into_iter().chain([long]) {
            for area in [AREA, SMALL] {
                for spot in f.plan(area, colors(Look::HOUSE)) {
                    let what = format!("{family:?} {} {:?}", spot.name, spot.role);
                    let is_bare = spot.fill.is_none() && spot.line.is_none();
                    let is_open = matches!(
                        spot.outline,
                        Outline::Path {
                            is_closed: false,
                            ..
                        }
                    );
                    assert_eq!(is_bare, spot.role == Words, "{what}");
                    assert_eq!(is_open, matches!(spot.role, Road | Line), "{what}");
                    if spot.fill.is_some() {
                        assert!(!matches!(spot.role, Words | Road | Line), "{what}");
                    }
                    shown.insert(spot.role);
                }
            }
        }
        assert_eq!(shown, wanted.iter().copied().collect(), "{family:?}");
    }
}

#[test]
fn a_tint_knows_its_full_color() {
    let channels = |c: u32| [16, 8, 0].map(|shift| f64::from(c >> shift & 0xFF));
    // Whether `fill` lies on the straight mix from `from` to `to`.
    let is_between = |fill: u32, from: u32, to: u32| {
        let (p, a, b) = (channels(fill), channels(from), channels(to));
        let d = [0, 1, 2].map(|i| b[i] - a[i]);
        let long: f64 = d.iter().map(|x| x * x).sum();
        let along: f64 = (0..3).map(|i| (p[i] - a[i]) * d[i]).sum();
        let t = (along / long.max(1.0)).clamp(0.0, 1.0);
        (0..3).all(|i| (a[i] + d[i] * t - p[i]).abs() <= 2.0)
    };
    for family in Family::ALL {
        for f in all_figures(family) {
            for look in looks() {
                let paint = common::Paint::new(colors(look));
                let ends = [paint.ground, 0xFFFFFF, 0, paint.ink, look.style().ink];
                for spot in f.plan(AREA, colors(look)) {
                    let Some(fill) = spot.fill else { continue };
                    // Its ribbon is lifted a little when the hue is very dark.
                    let is_fold =
                        spot.role == Role::Fold && is_between(fill, mix(spot.own, 0xFFFFFF, 16), 0);
                    assert!(
                        is_fold || ends.iter().any(|&end| is_between(fill, spot.own, end)),
                        "{family:?} {} {:?} {}: {fill:06X} is no tint of {:06X}",
                        spot.name,
                        f.choices,
                        look.id(),
                        spot.own
                    );
                }
            }
        }
    }
}
