//! The jigsaw.

use super::*;

fn pieces(n: usize) -> Figure {
    with_parts(Family::Jigsaw, n)
}

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

fn outline(spots: &[Spot], name: &str) -> Vec<Point> {
    polygon(&spots.iter().find(|s| s.name == name).unwrap().outline)
}

fn usual_columns(f: &Figure) -> i32 {
    let choice = f
        .choices(colors(Look::HOUSE))
        .into_iter()
        .find(|c| c.id == "columns");
    match choice.unwrap().control {
        Control::Slide { value, .. } => value,
        _ => panic!("no slide"),
    }
}

#[test]
fn the_usual_grid_is_wider_than_high() {
    for (n, columns) in [(2, 2), (4, 2), (6, 3), (8, 4), (9, 3), (12, 4), (16, 4)] {
        assert_eq!(usual_columns(&pieces(n)), columns, "{n} pieces");
    }
}

/// Every point of a knob lies on the edge of the piece next to it too.
#[test]
fn neighbors_share_their_edge_exactly() {
    let spots = chosen(pieces(4), "columns", 2).plan(AREA, colors(Look::HOUSE));
    let (a, b) = (outline(&spots, "Part 1"), outline(&spots, "Part 2"));
    let shared = a
        .iter()
        .filter(|p| b.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) < 0.01))
        .count();
    assert!(shared > 40, "{shared}");
}

#[test]
fn outer_edges_are_straight() {
    let spots = chosen(pieces(5), "columns", 3).plan(AREA, colors(Look::HOUSE));
    let frames: Vec<Frame> = (1..=5)
        .map(|n| {
            let name = format!("Part {n}");
            frame_of(&spots.iter().find(|s| s.name == name).unwrap().outline)
        })
        .collect();
    let top = frames.iter().map(|f| f.y).fold(f64::MAX, f64::min);
    // Part 3 stands above the empty place of the short row: it ends straight, level with no knob below.
    let third = outline(&spots, "Part 3");
    let low = third.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    assert!(third.iter().filter(|p| (p.1 - low).abs() < 0.01).count() >= 2);
    assert!(third.iter().filter(|p| (p.1 - top).abs() < 0.01).count() >= 2);
}

#[test]
fn a_pulled_piece_stands_apart_inside_the_area_with_a_hole_behind_it() {
    for n in [2, 5, 9, 16] {
        for k in 1..=n {
            for area in [AREA, SMALL] {
                let f = chosen(pieces(n), "pulled", k as i32);
                let spots = f.plan(area, colors(Look::HOUSE));
                check(&f, area, Look::HOUSE, true);
                let piece = outline(&spots, &format!("Part {k}"));
                let hole = outline(&spots, "Hole");
                assert!((piece[0].0 - hole[0].0).hypot(piece[0].1 - hole[0].1) > 3.0);
                for other in (1..=n).filter(|&o| o != k) {
                    let other = outline(&spots, &format!("Part {other}"));
                    let on = piece.iter().any(|&p| is_within(&other, p))
                        || other.iter().any(|&p| is_within(&piece, p));
                    assert!(!on, "{n} pieces, {k} pulled, {} wide", area.width);
                }
            }
        }
    }
}

#[test]
fn the_pulled_piece_stays_the_same_when_the_list_changes() {
    let mut f = chosen(pieces(4), "pulled", 3);
    f.apply(&Edit::Move { row: 2, to: 0 }).unwrap();
    assert_eq!(f.choices["pulled"], 1);
    f.apply(&Edit::Delete { row: 0 }).unwrap();
    assert!(!f.choices.contains_key("pulled"));
}

#[test]
fn pieces_with_icons_show_each_its_own() {
    let f = chosen(Family::Jigsaw.start(), "icons", 1);
    let spots = f.plan(AREA, colors(Look::HOUSE));
    for n in 1..=f.parts().len() {
        for what in ["icon", "name"] {
            let name = format!("Part {n} {what}");
            assert!(spots.iter().any(|s| s.name == name), "{name}");
        }
    }
    check(&f, AREA, Look::HOUSE, true);
}

#[test]
fn texts_that_stand_beside_leave_numbers_in_the_pieces() {
    let spots = chosen(pieces(6), "texts", 1).plan(AREA, colors(Look::HOUSE));
    for n in 1..=6 {
        let find = |name: String| spots.iter().find(|s| s.name == name).unwrap();
        let inside = find(format!("Part {n} name")).text.as_ref().unwrap();
        assert_eq!(inside.paragraphs[0].text, n.to_string());
        find(format!("Part {n} chip"));
        find(format!("Part {n} text"));
    }
}
