//! Cards and ribbons.

use super::*;
use crate::palette::contrast_ratio;

fn chosen(mut f: Figure, choices: &[(&str, i32)]) -> Figure {
    for &(id, value) in choices {
        f.apply(&Edit::Choose {
            id: id.into(),
            value,
        })
        .unwrap();
    }
    f
}

fn plan(f: &Figure, area: Frame) -> Vec<Spot> {
    f.plan(area, colors(Look::HOUSE))
}

fn spot<'a>(spots: &'a [Spot], name: &str) -> &'a Spot {
    spots
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn frames(spots: &[Spot], n: usize, what: &str) -> Vec<Frame> {
    (1..=n)
        .map(|i| frame_of(&spot(spots, &format!("Part {i}{what}")).outline))
        .collect()
}

fn size_of(s: &Spot) -> f64 {
    s.text.as_ref().unwrap().paragraphs[0].size_pt
}

fn ids(f: &Figure) -> Vec<&'static str> {
    f.choices(colors(Look::HOUSE))
        .iter()
        .map(|c| c.id)
        .collect()
}

#[test]
fn cards_and_ribbons_offer_their_choices() {
    assert_eq!(
        ids(&Family::Cards.start()),
        ["form", "numbers", "icons", "highlight"]
    );
    assert_eq!(ids(&Family::Ribbons.start()), ["side", "steps", "numbers"]);
    assert_eq!(
        (Family::Cards.parts(), Family::Ribbons.parts()),
        ((2, 10), (2, 8))
    );
}

#[test]
fn up_to_five_cards_stand_in_one_row_and_more_in_two_rows_of_equal_cards() {
    for (n, rows) in [(2, 1), (5, 1), (6, 2), (7, 2), (10, 2)] {
        let cards = frames(&plan(&with_parts(Family::Cards, n), AREA), n, "");
        let mut tops: Vec<i64> = cards.iter().map(|c| c.y.round() as i64).collect();
        tops.dedup();
        assert_eq!(tops.len(), rows, "{n} cards");
        assert!(cards.iter().all(|c| (c.width - cards[0].width).abs() < 0.01
            && (c.height - cards[0].height).abs() < 0.01));
    }
}

#[test]
fn cards_below_each_other_are_long_bands_with_the_text_next_to_the_name() {
    let f = chosen(with_parts(Family::Cards, 6), &[("form", 1)]);
    let spots = plan(&f, AREA);
    let (heads, bodies) = (frames(&spots, 6, ""), frames(&spots, 6, " text"));
    for (head, body) in heads.iter().zip(&bodies) {
        assert!((head.x - AREA.x).abs() < 0.01 && (head.y - body.y).abs() < 0.01);
        assert!(body.x >= head.x + head.width - 0.01 && body.width > head.width);
    }
    assert!(heads.windows(2).all(|p| p[1].y > p[0].y + p[0].height));
}

#[test]
fn every_phrase_of_a_card_is_a_paragraph_of_its_own_with_room_between() {
    let mut f = with_parts(Family::Cards, 3);
    f.rows[0].cells[1] = "First phrase\nSecond phrase".into();
    let spots = plan(&f, AREA);
    let text = spot(&spots, "Part 1 text").text.as_ref().unwrap();
    let lines: Vec<(&str, bool)> = text
        .paragraphs
        .iter()
        .map(|p| (p.text.as_str(), p.source.is_some()))
        .collect();
    assert_eq!(
        lines,
        [("First phrase", true), ("", false), ("Second phrase", true)]
    );
}

#[test]
fn texts_of_one_role_have_one_size() {
    for family in [Family::Cards, Family::Ribbons] {
        let mut f = with_parts(family, 4);
        f.rows[1].cells[0] = "A much longer name than the others have".into();
        f.rows[2].cells[1] = "A text that is a good deal longer than the text of the others, so that it has to break into many lines".into();
        for area in [AREA, SMALL] {
            let spots = plan(&f, area);
            for role in [" name", " text", " number"] {
                let sizes: Vec<f64> = (1..=4)
                    .map(|i| size_of(spot(&spots, &format!("Part {i}{role}"))))
                    .collect();
                assert!(sizes.windows(2).all(|s| s[0] == s[1]), "{role} {sizes:?}");
            }
        }
    }
}

#[test]
fn numbers_off_writes_no_numbers() {
    for family in [Family::Cards, Family::Ribbons] {
        let f = family.start();
        let has = |f: &Figure| plan(f, AREA).iter().any(|s| s.name == "Part 1 number");
        assert!(has(&f));
        assert!(!has(&chosen(f, &[("numbers", 0)])));
    }
}

#[test]
fn highlight_leaves_only_the_chosen_card_in_the_full_hue() {
    let usual = plan(&Family::Cards.start(), AREA);
    let spots = plan(&chosen(Family::Cards.start(), &[("highlight", 2)]), AREA);
    let fill = |spots: &[Spot], name: &str| spot(spots, name).fill.unwrap();
    assert_eq!(fill(&spots, "Part 2"), fill(&usual, "Part 2"));
    assert_ne!(fill(&spots, "Part 1"), fill(&usual, "Part 1"));
    assert_eq!(fill(&spots, "Part 1"), fill(&spots, "Part 3"));
}

