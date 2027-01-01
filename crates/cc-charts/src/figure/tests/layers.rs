//! The layers.

use super::*;

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

/// Layers with so many boxes each.
fn layers(boxes: &[usize]) -> Figure {
    let mut f = Family::Layers.start();
    f.rows = Vec::new();
    let mut part = 0;
    for (l, &n) in boxes.iter().enumerate() {
        f.rows.push(Row {
            level: 1,
            cells: vec![format!("Layer {}", l + 1), String::new()],
            ..Row::default()
        });
        for _ in 0..n {
            part += 1;
            f.rows.push(Row {
                cells: vec![format!("Part {part}"), format!("Short note {part}")],
                ..Row::default()
            });
        }
    }
    f
}

fn plan(f: &Figure) -> Vec<Spot> {
    f.plan(AREA, colors(Look::HOUSE))
}

fn frame(spots: &[Spot], name: &str) -> Frame {
    frame_of(
        &spots
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name} is missing"))
            .outline,
    )
}

/// Levels and names.
fn list(f: &Figure) -> Vec<(u8, &str)> {
    f.rows
        .iter()
        .map(|r| (r.level, r.cells[0].as_str()))
        .collect()
}

#[test]
fn the_start_is_a_pyramid_of_one_two_three_and_four_boxes() {
    let f = Family::Layers.start();
    let mut boxes = Vec::new();
    for row in &f.rows {
        match row.level {
            0 => *boxes.last_mut().unwrap() += 1,
            _ => boxes.push(0),
        }
    }
    assert_eq!(boxes, [1, 2, 3, 4]);
    let spots = plan(&f);
    let widths: Vec<f64> = (1..=4)
        .map(|l| frame(&spots, &format!("Layer {l} ground")).width)
        .collect();
    assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
}

