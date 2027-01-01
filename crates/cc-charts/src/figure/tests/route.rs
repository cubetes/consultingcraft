//! The route.

use super::*;
use crate::figure::route::{date_of, plan_on};

fn route(stops: &[(&str, &str)]) -> Figure {
    let mut f = Family::Route.start();
    f.rows = stops
        .iter()
        .map(|&(date, name)| Row {
            cells: vec![date.into(), name.into(), format!("About {name}")],
            ..Row::default()
        })
        .collect();
    f
}

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

/// The middles of the markers, in the order of the list.
fn stops_at(f: &Figure, area: Frame) -> Vec<Point> {
    let spots = f.plan(area, colors(Look::HOUSE));
    (1..=f.parts().len())
        .map(|n| {
            let name = format!("Part {n} marker");
            let frame = frame_of(&spots.iter().find(|s| s.name == name).unwrap().outline);
            (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
        })
        .collect()
}

#[test]
fn dates_are_read_in_the_usual_ways() {
    let day = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d);
    for (text, wanted) in [
        ("2026-03-12", day(2026, 3, 12)),
        ("12.03.2026", day(2026, 3, 12)),
        ("12/03/2026", day(2026, 3, 12)),
        ("12 Mar 2026", day(2026, 3, 12)),
        ("12. March, 2026", day(2026, 3, 12)),
        ("Mar 2026", day(2026, 3, 1)),
        ("March 2026", day(2026, 3, 1)),
        ("Sept. 2026", day(2026, 9, 1)),
        ("Q2 2026", day(2026, 4, 1)),
        ("H2 2026", day(2026, 7, 1)),
        ("2026", day(2026, 1, 1)),
        ("soon", None),
        ("Q5 2026", None),
        ("31.02.2026", None),
        ("12 Marble 2026", None),
        ("Week 12", None),
        ("", None),
    ] {
        assert_eq!(date_of(text), wanted, "{text}");
    }
}

#[test]
fn by_date_stops_stand_at_their_real_distance() {
    let f = route(&[("Jan 2026", "A"), ("Feb 2026", "B"), ("Dec 2026", "C")]);
    let even = stops_at(&f, AREA);
    assert!((even[1].0 - even[0].0 - (even[2].0 - even[1].0)).abs() < 0.01);
    let x = stops_at(&chosen(f, "spacing", 1), AREA);
    let share = (x[1].0 - x[0].0) / (x[2].0 - x[0].0);
    assert!((share - 31.0 / 334.0).abs() < 0.01, "{share}");
}

#[test]
fn a_stop_without_a_date_stands_midway_and_one_step_further_at_an_end() {
    let f = route(&[
        ("1.1.2026", "A"),
        ("", "B"),
        ("11.1.2026", "C"),
        ("21.1.2026", "D"),
        ("later", "E"),
    ]);
    let x = stops_at(&chosen(f, "spacing", 1), AREA);
    let step = x[1].0 - x[0].0;
    for pair in x.windows(2).take(2) {
        assert!((pair[1].0 - pair[0].0 - step).abs() < 0.01, "{x:?}");
    }
    // Days 1, 6, 11, 21 and one usual step of 10 days further.
    assert!(
        (x[3].0 - x[2].0 - 2.0 * step).abs() < 0.01 && (x[4].0 - x[3].0 - 2.0 * step).abs() < 0.01,
        "{x:?}"
    );
}

#[test]
fn stops_on_nearly_the_same_day_keep_apart() {
    let f = route(&[
        ("1 Jan 2026", "A"),
        ("1 Mar 2027", "B"),
        ("2 Mar 2027", "C"),
        ("3 Mar 2027", "D"),
        ("31 Dec 2027", "E"),
    ]);
    for area in [AREA, SMALL] {
        let spots = chosen(f.clone(), "spacing", 1).plan(area, colors(Look::HOUSE));
        let marker = frame_of(
            &spots
                .iter()
                .find(|s| s.name == "Part 1 marker")
                .unwrap()
                .outline,
        );
        let x = stops_at(&chosen(f.clone(), "spacing", 1), area);
        for pair in x.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= marker.width + 3.0, "{x:?}");
        }
    }
}

