//! The meters.

use super::*;
use crate::figure::meters::{number, read};

fn meters(list: &[(&str, &str, &str)]) -> Figure {
    let mut f = Family::Meters.start();
    f.rows = list
        .iter()
        .map(|&(name, value, text)| Row {
            cells: vec![name.into(), value.into(), text.into()],
            ..Row::default()
        })
        .collect();
    f
}

fn sample(n: usize) -> Figure {
    let values = ["72 %", "45", "88", "8", "100 %", "0"];
    let list: Vec<(&str, &str, &str)> = (0..n)
        .map(|i| ("Quality", values[i], "Right the first time"))
        .collect();
    meters(&list)
}

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

fn spot<'a>(spots: &'a [Spot], name: &str) -> &'a Spot {
    spots
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn count(spots: &[Spot], start: &str, rgb_of: Option<u32>) -> usize {
    spots
        .iter()
        .filter(|s| s.name.starts_with(start) && s.fill != rgb_of)
        .count()
}

#[test]
fn numbers_are_read_with_points_commas_and_percent_signs() {
    for (text, wanted) in [
        ("72", Some(72.0)),
        ("72 %", Some(72.0)),
        ("72,5%", Some(72.5)),
        (" 1 200 ", Some(1200.0)),
        ("-5", Some(-5.0)),
        ("", None),
        ("soon", None),
        ("NaN", None),
        ("inf", None),
    ] {
        assert_eq!(number(text), wanted, "{text}");
    }
}

#[test]
fn values_are_read_as_parts_of_a_hundred() {
    let of = |values: &[&str]| {
        read(&meters(
            &values.iter().map(|&v| ("A", v, "")).collect::<Vec<_>>(),
        ))
    };
    assert_eq!(
        of(&["72", "72 %", "140", "-3", "n/a"]),
        [Some(72.0), Some(72.0), Some(100.0), Some(0.0), None]
    );
    // All below 1, written as parts of a whole.
    assert_eq!(
        of(&["0.72", "0,4", "0"]),
        [Some(72.0), Some(40.0), Some(0.0)]
    );
    // One percent sign or one larger number, and a small number is a small number.
    assert_eq!(of(&["0.5", "20 %"]), [Some(0.5), Some(20.0)]);
    assert_eq!(of(&["0.5", "20"]), [Some(0.5), Some(20.0)]);
}

#[test]
fn a_value_that_cannot_be_read_gives_an_empty_meter_with_a_dash() {
    for form in 0..3 {
        let f = chosen(
            chosen(meters(&[("A", "soon", "")]), "form", form),
            "steps",
            0,
        );
        let spots = f.plan(AREA, colors(Look::HOUSE));
        let value = &spot(&spots, "Part 1 value")
            .text
            .as_ref()
            .unwrap()
            .paragraphs[0];
        assert_eq!((value.text.as_str(), &value.source), ("–", &None));
        assert!(!spots.iter().any(|s| s.name == "Part 1 fill"));
        assert!(spots.iter().any(|s| s.name == "Part 1 rest"));
    }
}

#[test]
fn a_band_in_steps_is_filled_to_the_nearest_step() {
    for form in 0..3 {
        for (value, steps, filled) in [
            ("72", 10, 7),
            ("75", 10, 8),
            ("4", 10, 0),
            ("100", 7, 7),
            ("50", 20, 10),
            ("20", 2, 0),
        ] {
            let f = chosen(
                chosen(meters(&[("A", value, "")]), "form", form),
                "steps",
                steps,
            );
            let spots = f.plan(AREA, colors(Look::HOUSE));
            let empty = spot(&spots, &format!("Part 1 step {steps}")).fill;
            let empty = if value == "100" { None } else { empty };
            assert_eq!(
                count(&spots, "Part 1 step ", empty),
                filled,
                "{value} of {steps} steps"
            );
            assert_eq!(count(&spots, "Part 1 step ", Some(1)), steps as usize);
        }
    }
}

#[test]
fn the_colors_follow_the_limits_the_user_gives() {
    let fill = |f: &Figure| {
        spot(&f.plan(AREA, colors(Look::HOUSE)), "Part 1 fill")
            .fill
            .unwrap()
    };
    let with = |value| chosen(chosen(meters(&[("A", value, "")]), "colors", 1), "steps", 0);
    let (red, amber, green) = (fill(&with("39")), fill(&with("40")), fill(&with("70")));
    assert!(red != amber && amber != green && green != red);
    assert_eq!(fill(&with("69")), amber);
    let mut f = with("50");
    f.apply(&Edit::SetWords {
        id: "low".into(),
        text: "60".into(),
    })
    .unwrap();
    assert_eq!(fill(&f), red);
    // Fields only where the limits count.
    let has = |f: &Figure, id: &str| f.choices(colors(Look::HOUSE)).iter().any(|c| c.id == id);
    assert!(has(&with("1"), "low") && has(&with("1"), "high"));
    assert!(!has(&meters(&[("A", "1", "")]), "low"));
}

