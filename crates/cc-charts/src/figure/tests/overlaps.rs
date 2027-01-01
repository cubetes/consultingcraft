//! The overlaps.

use super::*;

/// `n` circles with a short text in every overlap that has a field.
fn circles(n: usize) -> Figure {
    let mut f = with_parts(Family::Overlaps, n);
    f.words.clear();
    for id in fields(&f) {
        f.words.insert(id.into(), format!("In {}", &id[1..]));
    }
    f
}

fn fields(f: &Figure) -> Vec<&'static str> {
    f.choices(colors(Look::HOUSE))
        .iter()
        .map(|c| c.id)
        .collect()
}

fn area_of(points: &[Point]) -> f64 {
    let n = points.len();
    let twice: f64 = (0..n)
        .map(|i| points[i].0 * points[(i + 1) % n].1 - points[(i + 1) % n].0 * points[i].1)
        .sum();
    twice.abs() / 2.0
}

#[test]
fn every_overlap_that_can_hold_a_text_has_a_field() {
    assert_eq!(fields(&circles(2)), ["o12"]);
    assert_eq!(fields(&circles(3)), ["o12", "o13", "o23", "o123"]);
    assert_eq!(fields(&circles(4)), ["o12", "o23", "o34", "o14", "o1234"]);
    let labels: Vec<String> = circles(3)
        .choices(colors(Look::HOUSE))
        .iter()
        .map(|c| c.label.to_string())
        .collect();
    assert_eq!(
        labels,
        [
            "Part 1 and Part 2",
            "Part 1 and Part 3",
            "Part 2 and Part 3",
            "All three"
        ]
    );
}

/// The regions that make up a circle are as large as the circle, and there is each of them once.
#[test]
fn the_regions_of_a_circle_add_up_to_the_circle() {
    for (n, regions) in [(2, 3), (3, 7), (4, 13)] {
        let spots = circles(n).plan(AREA, colors(Look::HOUSE));
        let filled: Vec<(String, Vec<Point>)> = spots
            .iter()
            .filter(|s| s.fill.is_some())
            .map(|s| {
                let mask = if let Some(id) = s.name.strip_prefix("Overlap ") {
                    id
                } else {
                    &s.name["Part ".len()..]
                };
                (mask.to_string(), polygon(&s.outline))
            })
            .collect();
        assert_eq!(filled.len(), regions, "{n} circles");
        for circle in 1..=n {
            let mine: Vec<&Vec<Point>> = filled
                .iter()
                .filter(|r| r.0.contains(&circle.to_string()))
                .map(|r| &r.1)
                .collect();
            let xs = mine.iter().flat_map(|p| p.iter().map(|q| q.0));
            let width = xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min);
            let whole = std::f64::consts::PI * width * width / 4.0;
            let sum: f64 = mine.iter().map(|p| area_of(p)).sum();
            assert!(
                (sum / whole - 1.0).abs() < 0.01,
                "circle {circle} of {n}: {}",
                sum / whole
            );
        }
    }
}

#[test]
fn a_short_text_is_shown_in_every_overlap() {
    for n in 2..=4 {
        for area in [AREA, SMALL] {
            let mut f = circles(n);
            // The middle of four circles is the smallest region there is.
            if n == 4 {
                f.words.insert("o1234".into(), "Sweet spot".into());
            }
            let spots = f.plan(area, colors(Look::HOUSE));
            for id in fields(&f) {
                let name = format!("Overlap {} words", &id[1..]);
                let spot = spots
                    .iter()
                    .find(|s| s.name == name)
                    .unwrap_or_else(|| panic!("{name} of {n} at {}", area.width));
                assert_eq!(
                    spot.text.as_ref().unwrap().paragraphs[0].source,
                    Some(Source::Words(id.into()))
                );
            }
        }
    }
}

#[test]
fn the_texts_of_the_overlaps_follow_their_circles() {
    let words = |f: &Figure| {
        f.words
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
    let mut f = circles(3);
    // The last circle goes in front: what was between 1 and 2 is between 2 and 3.
    f.apply(&Edit::Move { row: 2, to: 0 }).unwrap();
    assert_eq!(
        words(&f),
        [
            pair("o12", "In 13"),
            pair("o123", "In 123"),
            pair("o13", "In 23"),
            pair("o23", "In 12")
        ]
    );
    f.apply(&Edit::Delete { row: 0 }).unwrap();
    assert_eq!(words(&f), [pair("o12", "In 12")]);
    f.apply(&Edit::AddPart { after: Some(0) }).unwrap();
    assert_eq!(words(&f), [pair("o13", "In 12")]);
}

#[test]
fn a_pasted_list_keeps_the_texts_of_the_overlaps() {
    let mut f = circles(3);
    let before = f.words.clone();
    f.apply(&Edit::Paste {
        text: "A\nB\nC".into(),
    })
    .unwrap();
    assert_eq!(f.words, before);
}

#[test]
fn overlaps_say_in_good_words_how_many_circles_they_hold() {
    let mut f = circles(2);
    assert_eq!(
        f.apply(&Edit::Delete { row: 0 }).unwrap_err(),
        "A diagram of overlaps has at least 2 circles."
    );
}

#[test]
fn a_text_typed_in_an_overlap_lands_in_its_field() {
    let mut f = circles(3);
    let spots = f.plan(AREA, colors(Look::HOUSE));
    let mut typed = live(&spots);
    typed.insert("Overlap 123 words".into(), "Do it".into());
    assert!(f.adopt(&spots, &typed));
    assert_eq!(f.words("o123"), "Do it");
}

#[test]
fn overlaps_are_tidy_with_every_count_and_long_texts() {
    for n in 2..=4 {
        let mut long = circles(n);
        for row in &mut long.rows {
            row.cells = vec![
                "Extraordinarily comprehensive capability".into(),
                "A very long explanation that goes on and on about everything\nand then has a second phrase too".into(),
            ];
        }
        for text in long.words.values_mut() {
            *text = "Something far too long for the little room that two circles share".into();
        }
        for area in [AREA, SMALL] {
            check(&circles(n), area, Look::HOUSE, true);
            check(&circles(n), area, Look::SLATE, true);
            check_places(&long.plan(area, colors(Look::HOUSE)), area, "long overlaps");
        }
    }
}