#[test]
fn dates_out_of_order_stand_by_date_and_the_list_keeps_its_order() {
    let f = route(&[("Jan 2026", "A"), ("Dec 2026", "B"), ("Jun 2026", "C")]);
    let by_date = chosen(f.clone(), "spacing", 1);
    assert_eq!(by_date.rows, f.rows);
    let x = stops_at(&by_date, AREA);
    assert!(x[0].0 < x[2].0 && x[2].0 < x[1].0, "{x:?}");
}

#[test]
fn with_fewer_than_two_different_dates_the_stops_stand_even() {
    let f = route(&[("Jan 2026", "A"), ("soon", "B"), ("Jan 2026", "C")]);
    assert_eq!(
        stops_at(&chosen(f.clone(), "spacing", 1), AREA),
        stops_at(&f, AREA)
    );
}

#[test]
fn today_is_drawn_only_by_date_and_within_the_route() {
    let f = route(&[("Jan 2026", "A"), ("Jun 2026", "B"), ("Dec 2026", "C")]);
    let on = |f: &Figure, month| {
        let today = chrono::NaiveDate::from_ymd_opt(2026, month, 15).unwrap();
        plan_on(f, AREA, colors(Look::HOUSE), today)
            .iter()
            .any(|s| s.name == "Today words")
    };
    let has = |f: &Figure| {
        f.choices(colors(Look::HOUSE))
            .iter()
            .any(|c| c.id == "today")
    };
    assert!(!has(&f));
    let by_date = chosen(f, "spacing", 1);
    assert!(has(&by_date) && !on(&by_date, 3));
    let shown = chosen(by_date, "today", 1);
    assert!(on(&shown, 3) && !on(&shown, 12), "past the last stop");
}

fn fork_value(f: &Figure) -> i32 {
    match f
        .choices(colors(Look::HOUSE))
        .into_iter()
        .find(|c| c.id == "fork")
        .unwrap()
        .control
    {
        Control::Menu { value, .. } => value,
        other => panic!("{other:?}"),
    }
}

/// Levels and names.
fn list(f: &Figure) -> Vec<(u8, &str)> {
    f.rows
        .iter()
        .map(|r| (r.level, r.cells[1].as_str()))
        .collect()
}

fn abcd() -> Figure {
    route(&[("", "A"), ("", "B"), ("", "C"), ("", "D")])
}

#[test]
fn the_fork_is_read_from_the_list_and_moves_its_border() {
    let f = chosen(abcd(), "fork", 2);
    assert_eq!(
        list(&f),
        [
            (0, "A"),
            (0, "B"),
            (1, "First way"),
            (0, "C"),
            (0, "D"),
            (1, "Second way"),
            (0, "Stop 5")
        ]
    );
    assert_eq!(fork_value(&f), 2);
    assert!(
        f.choices.is_empty(),
        "the fork is in the list, not among the choices"
    );
    let f = chosen(f, "fork", 1);
    assert_eq!(list(&f)[..3], [(0, "A"), (1, "First way"), (0, "B")]);
    assert_eq!((f.parts().len(), fork_value(&f)), (5, 1));
    // Behind a stop of the second way there is nothing left to split: a new stop takes the second way.
    let f = chosen(f, "fork", 4);
    assert_eq!(
        list(&f)[4..],
        [
            (1, "First way"),
            (0, "Stop 5"),
            (1, "Second way"),
            (0, "Stop 6")
        ]
    );
    let f = chosen(f, "fork", 0);
    assert_eq!(
        list(&f),
        [
            (0, "A"),
            (0, "B"),
            (0, "C"),
            (0, "D"),
            (0, "Stop 5"),
            (0, "Stop 6")
        ]
    );
}