#[test]
fn the_icon_stands_beside_the_number_and_alone_where_both_do_not_fit() {
    for form in 0..2 {
        let wide = plan(
            &chosen(Family::Cards.start(), &[("icons", 1), ("form", form)]),
            AREA,
        );
        assert!(
            wide.iter().any(|s| s.name == "Part 1 icon")
                && wide.iter().any(|s| s.name == "Part 1 number")
        );
    }
    let tiny = Frame {
        width: 200.0,
        height: 150.0,
        ..SMALL
    };
    let spots = plan(
        &chosen(with_parts(Family::Cards, 10), &[("icons", 1)]),
        tiny,
    );
    assert!(spots.iter().any(|s| s.name == "Part 10 icon"));
    assert!(spots.iter().all(|s| !s.name.ends_with(" number")));
    assert!(spots.iter().any(|s| s.name == "Part 10 name"));
}

#[test]
fn ribbons_are_of_one_length_or_grow() {
    for growing in 0..2 {
        let f = chosen(with_parts(Family::Ribbons, 5), &[("steps", growing)]);
        let bands = frames(&plan(&f, AREA), 5, "");
        assert!(bands.windows(2).all(|b| b[1].y > b[0].y + b[0].height));
        assert!(bands.windows(2).all(|b| if growing == 1 {
            b[1].width > b[0].width + 1.0
        } else {
            (b[1].width - b[0].width).abs() < 0.01
        }));
    }
}

#[test]
fn texts_stand_right_of_the_ribbons_or_by_turns() {
    for side in 0..2 {
        let f = chosen(with_parts(Family::Ribbons, 4), &[("side", side)]);
        let spots = plan(&f, AREA);
        for (i, band) in frames(&spots, 4, "").iter().enumerate() {
            let text = frame_of(&spot(&spots, &format!("Part {} text", i + 1)).outline);
            if side == 1 && i % 2 == 1 {
                assert!(text.x + text.width <= band.x && band.x > AREA.x + AREA.width / 2.0);
            } else {
                assert!(text.x >= band.x + band.width);
                assert!(side == 0 || (band.x - AREA.x).abs() < 0.01);
            }
        }
    }
}

#[test]
fn every_ribbon_has_a_darker_triangle_under_its_folded_end() {
    let spots = plan(&Family::Ribbons.start(), AREA);
    for i in 1..=5 {
        let (band, fold) = (
            spot(&spots, &format!("Part {i}")),
            spot(&spots, &format!("Part {i} fold")),
        );
        let (b, f) = (frame_of(&band.outline), frame_of(&fold.outline));
        assert!(
            (f.y - (b.y + b.height)).abs() < 0.01 && (f.x - b.x).abs() < 0.01,
            "{b:?} {f:?}"
        );
        assert_eq!(polygon(&fold.outline).len(), 3);
        let dark = contrast_ratio(fold.fill.unwrap(), 0);
        assert!(dark < contrast_ratio(band.fill.unwrap(), 0));
    }
}

#[test]
fn a_card_is_no_higher_than_its_longest_text_needs_and_the_figure_is_centered() {
    let spots = plan(&Family::Cards.start(), AREA);
    let (heads, bodies) = (frames(&spots, 4, ""), frames(&spots, 4, " text"));
    let text = spot(&spots, "Part 1 text").text.as_ref().unwrap();
    assert!(
        bodies[0].height <= heads[0].height + 0.01,
        "the body is as high as the head at least, and no higher for two lines: {bodies:?}"
    );
    assert!(text.room.x - bodies[0].x >= 4.0);
    let (above, below) = (
        heads[0].y - AREA.y,
        AREA.y + AREA.height - bodies[0].y - bodies[0].height,
    );
    assert!((above - below).abs() < 0.01);
}

#[test]
fn few_parts_have_clearly_larger_texts_than_many() {
    for (family, many) in [(Family::Cards, 10), (Family::Ribbons, 8)] {
        let sizes = |n| {
            let spots = plan(&with_parts(family, n), AREA);
            let size = |role| size_of(spot(&spots, &format!("Part 1{role}")));
            (size(" name"), size(" text"))
        };
        assert_eq!(sizes(4), (16.0, 14.0));
        assert_eq!(sizes(many), (14.0, 12.0));
    }
}

#[test]
fn two_cards_are_not_stretched_over_the_whole_width() {
    let cards = frames(&plan(&with_parts(Family::Cards, 2), AREA), 2, "");
    assert!(cards[0].width <= 300.01);
    let right = AREA.x + AREA.width - cards[1].x - cards[1].width;
    assert!((cards[0].x - AREA.x - right).abs() < 0.01, "{cards:?}");
}

#[test]
fn the_text_of_a_band_keeps_its_distance_from_the_head() {
    for area in [AREA, SMALL] {
        let f = chosen(with_parts(Family::Cards, 10), &[("form", 1)]);
        let spots = plan(&f, area);
        let head = frame_of(&spot(&spots, "Part 1").outline);
        let text = spot(&spots, "Part 1 text").text.as_ref().unwrap();
        assert!(text.room.x - head.x - head.width >= 10.0 - 0.01);
    }
}

#[test]
fn ribbons_with_short_texts_stand_in_the_middle_of_the_area() {
    let spots = plan(&Family::Ribbons.start(), AREA);
    let band = frame_of(&spot(&spots, "Part 1").outline);
    assert!(band.x > AREA.x + 50.0, "{band:?}");
}

#[test]
fn the_room_between_phrases_is_not_taken_for_a_phrase() {
    let mut f = Family::Cards.start();
    f.rows[0].cells[1] = "One\nTwo".into();
    let spots = plan(&f, AREA);
    let live = [(
        "Part 1 text".to_string(),
        "One\r\rTwo\r\rThree\r".to_string(),
    )];
    assert!(f.adopt(&spots, &live.into()));
    assert_eq!(f.rows[0].cells[1], "One\nTwo\nThree");
}
