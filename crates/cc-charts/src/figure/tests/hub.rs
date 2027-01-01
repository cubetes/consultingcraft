//! The hub and the honeycomb.

use super::*;
use crate::figure::hub::number;

const HUB: Family = Family::Hub;
const COMB: Family = Family::Cluster;

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

fn plan(f: &Figure, area: Frame) -> Vec<Spot> {
    f.plan(area, colors(Look::HOUSE))
}

fn frame(spots: &[Spot], name: &str) -> Frame {
    let spot = spots.iter().find(|s| s.name == name);
    frame_of(&spot.unwrap_or_else(|| panic!("no {name}")).outline)
}

fn middle_of(f: Frame) -> Point {
    (f.x + f.width / 2.0, f.y + f.height / 2.0)
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn parts_at(f: &Figure, area: Frame) -> Vec<Point> {
    let spots = plan(f, area);
    (1..=f.parts().len())
        .map(|n| middle_of(frame(&spots, &format!("Part {n}"))))
        .collect()
}

#[test]
fn both_are_offered_by_the_names_the_user_knows() {
    assert_eq!((HUB.name(), COMB.name()), ("Hub", "Honeycomb"));
    assert_eq!(HUB.columns(), ["Name", "Text", "Size"]);
    let ids = |f: Family| -> Vec<&str> {
        let choices = f.start().choices(colors(Look::HOUSE));
        choices.iter().map(|c| c.id).collect()
    };
    assert_eq!(
        ids(HUB),
        [
            "shape",
            "size",
            "texts",
            "icons",
            "middle",
            "middle",
            "highlight"
        ]
    );
    assert_eq!(ids(COMB), ["texts", "icons", "highlight"]);
    let icon_middle = chosen(HUB.start(), "middle", 1);
    let choices = icon_middle.choices(colors(Look::HOUSE));
    assert!(choices.iter().any(|c| c.id == "icon") && choices.iter().any(|c| c.id == "icon_color"));
}

#[test]
fn numbers_are_read_however_they_are_typed() {
    for (text, wanted) in [
        ("40", Some(40.0)),
        ("1,200", Some(1200.0)),
        ("1.200,5", Some(1200.5)),
        ("12,5", Some(12.5)),
        ("€ 3.5m", Some(3.5)),
        ("45 %", Some(45.0)),
        ("1 200 000", Some(1200000.0)),
        ("about ten", None),
        ("", None),
    ] {
        assert_eq!(number(text), wanted, "{text}");
    }
}

#[test]
fn the_area_of_a_part_follows_its_number() {
    for shape in 0..3 {
        let mut f = chosen(with_parts(HUB, 4), "shape", shape);
        for (row, size) in f.rows.iter_mut().zip(["100", "50", "", "0"]) {
            row.cells.resize(3, String::new());
            row.cells[2] = size.into();
        }
        let widths = |f: &Figure| -> Vec<f64> {
            let spots = plan(f, AREA);
            (1..=4)
                .map(|n| {
                    let name = format!("Part {n}");
                    let spot = spots.iter().find(|s| s.name == name).unwrap();
                    // Across the direction it points to, so that the tip of an arrow does not count.
                    let across = frame_of(&spot.outline);
                    across.width.min(across.height)
                })
                .collect()
        };
        let even = widths(&f);
        assert!(
            even.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
            "{even:?}"
        );
        let by = widths(&chosen(f, "size", 1));
        for (n, area) in [(0, 1.0), (1, 0.725), (2, 0.72), (3, 0.45)] {
            let share = (by[n] / by[0]).powi(2);
            assert!(
                (share - area).abs() < 0.01,
                "shape {shape} part {n}: {share}"
            );
        }
    }
}

#[test]
fn the_links_of_a_hub_end_at_the_edges() {
    for shape in 0..2 {
        let f = chosen(HUB.start(), "shape", shape);
        let spots = plan(&f, AREA);
        let hub = frame(&spots, "Middle");
        for n in 1..=f.parts().len() {
            let name = format!("Part {n} link");
            let link = spots.iter().find(|s| s.name == name).unwrap();
            let ends = polygon(&link.outline);
            let part = frame(&spots, &format!("Part {n}"));
            assert!((distance(ends[0], middle_of(hub)) - hub.width / 2.0).abs() < 0.1);
            let from_part = distance(ends[1], middle_of(part));
            let half = part.width.max(part.height) / 2.0;
            assert!(
                from_part <= half + 0.1 && from_part >= half * 0.85,
                "{from_part} {half}"
            );
        }
    }
}

#[test]
fn arrows_point_at_the_middle() {
    let f = chosen(HUB.start(), "shape", 2);
    let spots = plan(&f, AREA);
    let hub = frame(&spots, "Middle");
    let center = middle_of(hub);
    assert!(!spots.iter().any(|s| s.name.ends_with(" link")));
    for n in 1..=f.parts().len() {
        let name = format!("Part {n}");
        let part = spots.iter().find(|s| s.name == name).unwrap();
        let points = polygon(&part.outline);
        let near = points
            .iter()
            .map(|&p| distance(p, center))
            .fold(f64::MAX, f64::min);
        let far = points
            .iter()
            .map(|&p| distance(p, center))
            .fold(0.0, f64::max);
        // Longer towards the middle than away from it, and short of it.
        let body = frame(&spots, &format!("Part {n} name"));
        let at = distance(middle_of(body), center);
        assert!(at - near > (far - at) * 1.2, "{near} {at} {far}");
        assert!(near > hub.width / 2.0 + 2.0, "{near}");
    }
}

#[test]
fn a_leader_of_a_small_part_starts_on_its_edge() {
    let mut f = chosen(chosen(with_parts(HUB, 5), "size", 1), "texts", 1);
    for (row, size) in f.rows.iter_mut().zip(["100", "5", "30", "5", "60"]) {
        row.cells.resize(3, String::new());
        row.cells[2] = size.into();
    }
    let spots = plan(&f, AREA);
    for n in 1..=5 {
        let part = frame(&spots, &format!("Part {n}"));
        let dot = middle_of(frame(&spots, &format!("Part {n} dot")));
        let off = distance(dot, middle_of(part)) - part.width / 2.0;
        assert!(off.abs() < 0.1, "part {n}: {off}");
    }
}

/// Every hexagon of the comb has a neighbor at the one distance that leaves the gap, and none is closer.
#[test]
fn the_hexagons_of_a_honeycomb_touch_with_an_even_gap() {
    for n in 2..=14 {
        for area in [AREA, SMALL] {
            let at = parts_at(&with_parts(COMB, n), area);
            let nearest: Vec<f64> = (0..n)
                .map(|i| {
                    (0..n)
                        .filter(|&j| j != i)
                        .map(|j| distance(at[i], at[j]))
                        .fold(f64::MAX, f64::min)
                })
                .collect();
            assert!(
                nearest.iter().all(|d| (d - nearest[0]).abs() < 0.01),
                "{n}: {nearest:?}"
            );
            let spots = plan(&with_parts(COMB, n), area);
            let across = frame(&spots, "Part 1").width;
            assert!(
                nearest[0] > across && nearest[0] - across < 6.0,
                "{n}: {across}"
            );
        }
    }
}

#[test]
fn a_honeycomb_reads_left_to_right_and_top_to_bottom_in_at_most_four_rows() {
    for n in 2..=14 {
        for texts in 0..3 {
            let at = parts_at(&chosen(with_parts(COMB, n), "texts", texts), AREA);
            let mut rows = 1;
            for pair in at.windows(2) {
                if (pair[1].1 - pair[0].1).abs() < 0.01 {
                    assert!(pair[1].0 > pair[0].0, "{n}: {at:?}");
                } else {
                    assert!(pair[1].1 > pair[0].1, "{n}: {at:?}");
                    rows += 1;
                }
            }
            assert!(rows <= 4, "{n}: {rows} rows");
        }
    }
}

/// With texts beside, every hexagon has a free edge: two rows at most, the lines straight up or down.
#[test]
fn texts_beside_a_honeycomb_stand_above_and_below_it() {
    for n in 2..=14 {
        let f = chosen(with_parts(COMB, n), "texts", 1);
        let spots = plan(&f, AREA);
        for i in 1..=n {
            let part = frame(&spots, &format!("Part {i}"));
            let name = format!("Part {i} line");
            let line = polygon(&spots.iter().find(|s| s.name == name).unwrap().outline);
            assert!((line[0].0 - line[1].0).abs() < 0.01, "{n}: {line:?}");
            assert!((line[0].0 - middle_of(part).0).abs() < 0.01);
            let text = frame(&spots, &format!("Part {i} text"));
            assert!(text.y >= part.y + part.height || text.y + text.height <= part.y);
        }
    }
}

#[test]
fn a_group_has_one_hue_and_its_name_in_the_key() {
    let f = grouped(with_parts(COMB, 7), 3, 1);
    let spots = plan(&f, AREA);
    let fill = |name: &str| spots.iter().find(|s| s.name == name).unwrap().fill;
    assert_eq!(fill("Part 1"), fill("Part 3"));
    assert_ne!(fill("Part 3"), fill("Part 4"));
    for (i, name) in ["Team 1", "Team 2", "Team 3"].iter().enumerate() {
        let key = format!("Group {} name", i + 1);
        let text = spots.iter().find(|s| s.name == key).unwrap().text.clone();
        assert_eq!(&text.unwrap().paragraphs[0].text, name);
        assert!(fill(&format!("Group {}", i + 1)).is_some());
    }
}

#[test]
fn an_icon_stands_above_the_name_in_a_part() {
    for family in [HUB, COMB] {
        let f = chosen(family.start(), "icons", 1);
        let spots = plan(&f, AREA);
        for n in 1..=f.parts().len() {
            let part = frame(&spots, &format!("Part {n}"));
            let icon = frame(&spots, &format!("Part {n} icon"));
            let name = frame(&spots, &format!("Part {n} name"));
            assert!(icon.y + icon.height <= name.y + 0.5, "{family:?}");
            assert!(icon.y >= part.y && name.y + name.height <= part.y + part.height);
        }
    }
}

#[test]
fn a_table_with_sizes_fills_the_third_column() {
    let mut f = HUB.start();
    f.apply(&Edit::Paste {
        text: "One\tfirst\t40\nTwo\tsecond\t1,200\n".into(),
    })
    .unwrap();
    assert_eq!(f.rows[1].cells, ["Two", "second", "1,200"]);
}

#[test]
fn sizes_by_number_change_nothing_while_there_is_no_number() {
    let f = with_parts(HUB, 6);
    assert_eq!(plan(&chosen(f.clone(), "size", 1), AREA), plan(&f, AREA));
}

#[test]
fn the_key_stands_right_above_the_honeycomb() {
    // One wide row: there is much free space above and below it.
    let spots = plan(&grouped(with_parts(COMB, 5), 2, 1), AREA);
    let key = frame(&spots, "Group 1 name");
    let gap = frame(&spots, "Part 1").y - (key.y + key.height);
    assert!((0.0..=12.0).contains(&gap), "{gap}");
}
