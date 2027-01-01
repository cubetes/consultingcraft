//! Pictures of the figures, for looking at them without PowerPoint:
//! `cargo run --offline -p cc-charts --example figures -- <folder> [theme id] [style id] [family]`

use cc_charts::figure::{svg, Colors, Edit, Family, Figure, Frame, Hand, Make, Row};
use cc_charts::style::Look;
use std::path::Path;

const AREA: Frame = Frame {
    x: 44.0,
    y: 110.0,
    width: 872.0,
    height: 390.0,
};
const SMALL: Frame = Frame {
    x: 300.0,
    y: 140.0,
    width: 360.0,
    height: 260.0,
};

type Scenes = Vec<(String, Figure)>;

const WORDS: [(&str, &str); 20] = [
    ("Direction", "Three goals, one owner each"),
    (
        "Portfolio",
        "Money follows the goals, reviewed twice a year",
    ),
    ("Processes", "Five end-to-end processes, one standard"),
    ("Suppliers", "Twelve partners instead of forty"),
    ("Skills", "600 people trained by June"),
    ("Culture", "Decisions where the work is done"),
    ("Data", "One source for every number"),
    ("Brand", "A promise people remember"),
    ("Pricing", "Value before discounts"),
    ("Service", "Answers within four hours"),
    ("Quality", "Right the first time"),
    ("Safety", "No shortcuts on site"),
    ("Finance", "Cash seen every week"),
    ("Talent", "A path for every role"),
    ("Sales", "Fewer, larger accounts"),
    ("Supply", "Two sources for key parts"),
    ("Research", "Ten tests a quarter"),
    ("Legal", "Contracts in plain words"),
    ("Systems", "One login for all tools"),
    ("Climate", "Half the emissions by 2030"),
];

fn with_parts(family: Family, n: usize) -> Figure {
    let mut f = family.start();
    f.rows = WORDS
        .iter()
        .take(n)
        .map(|(name, text)| Row {
            level: 0,
            cells: vec![(*name).into(), (*text).into()],
            ..Row::default()
        })
        .collect();
    f
}

fn grouped(mut f: Figure, size: usize, levels: u8) -> Figure {
    let names = [
        "Strategy",
        "Delivery",
        "People",
        "Customers",
        "Platform",
        "Money",
        "Risk",
    ];
    let areas = ["Run the business", "Change the business"];
    let parts = std::mem::take(&mut f.rows);
    for (i, part) in parts.into_iter().enumerate() {
        if levels > 1 && i % (2 * size) == 0 {
            f.rows.push(Row {
                level: 2,
                cells: vec![areas[i / size / 2 % 2].into(), String::new()],
                ..Row::default()
            });
        }
        if i % size == 0 {
            f.rows.push(Row {
                level: 1,
                cells: vec![names[i / size % 7].into(), String::new()],
                ..Row::default()
            });
        }
        f.rows.push(part);
    }
    f
}

fn choose(mut f: Figure, choices: &[(&str, i32)]) -> Figure {
    for &(id, value) in choices {
        if let Err(error) = f.apply(&Edit::Choose {
            id: id.into(),
            value,
        }) {
            eprintln!("{id} {value}: {error}");
        }
    }
    f
}

/// A route with `n` stops, `days` apart.
fn route(n: usize, days: u64) -> Figure {
    let mut f = Family::Route.start();
    let first = chrono::NaiveDate::from_ymd_opt(2026, 1, 12).unwrap();
    f.rows = WORDS
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, (name, text))| Row {
            cells: vec![
                (first + chrono::Days::new(days * i as u64))
                    .format("%-d %b %Y")
                    .to_string(),
                (*name).into(),
                (*text).into(),
            ],
            ..Row::default()
        })
        .collect();
    f
}

fn dated(dates: &[&str]) -> Figure {
    let mut f = route(dates.len(), 30);
    for (row, date) in f.rows.iter_mut().zip(dates) {
        row.cells[0] = (*date).into();
    }
    f
}