/// The boxes stand within the slanted sides, and the layers follow each other with even gaps and do not overlap.
#[test]
fn boxes_stand_inside_their_layer_and_layers_stand_apart() {
    for form in 0..3 {
        for names in 0..2 {
            for f in [
                Family::Layers.start(),
                layers(&[4, 1, 6]),
                layers(&[1, 1, 1, 1, 1, 1]),
                layers(&[9, 9]),
            ] {
                let f = chosen(chosen(f, "form", form), "names", names);
                for area in [AREA, SMALL] {
                    let spots = f.plan(area, colors(Look::HOUSE));
                    let mut layer = 0;
                    let mut part = 0;
                    let mut ground = Vec::new();
                    let mut below = None;
                    let mut gaps = Vec::new();
                    for row in &f.rows {
                        if row.level > 0 {
                            layer += 1;
                            let name = format!("Layer {layer} ground");
                            let at = frame(&spots, &name);
                            if let Some(bottom) = below {
                                gaps.push(at.y - bottom);
                            }
                            below = Some(at.y + at.height);
                            ground =
                                polygon(&spots.iter().find(|s| s.name == name).unwrap().outline);
                            continue;
                        }
                        part += 1;
                        let at = frame(&spots, &format!("Part {part} name"));
                        for p in corners(at) {
                            let inside =
                                spans(&ground, p.1.clamp(at.y + 0.01, at.y + at.height - 0.01))
                                    .iter()
                                    .any(|s| s.0 - 0.01 <= p.0 && p.0 <= s.1 + 0.01);
                            assert!(
                                inside,
                                "{form} {names} {}: part {part} sticks out",
                                area.width
                            );
                        }
                    }
                    assert!(
                        gaps.iter().all(|g| *g >= 3.0 && (g - gaps[0]).abs() < 0.01),
                        "{gaps:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_text_that_does_not_fit_its_box_goes_beside_and_the_name_stays() {
    let mut f = Family::Layers.start();
    let last = f.rows.len() - 1;
    let long =
        "A very long explanation that goes on and on about everything we could ever want to say. "
            .repeat(3);
    let long = long.trim();
    f.rows[last].cells[1] = long.into();
    let spots = plan(&f);
    check(&f, AREA, Look::HOUSE, true);
    let part = f.parts().len();
    let text = |name: String| -> Vec<String> {
        let spot = spots.iter().find(|s| s.name == name);
        spot.and_then(|s| s.text.as_ref())
            .map(|t| t.paragraphs.iter().map(|p| p.text.clone()).collect())
            .unwrap_or_default()
    };
    let name = f.rows[last].cells[0].clone();
    assert_eq!(text(format!("Part {part} name")), [name.clone()]);
    assert_eq!(text(format!("Part {part} text")), [name, long.into()]);
    assert!(spots.iter().any(|s| s.name == format!("Part {part} line")));
}

#[test]
fn the_start_figure_keeps_its_texts_in_the_boxes() {
    for form in 0..3 {
        let spots = plan(&chosen(Family::Layers.start(), "form", form));
        assert!(!spots.iter().any(|s| s.name.ends_with(" text")), "{form}");
    }
}

#[test]
fn highlight_points_at_a_layer_and_stays_with_it() {
    let chosen_layer = |f: &Figure| {
        let choice = f
            .choices(colors(Look::HOUSE))
            .into_iter()
            .find(|c| c.id == "strong")
            .unwrap();
        match choice.control {
            Control::Menu { options, value } => options[value as usize].clone(),
            other => panic!("{other:?}"),
        }
    };
    let mut f = chosen(layers(&[1, 2, 2]), "strong", 2);
    assert_eq!(chosen_layer(&f), "Layer 2");
    let fill = |f: &Figure, l: usize| {
        plan(f)
            .iter()
            .find(|s| s.name == format!("Layer {l} ground"))
            .and_then(|s| s.fill)
            .unwrap()
    };
    assert_ne!(fill(&f, 2), fill(&layers(&[1, 2, 2]), 2));
    let second = f.rows.iter().position(|r| r.cells[0] == "Layer 2").unwrap();
    f.apply(&Edit::Move { row: second, to: 0 }).unwrap();
    assert_eq!(chosen_layer(&f), "Layer 2");
    f.apply(&Edit::AddPart { after: None }).unwrap();
    f.apply(&Edit::AddGroup { after: Some(0) }).unwrap();
    assert_eq!(chosen_layer(&f), "Layer 2");
    f.apply(&Edit::Delete { row: 0 }).unwrap();
    assert_eq!(chosen_layer(&f), "None");
    assert!(f.choices.is_empty());
}

#[test]
fn a_new_layer_comes_with_one_box_and_there_are_six_at_most() {
    let mut f = layers(&[1, 2]);
    let row = f
        .apply(&Edit::AddGroup { after: Some(1) })
        .unwrap()
        .unwrap();
    assert_eq!(row, 2);
    assert_eq!(list(&f)[2..4], [(1, "Layer 3"), (0, "Part 4")]);
    let mut full = layers(&[1, 1, 1, 1, 1, 1]);
    let before = full.clone();
    let error = full.apply(&Edit::AddGroup { after: None }).unwrap_err();
    assert!(error.ends_with('.'), "{error}");
    assert_eq!(full, before);
}

#[test]
fn every_line_of_a_pasted_list_is_a_layer_with_one_box() {
    let mut f = Family::Layers.start();
    f.apply(&Edit::Paste {
        text: "Top\tfirst\nMiddle\nBase\n".into(),
    })
    .unwrap();
    assert_eq!(
        list(&f),
        [
            (1, "Layer 1"),
            (0, "Top"),
            (1, "Layer 2"),
            (0, "Middle"),
            (1, "Layer 3"),
            (0, "Base")
        ]
    );
    assert_eq!(f.rows[1].cells[1], "first");
    let many = (1..=9)
        .map(|i| format!("Line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    f.apply(&Edit::Paste { text: many }).unwrap();
    assert_eq!(f.rows.iter().filter(|r| r.level > 0).count(), 6);
    assert_eq!(f.parts().len(), 9);
}

#[test]
fn a_pasted_outline_becomes_layers_and_boxes_and_none_stands_outside() {
    let mut f = Family::Layers.start();
    f.apply(&Edit::Paste {
        text: "Upper\n\tA\nLower\n\tB\n\tC".into(),
    })
    .unwrap();
    assert_eq!(f.rows[0].level, 1);
    assert_eq!(f.parts().len(), 3);
    let mut g = Family::Layers.start();
    g.apply(&Edit::Move { row: 3, to: 0 }).unwrap();
    assert_eq!(g.rows[0].level, 1);
}

#[test]
fn layers_of_every_shape_are_tidy() {
    for boxes in [
        &[1, 1][..],
        &[6, 1],
        &[1, 2, 3, 4, 5, 9],
        &[9, 5, 4, 3, 2, 1],
        &[3, 3, 3],
    ] {
        for form in 0..3 {
            for names in 0..2 {
                for strong in [0, 1] {
                    let f = chosen(
                        chosen(chosen(layers(boxes), "form", form), "names", names),
                        "strong",
                        strong,
                    );
                    for area in [AREA, SMALL] {
                        check(&f, area, Look::HOUSE, true);
                    }
                    check(&f, AREA, Look::SLATE, false);
                }
            }
        }
    }
}
