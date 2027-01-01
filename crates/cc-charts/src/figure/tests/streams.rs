//! The streams.

use super::*;

fn streams(list: &[(&str, &str, &str)]) -> Figure {
    let mut f = Family::Streams.start();
    f.rows = list
        .iter()
        .map(|&(name, value, text)| Row {
            cells: vec![name.into(), value.into(), text.into()],
            ..Row::default()
        })
        .collect();
    f
}

fn sample(n: usize, with_values: bool) -> Figure {
    let values = ["40", "25", "20", "15", "12", "10", "8", "5"];
    let list: Vec<(&str, &str, &str)> = (0..n)
        .map(|i| {
            (
                "Partners",
                if with_values { values[i] } else { "" },
                "Sold by others",
            )
        })
        .collect();
    streams(&list)
}

fn narrow(mut f: Figure) -> Figure {
    f.apply(&Edit::Choose {
        id: "form".into(),
        value: 1,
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

/// How high each band is where it starts.
fn widths(f: &Figure) -> Vec<f64> {
    let spots = f.plan(AREA, colors(Look::HOUSE));
    (1..=f.parts().len())
        .map(|n| {
            let points = polygon(&spot(&spots, &format!("Part {n} band")).outline);
            let left = points.iter().map(|p| p.0).fold(f64::MAX, f64::min);
            let at_left: Vec<f64> = points
                .iter()
                .filter(|p| p.0 < left + 0.01)
                .map(|p| p.1)
                .collect();
            at_left.iter().fold(f64::MIN, |a, &b| a.max(b))
                - at_left.iter().fold(f64::MAX, |a, &b| a.min(b))
        })
        .collect()
}

#[test]
fn the_width_of_a_band_follows_its_number() {
    for form in [sample(3, true), narrow(sample(3, true))] {
        let w = widths(&form);
        assert!(
            (w[1] / w[0] - 25.0 / 40.0).abs() < 0.01 && (w[2] / w[0] - 0.5).abs() < 0.01,
            "{w:?}"
        );
    }
}

#[test]
fn without_a_number_for_every_part_all_merge_alike_and_narrow_evenly() {
    let mut half = sample(4, true);
    half.rows[2].cells[1] = "some".into();
    for f in [sample(4, false), half] {
        let w = widths(&f);
        assert!(w.iter().all(|x| (x - w[0]).abs() < 0.01), "{w:?}");
        let w = widths(&narrow(f));
        let step = w[0] - w[1];
        assert!(
            step > 1.0 && w.windows(2).all(|p| (p[0] - p[1] - step).abs() < 0.01),
            "{w:?}"
        );
    }
}

#[test]
fn the_result_has_a_field_only_while_the_bands_merge() {
    let ids = |f: &Figure| {
        f.choices(colors(Look::HOUSE))
            .iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&Family::Streams.start()), ["form", "result"]);
    assert_eq!(ids(&narrow(Family::Streams.start())), ["form"]);
    let spots = Family::Streams.start().plan(AREA, colors(Look::HOUSE));
    assert_eq!(
        spot(&spots, "Result words")
            .text
            .as_ref()
            .unwrap()
            .paragraphs[0]
            .source,
        Some(Source::Words("result".into()))
    );
}

#[test]
fn something_drops_out_only_where_there_is_a_text_for_it() {
    let mut f = narrow(sample(3, true));
    f.rows[1].cells[2].clear();
    let spots = f.plan(AREA, colors(Look::HOUSE));
    let drops: Vec<&str> = spots
        .iter()
        .filter(|s| s.name.ends_with(" drop"))
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(drops, ["Part 1 drop", "Part 3 drop"]);
}

#[test]
fn streams_with_real_values_are_tidy() {
    for n in 2..=8 {
        for with_values in [false, true] {
            for f in [sample(n, with_values), narrow(sample(n, with_values))] {
                for area in [AREA, SMALL] {
                    check(&f, area, Look::HOUSE, true);
                    check(&f, area, Look::SLATE, false);
                }
            }
        }
    }
}

#[test]
fn a_value_far_below_the_others_still_shows_as_a_band() {
    for f in [
        streams(&[("A", "1000", ""), ("B", "1", "")]),
        narrow(streams(&[("A", "1000", ""), ("B", "1", "")])),
    ] {
        assert!(widths(&f)[1] >= 4.0);
        check(&f, AREA, Look::HOUSE, true);
        check(&f, SMALL, Look::HOUSE, true);
    }
}

#[test]
fn long_texts_of_streams_stay_apart() {
    let long = (
        "Extraordinarily comprehensive capability",
        "1 200 000",
        "A very long explanation that goes on and on about everything\nand then has a second phrase too",
    );
    for n in [2, 5, 8] {
        let mut f = streams(&vec![long; n]);
        f.words.insert(
            "result".into(),
            "An extraordinarily long name for what comes out of all of this".into(),
        );
        for f in [f.clone(), narrow(f)] {
            for area in [AREA, SMALL] {
                check_places(&f.plan(area, colors(Look::HOUSE)), area, "long streams");
            }
        }
    }
}

#[test]
fn a_full_list_says_so_in_good_words() {
    let mut f = sample(8, false);
    assert_eq!(
        f.apply(&Edit::AddPart { after: None }).unwrap_err(),
        "A diagram of streams holds 8 parts at most."
    );
}