/// A fork behind the `after`th stop with names for its ways.
fn forked(f: Figure, after: i32) -> Figure {
    let mut f = choose(f, &[("fork", after)]);
    let names = ["Build in house", "Buy and adapt"];
    for (row, name) in f.rows.iter_mut().filter(|r| r.level > 0).zip(names) {
        row.cells[1] = name.into();
    }
    f
}

fn route_scenes() -> Scenes {
    let start = Family::Route.start();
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
    let mut long = route(6, 70);
    for row in &mut long.rows {
        row.cells[1] = format!("{} and everything around it", row.cells[1]);
        row.cells[2] = format!(
            "{}, written out at a length that no slide should carry\nwith a second phrase",
            row.cells[2]
        );
    }
    let out = [
        ("00-start", start.clone()),
        ("01-least", route(2, 200)),
        ("02-most", route(14, 30)),
        ("02-most-bydate", choose(route(14, 30), &[("spacing", 1)])),
        ("03-nine", route(9, 40)),
        ("10-above", choose(start.clone(), &[("texts", 0)])),
        ("11-below", choose(start.clone(), &[("texts", 1)])),
        (
            "12-bydate-today",
            choose(start.clone(), &[("spacing", 1), ("today", 1)]),
        ),
        ("13-uneven", choose(dated(&uneven), &[("spacing", 1)])),
        (
            "14-week-in-two-years",
            choose(dated(&week), &[("spacing", 1), ("today", 1)]),
        ),
        ("20-fork", forked(start.clone(), 3)),
        ("21-fork-after-first", forked(start.clone(), 1)),
        ("22-fork-before-last", forked(start.clone(), 5)),
        (
            "23-fork-bydate",
            choose(forked(route(8, 60), 3), &[("spacing", 1), ("today", 1)]),
        ),
        ("24-fork-most", forked(route(13, 30), 5)),
        ("30-long", long.clone()),
        ("31-long-most", {
            let mut f = route(14, 30);
            for row in &mut f.rows {
                row.cells[1] = format!("{} and partners", row.cells[1]);
            }
            f
        }),
        ("32-long-fork", forked(long, 2)),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn wheel_scenes() -> Scenes {
    round_scenes(Family::Wheel)
}

fn loop_scenes() -> Scenes {
    round_scenes(Family::Loop)
}

/// The wheel and the loop share most of their scenes.
fn round_scenes(family: Family) -> Scenes {
    let mut all = Scenes::new();
    let start = family.start();
    let (least, most) = family.parts();
    let mut add = |name: &str, f: Figure| all.push((name.to_string(), f));
    add("00-start", start.clone());
    add("01-least", with_parts(family, least));
    add("02-most", with_parts(family, most));
    add("03-nine", with_parts(family, 9));
    add("04-five", with_parts(family, 5));
    for choice in ["shape", "texts", "middle"] {
        for value in 0..3 {
            if family == Family::Wheel || choice != "shape" || value < 2 {
                add(
                    &format!("10-{choice}-{value}"),
                    choose(start.clone(), &[(choice, value)]),
                );
            }
        }
    }
    for icon in 0..8 {
        add(
            &format!("20-icon-{icon}"),
            choose(start.clone(), &[("middle", 2), ("icon", icon)]),
        );
    }
    for n in [3, 6, 8, 12] {
        for shape in 0..3 {
            if family == Family::Wheel || shape < 2 {
                add(
                    &format!("60-icons-{n:02}-shape-{shape}"),
                    choose(with_parts(family, n), &[("icons", 1), ("shape", shape)]),
                );
            }
        }
    }
    add("61-icons-start", choose(start.clone(), &[("icons", 1)]));
    add(
        "62-icons-inside",
        choose(start.clone(), &[("icons", 1), ("texts", 0)]),
    );
    add(
        "63-icons-beside",
        choose(start.clone(), &[("icons", 1), ("texts", 1)]),
    );
    add(
        "64-icons-highlight",
        choose(start.clone(), &[("icons", 1), ("highlight", 2)]),
    );
    for color in [1, 2, 3, 4, 7] {
        add(
            &format!("65-icons-color-{color}"),
            choose(
                start.clone(),
                &[("icons", 1), ("middle", 2), ("icon_color", color)],
            ),
        );
    }
    let mut long = with_parts(family, 6);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and partners", row.cells[0]);
    }
    add("66-icons-long-names", choose(long, &[("icons", 1)]));
    add("30-highlight", choose(start.clone(), &[("highlight", 4)]));
    if family == Family::Wheel {
        add("31-turn", choose(start.clone(), &[("turn", 30)]));
        add("40-rings-1", choose(start.clone(), &[("rings", 0)]));
        add(
            "41-rings-3",
            choose(grouped(with_parts(family, 8), 2, 2), &[]),
        );
        add("42-rings-3-twelve", grouped(with_parts(family, 12), 3, 2));
        add("43-groups-twenty", grouped(with_parts(family, 20), 4, 1));
        add(
            "44-arrows-groups",
            choose(grouped(with_parts(family, 6), 2, 1), &[("shape", 1)]),
        );
        add(
            "45-petals-groups",
            choose(grouped(with_parts(family, 6), 2, 1), &[("shape", 2)]),
        );
        add(
            "46-petals-plain",
            choose(with_parts(family, 7), &[("shape", 2)]),
        );
        add(
            "47-petals-two",
            choose(with_parts(family, 2), &[("shape", 2)]),
        );
        add(
            "48-inside-nine",
            choose(with_parts(family, 10), &[("texts", 0)]),
        );
    } else {
        add(
            "40-ways-none",
            choose(start.clone(), &[("ways_in", 0), ("ways_out", 0)]),
        );
        add("41-in-two", choose(start.clone(), &[("ways_in", 2)]));
        add("42-in-only", choose(start.clone(), &[("ways_out", 0)]));
        add("43-out-only", choose(start.clone(), &[("ways_in", 0)]));
        add(
            "44-blocks-in-two",
            choose(start.clone(), &[("ways_in", 2), ("shape", 0)]),
        );
        add(
            "45-blocks-none",
            choose(
                start.clone(),
                &[("ways_in", 0), ("ways_out", 0), ("shape", 0)],
            ),
        );
    }
    let mut long = with_parts(family, 6);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[1] = format!(
            "{}, written out at a length that no slide should carry\nwith a second phrase",
            row.cells[1]
        );
    }
    add("50-long", long);
    all
}