#[test]
fn red_and_green_are_red_and_green_in_every_theme() {
    for look in Look::ALL {
        let fill = |value| {
            let f = chosen(chosen(meters(&[("A", value, "")]), "colors", 1), "steps", 0);
            let [_, r, g, b] = spot(&f.plan(AREA, colors(look)), "Part 1 fill").fill.unwrap().to_be_bytes();
            (r, g, b)
        };
        let ((r, g, b), (r2, g2, b2)) = (fill("39"), fill("70"));
        assert!(r > g.max(b) && r - g.max(b) > 60 && g.abs_diff(b) < 60, "{look:?}: “Red below” is {r} {g} {b}");
        assert!(g2 >= b2 && g2 > r2, "{look:?}: “Green from” is {r2} {g2} {b2}");
    }
}

#[test]
fn the_start_figure_offers_its_choices_in_order() {
    let ids: Vec<&str> = Family::Meters
        .start()
        .choices(colors(Look::HOUSE))
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["form", "steps", "colors"]);
}

#[test]
fn six_meters_stand_in_two_rows_where_that_makes_them_larger() {
    let wide = Frame {
        x: 0.0,
        y: 0.0,
        width: 500.0,
        height: 450.0,
    };
    let tops = |area| {
        let spots = sample(6).plan(area, colors(Look::HOUSE));
        let mut tops: Vec<i64> = (1..=6)
            .map(|i| {
                spot(&spots, &format!("Part {i} value"))
                    .text
                    .as_ref()
                    .unwrap()
                    .room
                    .y as i64
            })
            .collect();
        tops.sort_unstable();
        tops.dedup();
        tops.len()
    };
    assert_eq!(tops(wide), 2);
    assert_eq!(
        tops(Frame {
            x: 0.0,
            y: 0.0,
            width: 900.0,
            height: 160.0
        }),
        1
    );
}

#[test]
fn meters_with_real_values_are_tidy_in_every_form() {
    for n in 1..=6 {
        for form in 0..3 {
            for steps in [0, 1, 10, 20] {
                for by_limits in 0..2 {
                    let f = chosen(
                        chosen(chosen(sample(n), "form", form), "steps", steps),
                        "colors",
                        by_limits,
                    );
                    for area in [AREA, SMALL] {
                        check(&f, area, Look::HOUSE, true);
                        check(&f, area, Look::SLATE, false);
                    }
                }
            }
        }
    }
}

#[test]
fn long_texts_of_meters_stay_apart() {
    for n in 1..=6 {
        for form in 0..3 {
            let long = ("Extraordinarily comprehensive capability", "72,5 %", "A very long explanation that goes on and on about everything\nand then has a second phrase too");
            let f = chosen(meters(&vec![long; n]), "form", form);
            for area in [AREA, SMALL] {
                check(&f, area, Look::HOUSE, true);
            }
        }
    }
}

#[test]
fn a_typed_value_lands_in_its_cell() {
    let mut f = sample(2);
    let spots = f.plan(AREA, colors(Look::HOUSE));
    let mut typed = live(&spots);
    typed.insert("Part 2 value".into(), "55 %".into());
    assert!(f.adopt(&spots, &typed));
    assert_eq!(f.rows[1].cells[1], "55 %");
}

#[test]
fn on_a_wide_slide_names_are_16_pt_and_texts_14() {
    for form in 0..3 {
        let spots = chosen(Family::Meters.start(), "form", form).plan(AREA, colors(Look::HOUSE));
        let sizes: Vec<f64> = spot(&spots, "Part 1 name")
            .text
            .as_ref()
            .unwrap()
            .paragraphs
            .iter()
            .map(|p| p.size_pt)
            .collect();
        assert_eq!(sizes, [16.0, 14.0], "{form}");
    }
}

#[test]
fn no_word_stands_alone_on_a_last_line() {
    let f = meters(
        &[(
            "Portfolio",
            "45",
            "Money follows the goals, reviewed twice a year",
        ); 3],
    );
    let spots = f.plan(AREA, colors(Look::HOUSE));
    let text = spot(&spots, "Part 1 name").text.as_ref().unwrap();
    for p in &text.paragraphs {
        let lines = wrap(&p.text, p.size_pt, p.is_strong, text.room.width);
        assert!(
            lines.len() == 1 || lines[lines.len() - 1].contains(' '),
            "{lines:?}"
        );
    }
}

#[test]
fn one_bar_alone_is_larger() {
    let spots = chosen(sample(1), "form", 2).plan(AREA, colors(Look::HOUSE));
    let steps: Vec<Frame> = spots
        .iter()
        .filter(|s| s.name.starts_with("Part 1 step "))
        .map(|s| frame_of(&s.outline))
        .collect();
    let width = steps[9].x + steps[9].width - steps[0].x;
    assert!((width - 420.0).abs() < 1.0, "{width}");
}

#[test]
fn one_step_is_drawn_like_none() {
    let with = |steps: i32| {
        let mut f = Family::Meters.start();
        f.apply(&Edit::Choose {
            id: "steps".into(),
            value: steps,
        })
        .unwrap();
        f.plan(AREA, colors(Look::HOUSE))
    };
    assert_eq!(with(1), with(0));
}