#[test]
fn a_new_group_is_a_fork_and_a_route_splits_only_once() {
    let mut f = abcd();
    assert_eq!(
        f.apply(&Edit::AddGroup { after: Some(1) }).unwrap(),
        Some(2)
    );
    assert_eq!(fork_value(&f), 2);
    let before = f.clone();
    let error = f.apply(&Edit::AddGroup { after: Some(0) }).unwrap_err();
    assert_eq!(
        (error.as_str(), &f),
        (
            "A route splits once. Choose where under \"Fork after\".",
            &before
        )
    );
    for after in [None, Some(3)] {
        let mut g = abcd();
        g.apply(&Edit::AddGroup { after }).unwrap();
        assert_eq!(fork_value(&g), 3, "behind the last but one");
    }
}

#[test]
fn deleting_a_way_or_emptying_it_leaves_a_plain_route() {
    for row in [2, 5, 6] {
        let mut f = chosen(abcd(), "fork", 2);
        f.apply(&Edit::Delete { row }).unwrap();
        assert!(f.rows.iter().all(|r| r.level == 0), "{row}: {:?}", list(&f));
    }
    // The last stop of the common way goes: the first of a way takes its place.
    let mut f = chosen(abcd(), "fork", 1);
    f.apply(&Edit::Delete { row: 0 }).unwrap();
    assert_eq!(list(&f)[..3], [(0, "B"), (1, "First way"), (0, "C")]);
    // A way moved to the front.
    let mut f = chosen(abcd(), "fork", 1);
    f.apply(&Edit::Move { row: 6, to: 0 }).unwrap();
    let headings = f.rows.iter().filter(|r| r.level == 1).count();
    assert!(
        headings == 0 || (headings == 2 && f.rows[0].level == 0),
        "{:?}",
        list(&f)
    );
}

#[test]
fn a_route_speaks_of_stops() {
    let mut f = Family::Route.start();
    let row = f.apply(&Edit::AddPart { after: Some(1) }).unwrap().unwrap();
    assert_eq!(f.rows[row].cells, ["", "Stop 7", ""]);
    let mut full = route(&[("", "x"); 14]);
    let before = full.clone();
    for edit in [
        Edit::AddPart { after: None },
        Edit::AddGroup { after: Some(3) },
    ] {
        assert_eq!(
            full.apply(&edit).unwrap_err(),
            "A route holds 14 stops at most."
        );
    }
    assert!(full
        .apply(&Edit::Choose {
            id: "fork".into(),
            value: 3
        })
        .is_err());
    assert_eq!(full, before);
    let mut two = route(&[("", "a"), ("", "b")]);
    assert_eq!(
        two.apply(&Edit::Delete { row: 0 }).unwrap_err(),
        "A route has at least 2 stops."
    );
}

#[test]
fn a_pasted_table_gives_dates_names_and_texts() {
    let cells = |text: &str| -> Vec<Vec<String>> {
        let mut f = Family::Route.start();
        f.apply(&Edit::Paste { text: text.into() }).unwrap();
        f.rows.into_iter().map(|r| r.cells).collect()
    };
    assert_eq!(
        cells("May 2026\tPilot\tOne site\n\tRollout\t"),
        [["May 2026", "Pilot", "One site"], ["", "Rollout", ""]]
    );
    assert_eq!(
        cells("May 2026\tPilot\nQ3 2026\tRollout\n\tReview"),
        [
            ["May 2026", "Pilot", ""],
            ["Q3 2026", "Rollout", ""],
            ["", "Review", ""]
        ]
    );
    assert_eq!(
        cells("Pilot\tOne site\nRollout\tAll sites"),
        [["", "Pilot", "One site"], ["", "Rollout", "All sites"]]
    );
    assert_eq!(
        cells("• Pilot\n• Rollout"),
        [["", "Pilot", ""], ["", "Rollout", ""]]
    );
}

#[test]
fn in_a_fork_the_upper_way_has_its_texts_above_and_the_lower_one_below() {
    for texts in 0..3 {
        let f = chosen(chosen(abcd(), "fork", 1), "texts", texts);
        let at = stops_at(&f, AREA);
        let spots = f.plan(AREA, colors(Look::HOUSE));
        for (n, stop) in at.iter().enumerate().skip(1) {
            let name = format!("Part {} name", n + 1);
            let room = spots
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .text
                .as_ref()
                .unwrap()
                .room;
            let is_upper = n < 4;
            assert_eq!(is_upper, stop.1 < at[0].1);
            assert_eq!(is_upper, room.y + room.height < stop.1, "{name}");
        }
    }
}