/// A hub with `n` parts, sizes in the third column.
fn hub_of(n: usize) -> Figure {
    let mut f = with_parts(Family::Hub, n);
    let sizes = [
        "90", "45", "60", "", "100", "20", "75", "35", "", "50", "80", "10",
    ];
    for (row, size) in f.rows.iter_mut().zip(sizes) {
        row.cells.push(size.into());
    }
    f
}

fn long(mut f: Figure) -> Figure {
    for row in &mut f.rows {
        if row.level == 0 {
            row.cells[0] = format!("{} and everything around it", row.cells[0]);
            row.cells[1] = format!(
                "{}, written out at length\nwith a second phrase",
                row.cells[1]
            );
        }
    }
    f
}

fn hub_scenes() -> Scenes {
    let start = Family::Hub.start();
    let out = [
        ("00-start", start.clone()),
        ("01-least", with_parts(Family::Hub, 2)),
        ("02-most", with_parts(Family::Hub, 12)),
        ("03-three", with_parts(Family::Hub, 3)),
        ("04-nine", with_parts(Family::Hub, 9)),
        ("10-hexagons", choose(start.clone(), &[("shape", 1)])),
        ("11-arrows", choose(start.clone(), &[("shape", 2)])),
        ("12-inside", choose(start.clone(), &[("texts", 0)])),
        ("13-beside", choose(start.clone(), &[("texts", 1)])),
        (
            "14-middle-icon",
            choose(start.clone(), &[("middle", 1), ("icon", 3)]),
        ),
        ("15-highlight", choose(start.clone(), &[("highlight", 3)])),
        ("20-bynumber", choose(hub_of(7), &[("size", 1)])),
        (
            "21-bynumber-hex",
            choose(hub_of(5), &[("size", 1), ("shape", 1), ("texts", 1)]),
        ),
        (
            "22-bynumber-arrows",
            choose(hub_of(8), &[("size", 1), ("shape", 2)]),
        ),
        ("23-bynumber-most", choose(hub_of(12), &[("size", 1)])),
        ("30-icons", choose(start.clone(), &[("icons", 1)])),
        (
            "31-icons-hex",
            choose(start.clone(), &[("icons", 1), ("shape", 1), ("middle", 1)]),
        ),
        (
            "32-icons-arrows",
            choose(
                start.clone(),
                &[("icons", 1), ("shape", 2), ("highlight", 2)],
            ),
        ),
        (
            "33-icons-most",
            choose(with_parts(Family::Hub, 12), &[("icons", 1)]),
        ),
        (
            "34-icons-beside",
            choose(start.clone(), &[("icons", 1), ("texts", 1)]),
        ),
        ("40-long", long(with_parts(Family::Hub, 6))),
        ("41-long-most", long(with_parts(Family::Hub, 12))),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn honeycomb_scenes() -> Scenes {
    let family = Family::Cluster;
    let start = family.start();
    let plain = |n| {
        let mut f = with_parts(family, n);
        for row in &mut f.rows {
            row.cells[1] = String::new();
        }
        f
    };
    let out = [
        ("00-start", start.clone()),
        ("01-least", with_parts(family, 2)),
        ("02-most", with_parts(family, 14)),
        ("03-three", with_parts(family, 3)),
        ("04-five", with_parts(family, 5)),
        ("05-seven-names", plain(7)),
        ("06-ten-names", plain(10)),
        ("07-fourteen-names", plain(14)),
        ("10-beside", choose(start.clone(), &[("texts", 1)])),
        ("11-both", choose(start.clone(), &[("texts", 2)])),
        ("12-highlight", choose(start.clone(), &[("highlight", 2)])),
        ("13-no-groups", with_parts(family, 7)),
        ("14-many-groups", grouped(with_parts(family, 14), 2, 1)),
        ("30-icons", choose(start.clone(), &[("icons", 1)])),
        (
            "31-icons-both",
            choose(start.clone(), &[("icons", 1), ("texts", 2)]),
        ),
        (
            "32-icons-beside",
            choose(start.clone(), &[("icons", 1), ("texts", 1)]),
        ),
        (
            "33-icons-most",
            choose(grouped(with_parts(family, 14), 5, 1), &[("icons", 1)]),
        ),
        ("34-icons-three", choose(plain(3), &[("icons", 1)])),
        ("40-long", long(start.clone())),
        ("41-long-most", long(with_parts(family, 14))),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn card_scenes() -> Scenes {
    let mut all = Scenes::new();
    let start = Family::Cards.start();
    let mut add = |name: &str, f: Figure| all.push((name.to_string(), f));
    add("00-start", start.clone());
    add("01-least", with_parts(Family::Cards, 2));
    add("02-most", with_parts(Family::Cards, 10));
    add("03-five", with_parts(Family::Cards, 5));
    add("04-seven", with_parts(Family::Cards, 7));
    add("10-bands", choose(start.clone(), &[("form", 1)]));
    add(
        "11-bands-most",
        choose(with_parts(Family::Cards, 10), &[("form", 1)]),
    );
    add(
        "12-bands-two",
        choose(with_parts(Family::Cards, 2), &[("form", 1)]),
    );
    add("13-no-numbers", choose(start.clone(), &[("numbers", 0)]));
    add(
        "14-bands-no-numbers",
        choose(start.clone(), &[("form", 1), ("numbers", 0)]),
    );
    add("20-highlight", choose(start.clone(), &[("highlight", 2)]));
    add(
        "21-bands-highlight",
        choose(start.clone(), &[("form", 1), ("highlight", 3)]),
    );
    add("30-icons", choose(start.clone(), &[("icons", 1)]));
    add(
        "31-icons-most",
        choose(with_parts(Family::Cards, 10), &[("icons", 1)]),
    );
    add(
        "32-icons-bands",
        choose(start.clone(), &[("icons", 1), ("form", 1)]),
    );
    add(
        "33-icons-bands-most",
        choose(with_parts(Family::Cards, 10), &[("icons", 1), ("form", 1)]),
    );
    add(
        "34-icons-no-numbers",
        choose(start.clone(), &[("icons", 1), ("numbers", 0)]),
    );
    add("40-long", long_parts(Family::Cards, 4));
    add("41-long-most", long_parts(Family::Cards, 10));
    add(
        "42-long-bands",
        choose(long_parts(Family::Cards, 6), &[("form", 1)]),
    );
    all
}

fn ribbon_scenes() -> Scenes {
    let mut all = Scenes::new();
    let start = Family::Ribbons.start();
    let mut add = |name: &str, f: Figure| all.push((name.to_string(), f));
    add("00-start", start.clone());
    add("01-least", with_parts(Family::Ribbons, 2));
    add("02-most", with_parts(Family::Ribbons, 8));
    add("10-turn", choose(start.clone(), &[("side", 1)]));
    add("11-growing", choose(start.clone(), &[("steps", 1)]));
    add(
        "12-turn-growing",
        choose(start.clone(), &[("side", 1), ("steps", 1)]),
    );
    add("13-no-numbers", choose(start.clone(), &[("numbers", 0)]));
    add(
        "14-most-turn-growing",
        choose(with_parts(Family::Ribbons, 8), &[("side", 1), ("steps", 1)]),
    );
    add("40-long", long_parts(Family::Ribbons, 4));
    add("41-long-most", long_parts(Family::Ribbons, 8));
    add(
        "42-long-turn",
        choose(long_parts(Family::Ribbons, 6), &[("side", 1)]),
    );
    all
}

/// Longer names and texts than a slide likes.
fn long_parts(family: Family, n: usize) -> Figure {
    let mut f = with_parts(family, n);
    for row in &mut f.rows {
        row.cells[0] = format!("{} and partners", row.cells[0]);
        row.cells[1] = format!(
            "{}, reviewed by the board each quarter\nWith one named owner",
            row.cells[1]
        );
    }
    f
}

/// A board with `n` columns.
fn board_of(n: i32) -> Figure {
    let mut f = choose(Family::Board.start(), &[("columns", n)]);
    for (i, row) in f.rows.iter_mut().enumerate().skip(4) {
        let (name, text) = WORDS[i];
        row.cells = vec![
            name.into(),
            text.into(),
            "Hours per case\nError rate".into(),
        ];
    }
    f
}

fn board_scenes() -> Scenes {
    let start = Family::Board.start();
    let mut long = board_of(5);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[1] = format!(
            "{}, written out at a length that no slide should carry",
            row.cells[1]
        );
        row.cells[2] = format!(
            "{}\nA third measure with a long name\nAnd a fourth one",
            row.cells[2]
        );
    }
    let out = [
        ("00-start", start.clone()),
        ("01-least", board_of(2)),
        ("02-most", board_of(8)),
        (
            "03-six-arrows",
            choose(board_of(6), &[("heads", 1), ("numbers", 1)]),
        ),
        ("10-rows-1", choose(start.clone(), &[("rows", 0)])),
        ("11-rows-2", choose(start.clone(), &[("rows", 1)])),
        ("12-arrows", choose(start.clone(), &[("heads", 1)])),
        ("13-numbers", choose(start.clone(), &[("numbers", 1)])),
        ("14-none-on-top", choose(start.clone(), &[("top", 0)])),
        ("15-roof", choose(start.clone(), &[("top", 2)])),
        (
            "16-house",
            choose(start.clone(), &[("top", 2), ("base", 1)]),
        ),
        ("17-base", choose(start.clone(), &[("base", 1)])),
        ("18-no-names", choose(start.clone(), &[("labels", 0)])),
        (
            "19-arrows-most",
            choose(board_of(8), &[("heads", 1), ("base", 1)]),
        ),
        ("30-long", long.clone()),
        ("31-long-most", {
            let mut f = long;
            f = choose(f, &[("columns", 8), ("top", 2), ("base", 1)]);
            f
        }),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

/// Layers with so many boxes each.
fn layers_of(boxes: &[usize]) -> Figure {
    let mut f = Family::Layers.start();
    f.rows = Vec::new();
    let mut words = WORDS.iter().cycle();
    let names = [
        "Ambition",
        "Strategy",
        "Capabilities",
        "Processes",
        "Systems",
        "Foundations",
    ];
    for (l, &n) in boxes.iter().enumerate() {
        f.rows.push(Row {
            level: 1,
            cells: vec![names[l].into(), String::new()],
            ..Row::default()
        });
        for (name, text) in words.by_ref().take(n) {
            f.rows.push(Row {
                cells: vec![(*name).into(), (*text).into()],
                ..Row::default()
            });
        }
    }
    f
}

fn layers_scenes() -> Scenes {
    let start = Family::Layers.start();
    let mut long = layers_of(&[1, 2, 3, 4]);
    for row in long.rows.iter_mut().filter(|r| r.level == 0) {
        row.cells[1] = format!(
            "{}, written out at a length that no box can carry\nwith a second phrase",
            row.cells[1]
        );
    }
    let out = [
        ("00-start", start.clone()),
        ("01-least", layers_of(&[1, 1])),
        ("02-most", layers_of(&[1, 2, 3, 4, 6, 8])),
        ("03-six-single", layers_of(&[1, 1, 1, 1, 1, 1])),
        ("04-wide-top", layers_of(&[5, 2, 1])),
        ("10-down", choose(start.clone(), &[("form", 1)])),
        ("11-bands", choose(start.clone(), &[("form", 2)])),
        ("12-inside", choose(start.clone(), &[("names", 1)])),
        (
            "13-down-inside",
            choose(start.clone(), &[("form", 1), ("names", 1)]),
        ),
        (
            "14-bands-inside",
            choose(start.clone(), &[("form", 2), ("names", 1)]),
        ),
        ("15-highlight", choose(start.clone(), &[("strong", 2)])),
        (
            "16-highlight-bottom",
            choose(start.clone(), &[("strong", 4), ("form", 2)]),
        ),
        (
            "17-most-bands",
            choose(layers_of(&[1, 2, 3, 4, 6, 8]), &[("form", 2)]),
        ),
        ("30-long", long.clone()),
        ("31-long-bands", choose(long, &[("form", 2)])),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn jigsaw_scenes() -> Scenes {
    grid_scenes(Family::Jigsaw, 6)
}

fn cogs_scenes() -> Scenes {
    grid_scenes(Family::Cogs, 5)
}

/// The jigsaw and the cogs share their scenes.
fn grid_scenes(family: Family, usual: usize) -> Scenes {
    let start = family.start();
    let (least, most) = family.parts();
    let icons = |f: Figure, more: &[(&str, i32)]| choose(choose(f, &[("icons", 1)]), more);
    let mut long = with_parts(family, usual);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[1] = format!(
            "{}, written out at a length that no slide should carry",
            row.cells[1]
        );
    }
    let mut out = vec![
        ("00-start", start.clone()),
        ("01-least", with_parts(family, least)),
        ("02-most", with_parts(family, most)),
        ("03-eight", with_parts(family, 8)),
        ("10-texts-inside", choose(start.clone(), &[("texts", 0)])),
        ("11-texts-beside", choose(start.clone(), &[("texts", 1)])),
        ("12-texts-both", choose(start.clone(), &[("texts", 2)])),
        ("20-pulled", choose(start.clone(), &[("pulled", 1)])),
        (
            "21-pulled-middle",
            choose(with_parts(family, usual), &[("pulled", 2)]),
        ),
        ("30-icons", icons(start.clone(), &[])),
        ("31-icons-most", icons(with_parts(family, most), &[])),
        ("32-icons-beside", icons(start.clone(), &[("texts", 1)])),
        (
            "33-icons-three",
            icons(with_parts(family, 3), &[("icon_color", 3)]),
        ),
        ("40-long", long.clone()),
        ("41-long-most", {
            let mut f = with_parts(family, most);
            f.rows
                .iter_mut()
                .for_each(|r| r.cells[0] += " and partners");
            f
        }),
    ];
    if family == Family::Cogs {
        out.push(("50-big", choose(start.clone(), &[("size", 1)])));
        out.push((
            "51-big-pulled",
            choose(with_parts(family, 7), &[("size", 1), ("pulled", 4)]),
        ));
    } else {
        out.push((
            "50-pulled-corner",
            choose(with_parts(family, 8), &[("pulled", 8)]),
        ));
        out.push(("51-short-row", with_parts(family, 7)));
        out.push(("52-twelve", with_parts(family, 12)));
        out.push((
            "53-six-columns",
            choose(with_parts(family, 16), &[("columns", 6)]),
        ));
        out.push((
            "54-pulled-inside",
            choose(with_parts(family, 9), &[("pulled", 5)]),
        ));
    }
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn meter_scenes() -> Scenes {
    let start = Family::Meters.start();
    let n = |n: usize| {
        let values = ["72 %", "45", "88", "8", "100 %", "0"];
        let mut f = with_parts(Family::Meters, n);
        for (row, value) in f.rows.iter_mut().zip(values) {
            row.cells.insert(1, value.into());
        }
        f
    };
    let mut long = n(4);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[2] = format!(
            "{}, written out at a length that no slide should carry",
            row.cells[2]
        );
    }
    let mut odd = n(3);
    for (row, value) in odd.rows.iter_mut().zip(["0.72", "soon", "0,05"]) {
        row.cells[1] = value.into();
    }
    let mut out = vec![("00-start".to_string(), start.clone())];
    for (form, name) in ["gauge", "ring", "bar"].into_iter().enumerate() {
        let form = form as i32;
        for count in [1, 3, 4, 6] {
            out.push((
                format!("1-{name}-{count}"),
                choose(n(count), &[("form", form)]),
            ));
        }
        for steps in [0, 1, 20] {
            out.push((
                format!("2-{name}-steps-{steps:02}"),
                choose(start.clone(), &[("form", form), ("steps", steps)]),
            ));
        }
        out.push((
            format!("3-{name}-limits"),
            choose(start.clone(), &[("form", form), ("colors", 1)]),
        ));
        out.push((
            format!("4-{name}-long"),
            choose(long.clone(), &[("form", form)]),
        ));
    }
    out.push(("5-odd-values".to_string(), odd));
    out
}

fn stream_scenes() -> Scenes {
    let start = Family::Streams.start();
    let n = |n: usize, with_values: bool| {
        let values = ["40", "25", "20", "15", "12", "10", "8", "5"];
        let mut f = with_parts(Family::Streams, n);
        for (row, value) in f.rows.iter_mut().zip(values) {
            row.cells.insert(
                1,
                if with_values {
                    value.into()
                } else {
                    String::new()
                },
            );
        }
        f.words.insert("result".into(), "One plan".into());
        f
    };
    let mut long = n(5, true);
    for row in &mut long.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[2] = format!(
            "{}, written out at a length that no slide should carry",
            row.cells[2]
        );
    }
    long.words.insert(
        "result".into(),
        "Everything that comes out of all of this together".into(),
    );
    let mut uneven = n(3, true);
    for (row, value) in uneven.rows.iter_mut().zip(["900", "40", "5"]) {
        row.cells[1] = value.into();
    }
    let mut bare = start.clone();
    for row in &mut bare.rows {
        row.cells[2].clear();
    }
    let mut out = Vec::new();
    for (form, name) in ["merge", "narrow"].into_iter().enumerate() {
        let form = form as i32;
        let mut add = |scene: &str, f: &Figure| {
            out.push((
                format!("{name}-{scene}"),
                choose(f.clone(), &[("form", form)]),
            ))
        };
        add("00-start", &start);
        for count in [2, 5, 8] {
            add(&format!("1-{count}"), &n(count, true));
        }
        add("2-alike-8", &n(8, false));
        add("2-alike-3", &n(3, false));
        add("3-uneven", &uneven);
        add("4-long", &long);
        add("5-no-texts", &bare);
    }
    out
}

fn overlap_scenes() -> Scenes {
    let start = Family::Overlaps.start();
    let n = |n: usize, words: &[&str]| {
        let mut f = with_parts(Family::Overlaps, n);
        let ids: &[&str] = match n {
            2 => &["o12"],
            3 => &["o12", "o13", "o23", "o123"],
            _ => &["o12", "o23", "o34", "o14", "o1234"],
        };
        f.words = ids
            .iter()
            .zip(words.iter().cycle())
            .map(|(&id, &w)| (id.to_string(), w.to_string()))
            .collect();
        f
    };
    let short = ["Plan", "Price", "Reach", "Trust", "Sweet spot"];
    let long = [
        "What both of them need",
        "Shared with the other one",
        "Where the work overlaps",
        "Nobody owns it yet",
        "All of it at once",
    ];
    let mut names = n(3, &short);
    for row in &mut names.rows {
        row.cells[0] = format!("{} and everything around it", row.cells[0]);
        row.cells[1] = format!(
            "{}, written out at a length that no slide should carry",
            row.cells[1]
        );
    }
    let mut bare = start.clone();
    bare.words.clear();
    for row in &mut bare.rows {
        row.cells[1].clear();
    }
    let out = [
        ("00-start", start),
        ("01-two", n(2, &short)),
        ("02-three", n(3, &short)),
        ("03-four", n(4, &short)),
        ("04-two-words", n(2, &long)),
        ("05-three-words", n(3, &long)),
        ("06-four-words", n(4, &long)),
        ("07-long-names", names),
        ("08-bare", bare),
    ];
    out.into_iter()
        .map(|(name, f)| (name.to_string(), f))
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().unwrap_or_else(|| "figures".into());
    let look = Look::from_id(&args.next().unwrap_or_else(|| "house".into()));
    // The word "theme" is the hand of the look. Any other than one of our styles is Plain.
    let style = args.next().unwrap_or_default();
    let hand = (style == "theme").then(|| Hand::of(look.id()));
    let make = Make::ours().iter().find(|(id, _)| *id == style);
    let make = make.map(|(_, make)| make);
    // A last word draws one family only, by its name.
    let only = args.next();
    let families: [(Family, fn() -> Scenes); 14] = [
        (Family::Wheel, wheel_scenes),
        (Family::Loop, loop_scenes),
        (Family::Route, route_scenes),
        (Family::Hub, hub_scenes),
        (Family::Cluster, honeycomb_scenes),
        (Family::Cards, card_scenes),
        (Family::Ribbons, ribbon_scenes),
        (Family::Board, board_scenes),
        (Family::Layers, layers_scenes),
        (Family::Jigsaw, jigsaw_scenes),
        (Family::Cogs, cogs_scenes),
        (Family::Meters, meter_scenes),
        (Family::Streams, stream_scenes),
        (Family::Overlaps, overlap_scenes),
    ];
    let mut all = Scenes::new();
    for (family, scenes) in families {
        let name = family.name().to_lowercase();
        if only.as_deref().is_none_or(|only| only == name) {
            let scenes = scenes().into_iter();
            all.extend(scenes.map(|(scene, f)| (format!("{name}-{scene}"), f)));
        }
    }
    let style = look.style();
    let colors = Colors {
        style,
        ground: style.ground,
    };
    let _ = std::fs::create_dir_all(&folder);
    for (name, figure) in all {
        for (suffix, area) in [("", AREA), ("-small", SMALL)] {
            let spots = match hand {
                Some(hand) => figure.by_hand(area, colors, hand),
                None => figure.drawn(area, colors, make),
            };
            let picture = svg(&spots, style.ground, &style.font);
            let path = Path::new(&folder).join(format!("{name}{suffix}.svg"));
            if let Err(error) = std::fs::write(&path, picture) {
                eprintln!("{}: {error}", path.display());
            }
        }
    }
}
