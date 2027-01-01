//! The board.

use super::*;

fn chosen(mut f: Figure, id: &str, value: i32) -> Figure {
    f.apply(&Edit::Choose {
        id: id.into(),
        value,
    })
    .unwrap();
    f
}

fn plan(f: &Figure) -> Vec<Spot> {
    f.plan(AREA, colors(Look::HOUSE))
}

fn spot<'a>(spots: &'a [Spot], name: &str) -> &'a Spot {
    spots
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn has(spots: &[Spot], name: &str) -> bool {
    spots.iter().any(|s| s.name == name)
}

#[test]
fn the_start_board_has_four_priorities_an_objective_and_row_names() {
    let f = Family::Board.start();
    assert_eq!(f.parts().len(), 4);
    let spots = plan(&f);
    for name in [
        "Objective",
        "Part 1 name",
        "Part 4 text",
        "Part 4 measures",
        "Row name 1",
        "Row name 4",
    ] {
        spot(&spots, name);
    }
    assert!(!has(&spots, "Base"));
    let measures = &spot(&spots, "Part 1 measures").text.as_ref().unwrap();
    let lines: Vec<&str> = measures
        .paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(lines, ["Share of wallet", "", "Customer score"]);
}

#[test]
fn columns_add_empty_parts_at_the_end_and_take_the_last_ones_away() {
    let start = Family::Board.start();
    let more = chosen(start.clone(), "columns", 6);
    assert_eq!(more.rows[..4], start.rows[..]);
    assert_eq!(more.rows[5].cells, ["Part 6", "", ""]);
    let fewer = chosen(more, "columns", 2);
    assert_eq!(fewer.rows[..], start.rows[..2]);
    let mut f = start.clone();
    for value in [1, 9] {
        assert!(f
            .apply(&Edit::Choose {
                id: "columns".into(),
                value
            })
            .is_err());
    }
    assert_eq!(f, start);
}

#[test]
fn rows_top_base_and_row_names_show_what_is_chosen() {
    let start = Family::Board.start();
    let heads = plan(&chosen(start.clone(), "rows", 0));
    assert!(!has(&heads, "Part 1 text") && !has(&heads, "Part 1 measures"));
    assert!(has(&heads, "Row name 2") && !has(&heads, "Row name 3"));
    let none = chosen(start.clone(), "top", 0);
    assert!(!has(&plan(&none), "Objective") && !has(&plan(&none), "Row name 1"));
    let has_field = |f: &Figure, label: &str| {
        f.choices(colors(Look::HOUSE))
            .iter()
            .any(|c| c.label == label)
    };
    assert!(!has_field(&none, "Objective") && !has_field(&none, "First row name"));
    assert!(has_field(
        &chosen(start.clone(), "base", 1),
        "Words of the base"
    ));
    assert!(has(&plan(&chosen(start.clone(), "base", 1)), "Base"));
    assert!(!has(
        &plan(&chosen(start.clone(), "labels", 0)),
        "Row name 2"
    ));
    let roof = plan(&chosen(start, "top", 2));
    assert!(matches!(
        spot(&roof, "Objective").outline,
        Outline::Path { .. }
    ));
    spot(&roof, "Objective words");
}

/// The objective, every head, every box and the base: all columns equally wide, all boxes of a row equally high.
#[test]
fn the_columns_are_alike_and_under_the_objective() {
    for n in [2, 5, 8] {
        for heads in 0..2 {
            let f = chosen(
                chosen(chosen(Family::Board.start(), "columns", n), "heads", heads),
                "base",
                1,
            );
            let spots = plan(&f);
            for what in ["text", "measures"] {
                let frames: Vec<Frame> = (1..=n)
                    .map(|i| frame_of(&spot(&spots, &format!("Part {i} {what}")).outline))
                    .collect();
                for pair in frames.windows(2) {
                    assert!((pair[0].width - pair[1].width).abs() < 0.01);
                    assert!((pair[0].height - pair[1].height).abs() < 0.01);
                    assert_eq!(pair[0].y, pair[1].y);
                }
            }
            let top = frame_of(&spot(&spots, "Objective").outline);
            let base = frame_of(&spot(&spots, "Base").outline);
            let first = frame_of(&spot(&spots, "Part 1 text").outline);
            let last = frame_of(&spot(&spots, &format!("Part {n} text")).outline);
            for band in [top, base] {
                assert!((band.x - first.x).abs() < 0.01);
                assert!((band.x + band.width - last.x - last.width).abs() < 0.01);
            }
        }
    }
}

#[test]
fn numbers_stand_above_the_names_and_typing_both_back_keeps_the_name() {
    let mut f = chosen(Family::Board.start(), "numbers", 1);
    let spots = plan(&f);
    let text = spot(&spots, "Part 2 name").text.as_ref().unwrap();
    assert_eq!(text.paragraphs[0].text, "2");
    let mut now = live(&spots);
    now.insert("Part 2 name".into(), "2\rOur offer\r".into());
    assert!(f.adopt(&spots, &now));
    assert_eq!(f.rows[1].cells[0], "Our offer");
}

#[test]
fn a_measure_typed_behind_the_others_is_read_back() {
    let mut f = Family::Board.start();
    let spots = plan(&f);
    let mut now = live(&spots);
    now.insert(
        "Part 1 measures".into(),
        "Share of wallet\r\rCustomer score\rRenewals\r".into(),
    );
    assert!(f.adopt(&spots, &now));
    let shown = &plan(&f);
    let text = spot(shown, "Part 1 measures").text.as_ref().unwrap();
    let lines: Vec<&str> = text
        .paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .filter(|t| !t.is_empty())
        .collect();
    assert_eq!(lines, ["Share of wallet", "Customer score", "Renewals"]);
}

#[test]
fn the_start_board_reads_at_full_size() {
    let spots = plan(&Family::Board.start());
    let size = |name| spot(&spots, name).text.as_ref().unwrap().paragraphs[0].size_pt;
    assert!(size("Part 1 name") >= 14.0 && size("Part 1 text") >= 12.0);
}

#[test]
fn a_pasted_table_fills_the_three_columns() {
    let mut f = Family::Board.start();
    f.apply(&Edit::Paste {
        text: "One\tfirst\t\"a\nb\"\nTwo\tsecond\tc\n".into(),
    })
    .unwrap();
    assert_eq!(f.rows[0].cells, ["One", "first", "a\nb"]);
    assert_eq!(f.parts().len(), 2);
}