/// No text lies on a line: not on the route, not on the lines to the texts, not on the line of today.
fn check_lines(spots: &[Spot], what: &str) {
    for line in spots
        .iter()
        .filter(|s| s.fill.is_none() && s.line.is_some())
    {
        let half = line.line.unwrap().weight_pt / 2.0;
        let path = polygon(&line.outline);
        for text in spots.iter().filter(|s| s.text.is_some()) {
            let room = text.text.as_ref().unwrap().room;
            for a in path.windows(2) {
                for k in 0..=200 {
                    let t = k as f64 / 200.0;
                    let p = (
                        a[0].0 + (a[1].0 - a[0].0) * t,
                        a[0].1 + (a[1].1 - a[0].1) * t,
                    );
                    let inside = p.0 > room.x - half + 0.5
                        && p.0 < room.x + room.width + half - 0.5
                        && p.1 > room.y - half + 0.5
                        && p.1 < room.y + room.height + half - 0.5;
                    assert!(!inside, "{what}: {} runs over {}", line.name, text.name);
                }
            }
        }
    }
}

#[test]
fn the_route_stays_tidy_forked_and_by_date() {
    let day = chrono::NaiveDate::from_ymd_opt(2026, 6, 20).unwrap();
    for n in [2, 3, 6, 9, 13] {
        for fork in [0, 1, n as i32 / 2, n as i32 - 1] {
            for (by_date, texts) in [(0, 2), (1, 2), (1, 0), (0, 1)] {
                let mut f = with_parts(Family::Route, n);
                f = chosen(f, "fork", fork.min(n as i32 - 1));
                f = chosen(chosen(f, "spacing", by_date), "texts", texts);
                if by_date == 1 {
                    f = chosen(f, "today", 1);
                }
                for area in [AREA, SMALL] {
                    let what = format!(
                        "{n} stops, fork {fork}, date {by_date}, texts {texts}, {}",
                        area.width
                    );
                    let spots = plan_on(&f, area, colors(Look::HOUSE), day);
                    check_places(&spots, area, &what);
                    check_leaders(&spots, &what);
                    check_lines(&spots, &what);
                    check_texts(&spots, Look::HOUSE.style().ground, &what);
                }
            }
        }
    }
}

#[test]
fn uneven_dates_and_a_day_near_a_stop_stay_tidy() {
    let uneven = [
        "Jan 2026", "Feb 2026", "Jun 2026", "Q3 2026", "Nov 2026", "Mar 2027",
    ];
    let week = [
        "Jan 2026",
        "8 Jun 2026",
        "10 Jun 2026",
        "12 Jun 2026",
        "Jan 2027",
        "Dec 2027",
    ];
    for (dates, month, day) in [(uneven, 10, 30), (week, 12, 23)] {
        let mut f = Family::Route.start();
        for (row, date) in f.rows.iter_mut().zip(dates) {
            row.cells[0] = date.into();
        }
        let f = chosen(chosen(f, "spacing", 1), "today", 1);
        let today = chrono::NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        for area in [AREA, SMALL] {
            let what = format!("{dates:?} {}", area.width);
            let spots = plan_on(&f, area, colors(Look::HOUSE), today);
            check_places(&spots, area, &what);
            check_leaders(&spots, &what);
            check_lines(&spots, &what);
            check_texts(&spots, Look::HOUSE.style().ground, &what);
            assert!(spots.iter().any(|s| s.name == "Today words"), "{what}");
            // One stop with little room beside today costs nobody their date.
            for date in dates {
                let shown = spots
                    .iter()
                    .filter_map(|s| s.text.as_ref())
                    .flat_map(|t| &t.paragraphs);
                assert!(
                    shown.into_iter().any(|p| p.text == date),
                    "{what}: {date} is missing"
                );
            }
        }
    }
}
