//! What the panel gets beside the list: where each choice belongs, small pictures, and icons at any time.

use super::*;
use crate::figure::draw::steps_of;
use std::collections::BTreeSet;
use std::time::Instant;

fn choose(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

/// With the most parts it can have, in as many rings or groups as it can have, and long texts.
fn largest(family: Family) -> Figure {
    let mut f = with_parts(family, family.parts().1);
    for (i, row) in f.rows.iter_mut().enumerate() {
        if matches!(family, Family::Meters | Family::Streams) {
            row.cells.insert(1, format!("{}", 10 + 12 * i));
        }
        let last = row.cells.len() - 1;
        row.cells[last] = "A longer note that breaks into lines\nand a second phrase".into();
    }
    if family == Family::Route {
        // The others have the same time between them, and "By date" would be "Even".
        f.rows[1].cells[0] = "8 Jan 2026".into();
    }
    if !matches!(family, Family::Route | Family::Layers) && family.levels() > 0 {
        f = grouped(f, 3, family.levels());
    }
    if f.has_icons() {
        f = choose(f, "icons", 1);
    }
    f
}

#[test]
fn every_choice_has_a_place() {
    // Looks, below the pictures, with the icons, and behind More.
    let table = [
        (
            Family::Wheel,
            "shape texts",
            "icons",
            "icon_color",
            "highlight icon middle rings turn",
        ),
        (
            Family::Loop,
            "shape texts",
            "icons",
            "icon_color",
            "highlight icon in1 in2 middle out turn ways_in ways_out",
        ),
        (Family::Route, "spacing texts", "", "", "fork today"),
        (
            Family::Hub,
            "shape size texts",
            "icons",
            "icon_color",
            "highlight icon middle",
        ),
        (Family::Cluster, "texts", "icons", "icon_color", "highlight"),
        (
            Family::Cards,
            "form",
            "icons",
            "icon_color",
            "highlight numbers",
        ),
        (Family::Ribbons, "side steps", "", "", "numbers"),
        (
            Family::Board,
            "heads top",
            "",
            "",
            "base columns label1 label2 label3 label4 labels numbers objective rows",
        ),
        (Family::Layers, "form names", "", "", "strong"),
        (
            Family::Jigsaw,
            "texts",
            "icons",
            "icon_color",
            "columns pulled",
        ),
        (Family::Cogs, "size texts", "icons", "icon_color", "pulled"),
        (Family::Meters, "colors form", "high low steps", "", ""),
        (Family::Streams, "form", "", "", "result"),
        (Family::Overlaps, "", "", "", "o12 o123 o13 o23"),
    ];
    assert_eq!(table.map(|row| row.0), Family::ALL);
    for (family, looks, below, icons, more) in table {
        let mut found: [BTreeSet<&str>; 4] = Default::default();
        for f in variants(&family.start()) {
            for choice in f.choices(colors(Look::HOUSE)) {
                found[choice.place(family) as usize].insert(choice.id);
            }
        }
        let found = found.map(|ids| ids.into_iter().collect::<Vec<_>>().join(" "));
        assert_eq!(found, [looks, below, icons, more], "{family:?}");
    }
    assert_eq!(serde_json::to_string(&Place::Looks).unwrap(), "\"looks\"");
}

/// The colors at the dots of a screen with two for every point, where a picture is 64 pt wide.
fn seen(picture: &[SmallShape]) -> Vec<u32> {
    let shapes: Vec<(u32, Vec<Point>)> = picture
        .iter()
        .map(|shape| {
            let steps = shape.steps.iter().map(|s| s.map(f64::from));
            let steps = steps.map(|s| [(s[0], s[1]), (s[2], s[3]), (s[4], s[5])]);
            let outline = Outline::Path {
                steps: steps.collect(),
                is_closed: true,
            };
            (shape.rgb, polygon(&outline))
        })
        .collect();
    // As often as the line goes around the point, one way or the other.
    let holds = |line: &[Point], p: Point| {
        let ways = line.iter().zip(line.iter().cycle().skip(1)).map(|(a, b)| {
            let is_right = |a: Point, b: Point| p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
            match (a.1 <= p.1, b.1 <= p.1) {
                (true, false) if is_right(*a, *b) => 1,
                (false, true) if is_right(*a, *b) => -1,
                _ => 0,
            }
        });
        ways.sum::<i32>() != 0
    };
    (0..72 * 128)
        .map(|i| {
            (
                f64::from(i % 128) * 7.5 + 3.75,
                f64::from(i / 128) * 7.5 + 3.75,
            )
        })
        .map(|p| {
            shapes
                .iter()
                .rev()
                .find(|(_, line)| holds(line, p))
                .unwrap()
                .0
        })
        .collect()
}

#[test]
fn pictures_differ_where_the_figures_do() {
    for family in Family::ALL {
        for f in [family.start(), largest(family)] {
            for choice in f.choices(colors(Look::HOUSE)) {
                let pictures = f.pictures(&choice, AREA, colors(Look::HOUSE));
                let Control::Pick { options, .. } = &choice.control else {
                    assert!(pictures.is_empty());
                    continue;
                };
                if choice.place(family) != Place::Looks {
                    continue;
                }
                assert_eq!(pictures.len(), options.len());
                let plans: Vec<_> = (0..options.len() as i32)
                    .map(|value| {
                        choose(f.clone(), choice.id, value).plan(AREA, colors(Look::HOUSE))
                    })
                    .collect();
                let seen: Vec<_> = pictures.iter().map(|p| seen(p)).collect();
                for a in 0..options.len() {
                    let what = format!("{family:?} {} {}", choice.id, options[a]);
                    let shown = seen[a]
                        .iter()
                        .filter(|&&rgb| rgb != pictures[a][0].rgb)
                        .count();
                    assert!(shown > 240, "{what}: only {shown} dots");
                    for b in 0..a {
                        // Some options only show once there is something for them.
                        if plans[a] == plans[b] {
                            continue;
                        }
                        let other = seen[a].iter().zip(&seen[b]).filter(|(a, b)| a != b).count();
                        assert!(
                            other >= 24,
                            "{what} looks like {}: {other} dots",
                            options[b]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_picture_keeps_the_place_and_the_color_of_every_part() {
    let paint = colors(Look::SLATE);
    for family in Family::ALL {
        let f = family.start();
        for area in [AREA, SMALL] {
            let spots = f.plan(area, paint);
            // Any choice will do: the option that is chosen is the figure as it is.
            let choices = f.choices(paint);
            let Some((choice, now)) = choices.iter().find_map(|c| match c.control {
                Control::Pick { value, .. } => Some((c, value as usize)),
                _ => None,
            }) else {
                continue;
            };
            let picture = &f.pictures(choice, area, paint)[now];
            assert!(picture.iter().all(|s| s.steps.len() > 2));
            assert!(picture[1..].windows(2).all(|two| two[0].rgb != two[1].rgb));
            let seen = seen(picture);
            for row in f.parts() {
                let shape = f.row_shapes(&spots)[row].unwrap();
                assert!(
                    seen.contains(&shape.fill.unwrap()),
                    "{family:?} {}",
                    shape.name
                );
            }
            let inside = |s: &SmallShape| {
                let points = s
                    .steps
                    .iter()
                    .flat_map(|s| [(s[0], s[1]), (s[2], s[3]), (s[4], s[5])]);
                points
                    .into_iter()
                    .all(|p| (-9..=969).contains(&p.0) && (-9..=549).contains(&p.1))
            };
            assert!(picture.iter().all(inside), "{family:?}");
        }
    }
}

#[test]
fn every_picture_brings_the_ground_it_stands_on() {
    let whole = [[0, 0], [960, 0], [960, 540], [0, 540]].map(|[x, y]| [x, y, x, y, x, y]);
    let light = colors(Look::HOUSE);
    let dark = Colors {
        ground: 0x101820,
        ..light
    };
    for paint in [light, dark] {
        for family in Family::ALL {
            let f = family.start();
            for choice in f.choices(paint) {
                for picture in f.pictures(&choice, AREA, paint) {
                    assert_eq!(picture[0].rgb, paint.ground);
                    assert_eq!(
                        picture[0].steps, whole,
                        "{family:?}: nothing is merged with it"
                    );
                }
            }
        }
    }
    // Also not a shape in the very same color.
    let frame = Frame {
        x: 100.0,
        y: 200.0,
        width: 90.0,
        height: 60.0,
    };
    let mut spot = Family::Wheel.start().plan(AREA, light).remove(0);
    spot.outline = Outline::Rounded { frame, radius: 0.0 };
    (spot.fill, spot.line, spot.text) = (Some(light.ground), None, None);
    let picture = crate::figure::small::small(&[spot], AREA, light.ground);
    assert_eq!((picture.len(), &picture[0].steps[..]), (2, &whole[..]));
}

#[test]
fn pictures_stay_small() {
    for family in Family::ALL {
        for f in [family.start(), largest(family)] {
            let all = || -> Vec<_> {
                let choices = f.choices(colors(Look::HOUSE));
                let looks = choices.iter().filter(|c| c.place(family) == Place::Looks);
                looks
                    .map(|c| f.pictures(c, AREA, colors(Look::HOUSE)))
                    .collect()
            };
            let time = (0..5).map(|_| {
                let start = Instant::now();
                all();
                start.elapsed()
            });
            let (time, size) = (
                time.min().unwrap(),
                serde_json::to_string(&all()).unwrap().len(),
            );
            println!(
                "{family:?} with {} rows: {} KB, {time:?}",
                f.rows.len(),
                size / 1000
            );
            assert!(size < 200_000, "{family:?}: {size}");
            assert!(time.as_millis() < 30, "{family:?}: {time:?}");
        }
    }
}

#[test]
fn a_picked_icon_turns_icons_on() {
    let pick = |f: &mut Figure, row, icon: Option<&str>| {
        f.apply(&Edit::SetIcon {
            row,
            icon: icon.map(String::from),
        })
    };
    for family in Family::ALL {
        let mut f = family.start();
        let row = f.parts()[1];
        if !f.has_icons() {
            assert!(!f
                .choices(colors(Look::HOUSE))
                .iter()
                .any(|c| c.id == "icons"));
            continue;
        }
        let icon = icons::ids().nth(7).unwrap();
        pick(&mut f, row, None).unwrap();
        assert_eq!(f, family.start(), "none is no reason to show the others");
        assert_eq!(pick(&mut f, row, Some(icon)), Ok(Some(row)));
        assert_eq!(f.choice("icons", 0), 1, "{family:?}");
        assert_eq!(f.rows[row].icon.as_deref(), Some(icon));
        let all: BTreeSet<_> = icons_of(&f).into_iter().collect();
        assert!(
            !all.contains(&None) && all.len() == f.parts().len(),
            "each has its own"
        );
    }
}

#[test]
fn any_outline_is_steps_from_its_start_to_its_start() {
    let frame = Frame {
        x: 10.0,
        y: 20.0,
        width: 80.0,
        height: 40.0,
    };
    for outline in [
        Outline::Oval(frame),
        Outline::Rounded { frame, radius: 0.0 },
        Outline::Rounded { frame, radius: 9.0 },
        Outline::Rounded {
            frame,
            radius: 20.0,
        },
    ] {
        let path = Outline::Path {
            steps: steps_of(&outline),
            is_closed: true,
        };
        let is = frame_of(&path);
        for (a, b) in [
            (is.x, 10.0),
            (is.y, 20.0),
            (is.width, 80.0),
            (is.height, 40.0),
        ] {
            assert!((a - b).abs() < 0.01, "{outline:?}: {is:?}");
        }
        let corner = polygon(&path)
            .iter()
            .any(|p| (p.0 - 10.0).hypot(p.1 - 20.0) < 1.0);
        assert_eq!(
            corner,
            matches!(outline, Outline::Rounded { radius: 0.0, .. })
        );
    }
}

#[test]
fn what_gives_a_row_its_color_is_never_turned_nor_a_hole() {
    for family in Family::ALL {
        for f in some(variants(&largest(family)), 1).map(|(_, f)| f) {
            for shape in f
                .row_shapes(&f.plan(AREA, colors(Look::HOUSE)))
                .into_iter()
                .flatten()
            {
                assert!(shape.turn == 0.0 && shape.name != "Hole", "{}", shape.name);
            }
        }
    }
}
