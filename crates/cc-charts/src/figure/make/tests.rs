//! What must hold for every style, in our themes and in some that nobody would choose.

use super::super::draw::{frame_of, polygon};
use super::super::tests::{all_figures, AREA, SMALL};
use super::super::{
    Colors, Family, Figure, Frame, Gradient, IconPicture, Outline, Point, Role, Row, Spot, State,
    Text,
};
use super::words::{apart, lightness};
use super::{is_in, neighbors, seen_at, taken, word_box, Hand, Make};
use crate::palette::{contrast_ratio, readable_on};
use crate::style::{mix, Look, Theme};
use std::collections::BTreeSet;

/// What no style of ours does: laps, runs away from the middle, hard edges, colors that let the ground through.
const PROBE: &str = r#"{"name":"Probe","help":"","corner":3,"gap":-7,"roles":{
    "part":{"fill":{"run":"center","angle":0,"stops":[[0,"own",24],[40,"own",24],[40,"own+8",40],[100,"own-8",60]]},"line":["white",0.75,45]},
    "marked":{"fill":{"run":"part","angle":90,"stops":[[0,"own",0],[100,"lamp",0],[100,"own",0]]}},
    "back":{"fill":{"run":"figure","angle":120,"fold":100,"stops":[[20,"now",50],[80,"now",50]]}},
    "ring":{"fill":{"run":"figure","angle":200,"fold":10,"stops":[[0,"own",0],[50,"own",0],[50,"own>ground@20",0],[100,"own",30]]}},
    "body":{"fill":"now>ink@80"},
    "tile":{"fill":{"run":"part","angle":45,"stops":[[0,"now",70],[100,"now",70]]}},
    "road":{"line":["accent",3,50]},
    "mark":{"fill":"ground"}}}"#;

fn makes() -> Vec<Make> {
    let ours = Make::ours().iter().map(|(_, make)| make.clone());
    ours.chain([Make::parsed(PROBE).unwrap()]).collect()
}

/// Our six themes come first. Then pale yellow on cream, only greys, blue and near black on black, two reds that are
/// almost one, and House on a dark slide.
fn grounds() -> Vec<(String, Colors<'static>)> {
    let odd = [
        r##"{"name":"Yellow","ground":"#FFFDF0","ink":"#3A3412","accent":"#E8D24A","series":["#F2E27A","#E8D24A","#FFF1A8","#F7EFC2","#D9C53C","#FBF6D5","#CDBB45","#F5DE5C"],"pattern_colors":["#FFF3A0","#E8D24A"]}"##,
        r##"{"name":"Greys","ground":"#F4F4F4","ink":"#1A1A1A","accent":"#555555","series":["#333333","#777777","#AAAAAA","#D8D8D8","#555555","#BBBBBB","#444444","#999999"],"pattern_colors":["#CCCCCC","#444444"]}"##,
        r##"{"name":"Black","ground":"#050505","ink":"#EDEDED","accent":"#3A3AFF","series":["#101830","#1C2A55","#26336E","#2F2F2F","#1A1A40","#3B3B3B","#0E2233","#444466"],"card":"#0C0C0C","pattern_colors":["#22224A","#0A0A14"]}"##,
        r##"{"name":"Reds","ground":"#FFFFFF","ink":"#111111","accent":"#C8102E","series":["#C8102E","#C4122F","#111111","#DDDDDD","#8A0B20","#888888","#C8102F","#E06070"],"pattern_colors":["#C8102E","#C6112E"]}"##,
    ];
    let odd = odd.map(|file| serde_json::from_str::<Theme>(file).unwrap().add());
    let mut out: Vec<(String, Colors)> = Look::ALL
        .into_iter()
        .chain(odd)
        .map(|look| {
            let style = look.style();
            let ground = style.ground;
            (style.name.clone(), Colors { style, ground })
        })
        .collect();
    let ground = 0x12263F;
    let style = Look::HOUSE.style_on(ground);
    out.push(("House on dark".into(), Colors { style, ground }));
    out
}

/// What starts the name of a drawing in the hand of its theme.
const BY_HAND: &str = "Theme's Own";

/// Whether the look was chosen from pictures. It may go further from Plain than a file from outside.
fn is_chosen(what: &str) -> bool {
    what.starts_with(BY_HAND) || what.starts_with("Colored Glass")
}

fn hands() -> impl Iterator<Item = (&'static Hand, Colors<'static>)> {
    Look::ALL.into_iter().map(|look| {
        let style = look.style();
        let ground = style.ground;
        (Hand::of(look.id()), Colors { style, ground })
    })
}

/// The shapes of the plan, and those that a hand has added.
fn parted(plan: &[Spot], styled: Vec<Spot>) -> (Vec<Spot>, Vec<Spot>) {
    let names: BTreeSet<&str> = plan.iter().map(|s| s.name.as_str()).collect();
    let is_of_plan = |s: &Spot| names.contains(s.name.as_str());
    styled.into_iter().partition(is_of_plan)
}

/// With the words of a free form back on it, as the plan has them.
fn joined(drawing: Vec<Spot>) -> Vec<Spot> {
    let mut out: Vec<Spot> = Vec::new();
    for spot in drawing {
        let ground = format!("{} ground", spot.name);
        match out.last_mut().filter(|under| under.name == ground) {
            Some(under) => (under.name, under.text) = (spot.name, spot.text),
            None => out.push(spot),
        }
    }
    out
}

/// Every figure in every theme and style, with its plan, and in the hand of its theme without what that adds. Each is
/// drawn in one theme of four, in turns.
fn each(mut see: impl FnMut(&str, Colors, &[Spot], &[Spot])) {
    each_drawing(|what, colors, plan, styled, _| see(what, colors, plan, styled));
}

/// As `each`, and last the shapes as they come onto the slide.
fn each_drawing(mut see: impl FnMut(&str, Colors, &[Spot], &[Spot], &[Spot])) {
    let (makes, grounds) = (makes(), grounds());
    let mut turn = 0;
    for family in Family::ALL {
        let figures = all_figures(family).into_iter().map(|f| (f, AREA));
        let small = [family.start()].map(|f| (f, SMALL));
        for (f, area) in figures.chain(small) {
            turn += 1;
            for (i, (name, colors)) in grounds.iter().enumerate() {
                if (i + turn) % 4 != 0 && f != family.start() {
                    continue;
                }
                let plan = f.plan(area, *colors);
                for make in &makes {
                    let what = format!("{} {name} {}", make.name, what(&f));
                    let drawing = f.drawn(area, *colors, Some(make));
                    let mut styled = joined(drawing.clone());
                    // The arrow of a stream can go behind what flows into it.
                    styled.sort_by_key(|s| plan.iter().position(|p| p.name == s.name));
                    // An odd style or theme can lose so much that all goes back to Plain.
                    let is_ours = make.name != "Probe" && i < Look::ALL.len();
                    assert!(styled != plan || !is_ours, "{what}: nothing was styled");
                    see(&what, *colors, &plan, &styled, &drawing);
                }
                let house = (name == "House on dark").then_some(&Look::HOUSE);
                if let Some(look) = Look::ALL.get(i).or(house) {
                    let what = format!("{BY_HAND} {name} {}", what(&f));
                    let drawing = f.by_hand(area, *colors, Hand::of(look.id()));
                    let (styled, _) = parted(&plan, joined(drawing.clone()));
                    // The ways of a fork keep their colors.
                    let roads = plan.iter().filter(|s| s.role == Role::Road);
                    let is_forked = roads.count() > 1;
                    assert!(styled != plan || is_forked, "{what}: nothing was styled");
                    see(&what, *colors, &plan, &styled, &drawing);
                }
            }
        }
    }
}

fn what(f: &Figure) -> String {
    format!("{:?} of {} {:?}", f.family, f.rows.len(), f.choices)
}

fn middle(f: Frame) -> Point {
    (f.x + f.width / 2.0, f.y + f.height / 2.0)
}

fn is_closed(spot: &Spot) -> bool {
    let is_open = matches!(
        spot.outline,
        Outline::Path {
            is_closed: false,
            ..
        }
    );
    spot.fill.is_some() && !is_open
}

/// All colors one sees on a shape, with the ground shining through.
fn seen(spot: &Spot, ground: u32) -> Vec<u32> {
    match &spot.gradient {
        Some(g) => {
            let through = |t: f64| (t * 100.0).round() as u32;
            let seen = g
                .stops
                .iter()
                .map(|s| mix(s.rgb, ground, through(s.transparency)));
            seen.collect()
        }
        None => spot.fill.into_iter().collect(),
    }
}

fn in_the_middle(spot: &Spot, ground: u32) -> u32 {
    seen_at(spot, middle(frame_of(&spot.outline)), ground)
}

#[test]
fn plain_is_the_plan() {
    for f in Family::ALL.into_iter().flat_map(all_figures) {
        for (_, colors) in grounds().into_iter().step_by(5) {
            assert_eq!(f.drawn(AREA, colors, None), f.plan(AREA, colors));
        }
    }
    let ids: Vec<&str> = Make::ours().iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, ["soft_light", "colored_glass"]);
}

/// PowerPoint gives a free form no room for words: there they neither wrap nor have margins.
#[test]
fn words_never_stand_on_a_free_form() {
    let mut seen = BTreeSet::new();
    each_drawing(|what, _, plan, _, drawing| {
        for spots in [plan, drawing] {
            let is_free_form = |s: &&Spot| matches!(s.outline, Outline::Path { .. });
            let wrong = spots.iter().find(|s| s.text.is_some() && is_free_form(s));
            assert!(wrong.is_none(), "{what}: {}", wrong.unwrap().name);
            let names: BTreeSet<&String> = spots.iter().map(|s| &s.name).collect();
            assert_eq!(names.len(), spots.len(), "{what}: two have one name");
        }
        // What is typed on the slide goes to the list by the name in the plan.
        let with_words = |spots: &[Spot]| -> BTreeSet<String> {
            let spots = spots.iter().filter(|s| s.text.is_some());
            spots.map(|s| s.name.clone()).collect()
        };
        assert_eq!(with_words(plan), with_words(drawing), "{what}");
        let in_plan = |s: &Spot| plan.iter().find(|was| was.name == s.name);
        let apart = drawing.windows(2).filter(|pair| {
            in_plan(&pair[0]).is_none() && pair[0].name == format!("{} ground", pair[1].name)
        });
        for pair in apart {
            let (ground, words) = (&pair[0], &pair[1]);
            let was = in_plan(words).unwrap();
            assert_eq!(
                (words.fill, words.line, &words.gradient),
                (None, None, &None)
            );
            let room = Outline::Rounded {
                frame: was.text.as_ref().unwrap().room,
                radius: 0.0,
            };
            assert_eq!(words.outline, room, "{what}: {}", words.name);
            assert_eq!(word_box(words), word_box(was), "{what}: {}", words.name);
            assert_eq!((words.row, words.state), (was.row, was.state));
            assert_eq!((ground.row, ground.role), (was.row, was.role));
            seen.insert(what.split(' ').next().unwrap().to_string());
        }
    });
    assert_eq!(seen, BTreeSet::from(["Soft".into(), "Theme's".into()]));
}

#[test]
fn words_stay_and_read() {
    each(|what, colors, plan, styled| {
        let is_by_hand = is_chosen(what);
        // A hand can turn words light or dark.
        let but_color = |text: &Option<Text>| {
            let mut text = text.clone();
            for p in text.iter_mut().flat_map(|t| &mut t.paragraphs) {
                p.rgb = if is_by_hand { 0 } else { p.rgb };
            }
            text
        };
        for (n, (was, is)) in plan.iter().zip(styled).enumerate() {
            assert_eq!(
                (but_color(&was.text), was.turn),
                (but_color(&is.text), is.turn),
                "{what}: {}",
                is.name
            );
            if is.role == Role::Icon {
                let fill = if is_by_hand { is.fill } else { was.fill };
                let was = Spot {
                    fill,
                    ..was.clone()
                };
                assert_eq!(was, *is, "{what}");
            }
            let Some(text) = &is.text else { continue };
            let at = middle(text.room);
            let behind = styled[..=n].iter().rposition(|s| {
                is_closed(s) && s.role != Role::Icon && is_in(&polygon(&s.outline), at)
            });
            let Some(behind) = behind else { continue };
            // Its light can lie beside the words: `words_read_where_parts_lap` looks at each place.
            if is_by_hand && styled[behind].gradient.is_some() {
                continue;
            }
            for (p, was) in text
                .paragraphs
                .iter()
                .zip(&was.text.iter().next().unwrap().paragraphs)
            {
                let before = plan[behind]
                    .fill
                    .map_or(4.5, |fill| contrast_ratio(was.rgb, fill));
                for color in seen(&styled[behind], colors.ground) {
                    let reads = contrast_ratio(p.rgb, color);
                    assert!(
                        // Half a step of 255 is lost where the ground shines through.
                        reads >= before.min(4.5) - 0.05,
                        "{what}: {} {:06X} on {color:06X} is {reads:.2}, was {before:.2}",
                        is.name,
                        p.rgb
                    );
                }
            }
        }
    });
}

#[test]
fn words_read_where_parts_lap() {
    each(|what, colors, plan, styled| {
        if what.starts_with("Probe") {
            return;
        }
        let edges = |spots: &[Spot]| -> Vec<Vec<Point>> {
            let is_seen = |s: &Spot| is_closed(s) && s.role != Role::Icon;
            let edge = |s: &Spot| match is_seen(s) {
                true => polygon(&s.outline),
                false => Vec::new(),
            };
            spots.iter().map(edge).collect()
        };
        let (edges_was, edges_is) = (edges(plan), edges(styled));
        // What one sees at a place, with all that shines through from below.
        let seen_through = |spots: &[Spot], edges: &[Vec<Point>], at: Point| {
            let under = spots.iter().zip(edges).filter(|(_, edge)| is_in(edge, at));
            under.fold(colors.ground, |below, (spot, _)| seen_at(spot, at, below))
        };
        for (n, spot) in styled.iter().enumerate() {
            if let (Role::Icon, Some(now), Some(plain)) = (spot.role, spot.fill, plan[n].fill) {
                let at = middle(frame_of(&spot.outline));
                let was = contrast_ratio(plain, seen_through(&plan[..n], &edges_was, at));
                let is = contrast_ratio(now, seen_through(&styled[..n], &edges_is, at));
                assert!(
                    is >= was.min(3.0) - 0.05,
                    "{what}: {} is {is:.2}, was {was:.2}",
                    spot.name
                );
            }
            let (Some(text), Some([a, b, _, d])) = (&spot.text, word_box(spot)) else {
                continue;
            };
            let place = |u: f64, v: f64| {
                let on = |a: f64, b: f64, d: f64| a + (b - a) * u + (d - a) * v;
                (on(a.0, b.0, d.0), on(a.1, b.1, d.1))
            };
            let across = [0.0, 0.25, 0.5, 0.75, 1.0];
            for at in across
                .into_iter()
                .flat_map(|u| [0.1, 0.5, 0.9].map(|v| place(u, v)))
            {
                let was = seen_through(&plan[..=n], &edges_was, at);
                let is = seen_through(&styled[..=n], &edges_is, at);
                let in_plain = &plan[n].text.as_ref().unwrap().paragraphs;
                for (p, plain) in text.paragraphs.iter().zip(in_plain) {
                    let (before, now) = (contrast_ratio(plain.rgb, was), contrast_ratio(p.rgb, is));
                    // What nobody can read in Plain cannot get worse.
                    assert!(
                        before < 1.5 || now >= before.min(4.5) - 0.05,
                        "{what}: {} {:06X} on {is:06X} at {at:.0?} is {now:.2}, was {before:.2}",
                        spot.name,
                        p.rgb
                    );
                }
            }
        }
    });
}

#[test]
fn a_style_keeps_the_meaning() {
    each(|what, colors, plan, styled| {
        let ground = colors.ground;
        let was: Vec<u32> = plan.iter().map(|s| s.fill.unwrap_or(ground)).collect();
        let is: Vec<u32> = styled.iter().map(|s| in_the_middle(s, ground)).collect();
        // The approved pictures go further from Plain than a file may. Two groups, and a filled step and an
        // empty one, have to be told apart at a glance, which takes 25. A pale card can be as light as the slide where
        // its edge is seen, from 3 on, and its heading says that it is highlighted. Shapes of two kinds are told apart by
        // their place.
        let is_by_hand = is_chosen(what);
        let is_quiet = |i: usize| matches!(plan[i].role, Role::Body | Role::Measure | Role::Tile);
        let keeps = |a: usize, b: usize| {
            let (one, other) = (&plan[a], &plan[b]);
            // The ring around all groups has the color of the text.
            let ink = readable_on(colors.style.ink, ground);
            let is_around = one.role == Role::Ring && [one.own, other.own].contains(&ink);
            if is_by_hand && (one.role != other.role || is_around || is_quiet(a)) {
                return;
            }
            let states = [one.state, other.state];
            let is_highlight = states.contains(&State::Marked) && states.contains(&State::Back);
            let (before, now) = (apart(was[a], was[b]), apart(is[a], is[b]));
            let least = match is_by_hand && !is_highlight {
                true => (before * 0.6).min(25.0),
                false => before * 0.9,
            };
            assert!(
                now >= least - 0.01,
                "{what}: {} and {} were {before:.1} apart, now {now:.1}",
                plan[a].name,
                plan[b].name
            );
        };
        let filled: Vec<usize> = (0..plan.len())
            .filter(|&i| is_closed(&plan[i]) && !matches!(plan[i].role, Role::Icon | Role::Mark))
            .collect();
        for &a in &filled {
            let (before, now) = (
                contrast_ratio(was[a], ground),
                contrast_ratio(is[a], ground),
            );
            let has_edge = seen(&styled[a], ground)
                .into_iter()
                .chain(
                    styled[a]
                        .line
                        .map(|l| mix(l.rgb, ground, (l.clear * 100.0).round() as u32)),
                )
                .any(|c| apart(c, ground) >= 3.0);
            let is_seen = apart(is[a], ground) >= 25.0 || is_quiet(a) && has_edge;
            assert!(
                now >= before.min(1.2) - 0.005 || is_by_hand && is_seen,
                "{what}: {} is {now:.3} from the ground, was {before:.3}",
                plan[a].name
            );
            for &b in &filled {
                let (one, other) = (plan[a].state, plan[b].state);
                let is_told = (one == State::Marked && other == State::Back)
                    || (one == State::Empty && other != State::Empty);
                if is_told && plan[a].role == plan[b].role {
                    keeps(a, b);
                }
            }
        }
        for (a, b) in neighbors(plan) {
            keeps(a, b);
        }
        let layers = |colors: &[u32]| -> Vec<f64> {
            let layer = |i: &usize| plan[*i].role == Role::Layer && plan[*i].state == State::Usual;
            (0..plan.len())
                .filter(layer)
                .map(|i| lightness(colors[i]))
                .collect()
        };
        for (before, now) in layers(&was).windows(2).zip(layers(&is).windows(2)) {
            assert_eq!(
                before[0].total_cmp(&before[1]),
                now[0].total_cmp(&now[1]),
                "{what}: layers {before:.0?} are now {now:.0?}"
            );
        }
    });
}

#[test]
fn shapes_stay_in_place() {
    each(|what, _, plan, styled| {
        let most = match what.split(' ').next() {
            // Its laps are close to the widest there can be.
            Some("Probe") => 8.0,
            // Panes of glass reach 7 pt into each other. A part at the edge of a figure grows to one side only, so its
            // middle goes by half of that and by what the whole figure is drawn in again. Words, icons and the ends of
            // lines stay where they are.
            Some("Colored") => 6.5,
            _ => 4.0,
        };
        assert_eq!(plan.len(), styled.len(), "{what}");
        // Left, top, right, bottom.
        let around = |spots: &[Spot], is_in: fn(&&Spot) -> bool| {
            let mut all = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for f in spots.iter().filter(is_in).map(|s| frame_of(&s.outline)) {
                all = [
                    all[0].min(f.x),
                    all[1].min(f.y),
                    all[2].max(f.x + f.width),
                    all[3].max(f.y + f.height),
                ];
            }
            all
        };
        let joined = |s: &&Spot| s.joint.is_some();
        for (was, is) in around(plan, joined).into_iter().zip(around(styled, joined)) {
            assert!(
                (was - is).abs() <= 0.5,
                "{what}: the edge went from {was} to {is}"
            );
        }
        let (was, is) = (
            around(plan, |s| is_closed(s)),
            around(styled, |s| is_closed(s)),
        );
        for (side, (was, is)) in was.into_iter().zip(is).enumerate() {
            // Only a round tip ends a little earlier.
            let out = if side < 2 { was - is } else { is - was };
            assert!(
                (-3.0..=0.5).contains(&out),
                "{what}: the edge went from {was} to {is}"
            );
        }
        for (was, is) in plan.iter().zip(styled) {
            assert_eq!(
                (&was.name, was.row, was.role),
                (&is.name, is.row, is.role),
                "{what}"
            );
            let (a, b) = (
                middle(frame_of(&was.outline)),
                middle(frame_of(&is.outline)),
            );
            assert!(
                (a.0 - b.0).hypot(a.1 - b.1) <= most,
                "{what}: {} went from {a:?} to {b:?}",
                is.name
            );
        }
    });
}

/// The start figure with names and texts that go on and on.
fn long(family: Family) -> Figure {
    let mut f = family.start();
    let name = family.name_column();
    for row in f.rows.iter_mut().filter(|r| r.level == 0) {
        row.cells[name] += " and everything around it";
        if let Some(text) = row.cells.get_mut(name + 1) {
            *text += ", written out at length\nwith a second phrase";
        }
    }
    f
}

/// How much of the room for its words a shape takes in PowerPoint, which keeps them inside round corners and ovals.
/// Left, top, right, bottom.
fn taken_from_words(spot: &Spot) -> Option<[f64; 4]> {
    let (room, f) = (spot.text.as_ref()?.room, frame_of(&spot.outline));
    let (x, y) = match spot.outline {
        Outline::Rounded { radius, .. } => (0.29289 * radius, 0.29289 * radius),
        Outline::Oval(_) => (0.14645 * f.width, 0.14645 * f.height),
        Outline::Path { .. } => panic!("{}: PowerPoint has no room for words here", spot.name),
    };
    let taken = [
        f.x + x - room.x,
        f.y + y - room.y,
        room.x + room.width - (f.x + f.width - x),
        room.y + room.height - (f.y + f.height - y),
    ];
    Some(taken.map(|side| side.max(0.0)))
}

#[test]
fn a_round_corner_never_moves_a_word() {
    let (_, colors) = grounds().swap_remove(0);
    let mut seen = 0;
    let figures = |family| all_figures(family).into_iter().chain([long(family)]);
    for (f, area) in Family::ALL
        .into_iter()
        .flat_map(figures)
        .flat_map(|f| [(f.clone(), AREA), (f, SMALL)])
    {
        let plan = f.plan(area, colors);
        for make in makes().iter().chain(hands().map(|(hand, _)| &hand.make)) {
            for is in f.drawn(area, colors, Some(make)) {
                let was = plan.iter().find(|was| was.name == is.name);
                let before = was.and_then(taken_from_words);
                let Some((before, now)) = before.zip(taken_from_words(&is)) else {
                    continue;
                };
                let is_kept = before.iter().zip(&now).all(|(was, is)| *is <= was + 0.01);
                let what = format!("{} {} {}", make.name, what(&f), is.name);
                assert!(
                    is_kept,
                    "{what}: {before:.1?} taken in Plain, now {now:.1?}"
                );
                seen += 1;
            }
        }
    }
    assert!(seen > 10_000, "{seen}");
}

#[test]
fn a_card_is_one_body() {
    let (_, colors) = grounds().swap_remove(0);
    let mut seen = BTreeSet::new();
    for f in all_figures(Family::Cards) {
        let plan = f.plan(AREA, colors);
        for make in makes() {
            let styled = f.drawn(AREA, colors, Some(&make));
            for head in styled.iter().filter(|s| s.role == Role::Heading) {
                let is_its = |s: &&Spot| s.role == Role::Body && s.row == head.row;
                let body = styled.iter().find(is_its).unwrap();
                let (a, b) = (frame_of(&head.outline), frame_of(&body.outline));
                let is_beside = (a.y - b.y).abs() < 1.0;
                // From the end of the heading to the start of its text.
                let lap = if is_beside {
                    a.x + a.width - b.x
                } else {
                    a.y + a.height - b.y
                };
                // Else it is a path with sharp corners where the two touch.
                let is_round_all_over =
                    matches!(head.outline, Outline::Rounded { radius, .. } if radius > 0.0);
                let is_lapped = make.gap < 0.0;
                assert_eq!((lap > 0.01, is_round_all_over), (is_lapped, is_lapped));
                assert!((-0.01..=8.4).contains(&lap), "{lap}");
                seen.insert((is_beside, make.gap >= 0.0));
                for text in plan.iter().filter_map(|s| s.text.as_ref()) {
                    let t = taken(text);
                    let is_free = |f: Frame| {
                        let is_beside = t.x + t.width <= f.x || f.x + f.width <= t.x;
                        is_beside || t.y + t.height <= f.y || f.y + f.height <= t.y
                    };
                    assert!(is_free(a) || is_free(b), "{} {}", make.name, what(&f));
                }
            }
        }
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
}

#[test]
fn gradients_can_be_drawn() {
    let mut runs = 0;
    each(|what, _, _, styled| {
        let angles: BTreeSet<(String, i64)> = styled
            .iter()
            .filter_map(|s| Some((s, s.gradient.as_ref()?)))
            .map(|(s, g)| {
                (
                    format!("{:?} {:?}", s.role, s.state),
                    (g.angle * 100.0) as i64,
                )
            })
            .collect();
        for spot in styled {
            let Some(g) = &spot.gradient else { continue };
            runs += 1;
            let what = format!("{what}: {} {g:?}", spot.name);
            assert!(
                (1..=10).contains(&g.stops.len()) && (0.0..360.0).contains(&g.angle),
                "{what}"
            );
            assert!(
                g.stops
                    .iter()
                    .all(|s| (0.0..=1.0).contains(&s.transparency)),
                "{what}"
            );
            assert_eq!(g.stops[0].at, 0.0, "{what}");
            assert!(
                g.stops.len() == 1 || g.stops[g.stops.len() - 1].at == 1.0,
                "{what}"
            );
            // Of two stops closer than that PowerPoint for Mac drops the second one.
            let is_apart = g
                .stops
                .windows(2)
                .all(|p| p[1].at - p[0].at >= 0.004 - 1e-9);
            assert!(is_apart, "{what}");
            assert!(spot.fill.is_some(), "{what}");
        }
        if what.starts_with("Soft Light") {
            let kinds: BTreeSet<&String> = angles.iter().map(|(kind, _)| kind).collect();
            assert_eq!(kinds.len(), angles.len(), "{what}: {angles:?}");
        }
    });
    assert!(runs > 1000, "{runs}");
}

#[test]
fn our_styles_need_no_way_out() {
    for (n, (name, colors)) in grounds().into_iter().enumerate() {
        let is_ours = n < Look::ALL.len();
        for (id, make) in Make::ours() {
            let mut misses = BTreeSet::new();
            for family in Family::ALL {
                let figures = if is_ours {
                    all_figures(family)
                } else {
                    vec![family.start()]
                };
                for f in figures {
                    let plan = f.plan(AREA, colors);
                    for role in make.dress(plan, colors, f.family == Family::Meters).1 {
                        misses.insert(format!("{role:?} in {}", what(&f)));
                    }
                }
            }
            if is_ours {
                assert!(
                    misses.is_empty(),
                    "{id} {name}: {} {misses:#?}",
                    misses.len()
                );
            } else {
                println!("{id} {name}, back to Plain: {misses:?}");
            }
        }
    }
}

/// In the three themes of the approved picture.
#[test]
fn glass_is_seen_at_first_glance() {
    let (_, glass) = &Make::ours()[1];
    for look in [Look::HOUSE, Look::SLATE, Look::from_id("garnet")] {
        let style = look.style();
        let ground = style.ground;
        let drawn = |f: Figure| f.drawn(AREA, Colors { style, ground }, Some(glass));
        for petal in drawn(Family::Hub.start())
            .iter()
            .filter(|s| s.role == Role::Part)
        {
            let run = seen(petal, ground);
            let falls = (lightness(run[0]) - lightness(run[run.len() - 1])).abs();
            assert!(
                falls >= 5.0,
                "{}: {} falls by {falls:.1}",
                style.name,
                petal.name
            );
        }
        let stream = drawn(Family::Streams.start());
        let arrow = stream.iter().position(|s| s.name == "Result").unwrap();
        let from = frame_of(&stream[arrow].outline).x;
        for (i, flow) in stream
            .iter()
            .enumerate()
            .filter(|(_, s)| s.role == Role::Flow)
        {
            let f = frame_of(&flow.outline);
            assert!(
                i > arrow && f.x + f.width >= from + 6.0,
                "{} at {f:?}",
                flow.name
            );
        }
    }
}

#[test]
fn our_hands_need_no_way_out() {
    for (hand, colors) in hands() {
        let mut misses = BTreeSet::new();
        for f in Family::ALL.into_iter().flat_map(all_figures) {
            for role in hand.dress(f.plan(AREA, colors), colors, f.family).1 {
                misses.insert(format!("{role:?} in {}", what(&f)));
            }
        }
        let (name, n) = (&hand.make.name, misses.len());
        assert!(misses.is_empty(), "{name}: {n} {misses:#?}");
    }
}

/// The hands name colors of their theme, and those were chosen for its own ground.
#[test]
fn a_hand_reads_and_is_seen_on_a_dark_slide() {
    let mut faint = BTreeSet::new();
    for look in Look::ALL {
        for ground in [0x000000, 0x12263F, 0x3A0A1B] {
            let style = look.style_on(ground);
            for f in Family::ALL.map(|family| family.start()) {
                let drawing = f.by_hand(AREA, Colors { style, ground }, Hand::of(look.id()));
                let what = format!("{} {} on {ground:06X}", look.id(), f.family.name());
                for (n, spot) in drawing.iter().enumerate() {
                    let is_step = f.family == Family::Meters && spot.role == Role::Part;
                    let is_road = f.family == Family::Route && spot.name.ends_with(" light");
                    // Slate was chosen as it is.
                    let is_own = style == look.style();
                    if !is_own && (is_step && spot.state != State::Empty || is_road) {
                        for color in seen(spot, ground) {
                            if contrast_ratio(color, ground) < 1.9 {
                                faint.insert(format!("{what}: {} {color:06X}", spot.name));
                            }
                        }
                    }
                    let Some(text) = &spot.text else { continue };
                    let at = middle(text.room);
                    let behind = drawing[..=n].iter().rfind(|s| {
                        is_closed(s) && s.role != Role::Icon && is_in(&polygon(&s.outline), at)
                    });
                    let behind = behind.map_or(ground, |s| seen_at(s, at, ground));
                    for p in &text.paragraphs {
                        if contrast_ratio(p.rgb, behind) < 4.4 {
                            faint.insert(format!(
                                "{what}: {} {:06X} on {behind:06X}",
                                spot.name, p.rgb
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(faint.is_empty(), "{faint:#?}");
}

/// All figures and the long ones, in every hand and in two sizes, with the plan.
fn by_hand(families: &[Family], mut see: impl FnMut(&str, &Hand, &[Spot], Vec<Spot>)) {
    for (hand, colors) in hands() {
        for &family in families {
            for f in all_figures(family).into_iter().chain([long(family)]) {
                for area in [AREA, SMALL] {
                    let what = format!("{} {}", hand.make.name, what(&f));
                    let styled = joined(f.by_hand(area, colors, hand));
                    see(&what, hand, &f.plan(area, colors), styled);
                }
            }
        }
    }
}

/// Whether a heading has light only at one end: no other has bands with hard edges.
fn has_free_end(spot: &Spot) -> bool {
    let is_hard = |g: &Gradient| g.stops.windows(2).any(|w| w[1].at - w[0].at < 0.005);
    spot.role == Role::Heading && spot.gradient.as_ref().is_some_and(is_hard)
}

#[test]
fn a_free_end_stays_free() {
    let mut seen = BTreeSet::new();
    by_hand(&Family::ALL, |what, hand, plan, styled| {
        let boxes: Vec<[Point; 4]> = plan.iter().filter_map(word_box).collect();
        for head in styled.iter().filter(|s| has_free_end(s)) {
            let still = head.gradient.as_ref().unwrap().stops[0].rgb;
            let edge = polygon(&head.outline);
            for [a, b, c, d] in &boxes {
                // A little more than the words themselves.
                for (x, y) in [
                    (a.0 - 4.0, a.1),
                    (b.0 + 4.0, b.1),
                    (c.0 + 4.0, c.1),
                    (d.0 - 4.0, d.1),
                ] {
                    if is_in(&edge, (x, y)) {
                        let there = seen_at(head, (x, y), 0);
                        assert_eq!(there, still, "{what}: {} at {x:.0}, {y:.0}", head.name);
                    }
                }
            }
            seen.insert((hand.make.name.clone(), what.contains("Ribbons")));
        }
    });
    // Garnet, Deep Blue and Crimson, on cards and on ribbons.
    assert_eq!(seen.len(), 6, "{seen:?}");
}

#[test]
fn one_short_heading_and_none_has_it() {
    let (hand, colors) = (Hand::of("garnet"), hands().nth(2).unwrap().1);
    for family in [Family::Cards, Family::Ribbons] {
        let mut f = family.start();
        let ends = |f: &Figure| {
            let styled = f.by_hand(AREA, colors, hand);
            styled.iter().filter(|s| has_free_end(s)).count()
        };
        assert_eq!(ends(&f), f.rows.len(), "{family:?}");
        f.rows[1].cells[0] =
            "A name that takes all the room there is in the heading of its part".into();
        assert_eq!(ends(&f), 0, "{family:?}");
    }
}

#[test]
fn marks_stand_beside_words() {
    let mut seen = BTreeSet::new();
    by_hand(&Family::ALL, |what, hand, plan, styled| {
        let names: BTreeSet<&String> = styled.iter().map(|s| &s.name).collect();
        assert_eq!(
            names.len(),
            styled.len(),
            "{what}: two shapes have one name"
        );
        let boxes: Vec<[Point; 4]> = plan.iter().filter_map(word_box).collect();
        let is_added = |s: &Spot| plan.iter().all(|p| p.name != s.name);
        for (i, mark) in styled.iter().enumerate().filter(|(_, s)| is_added(s)) {
            let carrier = styled[..i].iter().rfind(|s| !is_added(s)).unwrap();
            let is_its = mark
                .name
                .starts_with(carrier.name.split(" step").next().unwrap());
            assert!(
                is_its && mark.row == carrier.row,
                "{what}: {} on {}",
                mark.name,
                carrier.name
            );
            let is_quiet = |s: &&Spot| s.row == mark.row && s.state == State::Back;
            assert!(
                mark.row.is_none() || !plan.iter().any(|s| is_quiet(&s)),
                "{what}: {}",
                mark.name
            );
            for at in polygon(&mark.outline) {
                assert!(
                    !boxes.iter().any(|b| is_in(b, at)),
                    "{what}: {} at {at:.0?}",
                    mark.name
                );
            }
            let stops = mark.gradient.iter().flat_map(|g| &g.stops);
            assert!(stops.clone().count() <= 10 && mark.text.is_none(), "{what}");
            let family = what
                .split(' ')
                .find(|w| Family::ALL.iter().any(|f| format!("{f:?}") == *w));
            seen.insert((hand.make.name.clone(), family.unwrap().to_string()));
        }
    });
    let of = |name: &str| {
        seen.iter()
            .filter(|(n, _)| n == name)
            .map(|(_, f)| f.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of("Rising Dots"),
        ["Cards", "Hub", "Loop", "Meters", "Ribbons", "Route", "Streams", "Wheel"]
    );
    assert_eq!(of("Woven Light"), ["Cards", "Ribbons", "Route", "Streams"]);
    assert_eq!(of("Growth Rings"), ["Cards", "Ribbons", "Route"]);
    for name in ["Rooms of Light", "Columns of Light", "Pleats"] {
        assert_eq!(of(name), ["Route"], "{name}");
    }
}

#[test]
fn a_theme_of_the_user_gets_soft_light() {
    let (_, soft_light) = &Make::ours()[0];
    let (_, colors) = grounds().swap_remove(6);
    for id in ["", "plain", "yellow_1234abcd"] {
        for f in Family::ALL.map(Family::start) {
            let drawn = f.drawn(AREA, colors, Some(soft_light));
            assert_eq!(f.by_hand(AREA, colors, Hand::of(id)), drawn, "{id}");
        }
    }
    for look in Look::ALL {
        assert_ne!(Hand::of(look.id()).make, *soft_light, "{}", look.id());
    }
}

#[test]
fn a_file_from_outside_has_no_marks() {
    let file = |extra: &str| {
        format!(r#"{{"name":"Mine","help":"","corner":0,"gap":0,"roles":{{}}{extra}}}"#)
    };
    assert!(Make::read(&file("")).is_ok());
    for word in [
        "make", "end", "steps", "lead", "heart", "sign", "number", "second",
    ] {
        let said = Make::read(&file(&format!(r#","{word}":{{}}"#))).unwrap_err();
        let expected = format!("“{word}” is not a word for diagram styles.");
        assert!(said.contains(&expected), "{said}");
    }
    // Ours keep the limits for all others.
    for (hand, _) in hands() {
        let json = serde_json::to_string(&hand.make).unwrap();
        assert_eq!(Make::read(&json).as_ref(), Ok(&hand.make));
    }
}

#[test]
fn a_slide_stays_light() {
    let mut most = (0, String::new());
    let mut pictured = Family::Jigsaw.start();
    pictured.choices.insert("icons".into(), 1);
    let icons = pictured.icons().unwrap();
    let row = pictured.rows[0].clone();
    let with_icon = |icon: &IconPicture| Row {
        icon: Some(icon.id.into()),
        ..row.clone()
    };
    pictured.rows = icons.iter().take(16).map(with_icon).collect();
    for (hand, colors) in hands() {
        for f in Family::ALL
            .into_iter()
            .flat_map(all_figures)
            .chain([pictured.clone()])
        {
            let points = |s: &Spot| match &s.outline {
                Outline::Path { steps, .. } => steps.len(),
                Outline::Rounded { .. } | Outline::Oval(_) if s.fill.is_some() => 4,
                _ => 0,
            };
            let n: usize = f.by_hand(AREA, colors, hand).iter().map(points).sum();
            most = most.max((n, format!("{} {}", hand.make.name, what(&f))));
        }
    }
    println!("{most:?}");
    assert!(most.0 <= 1500, "{most:?}");
}

#[test]
fn a_hand_draws_as_its_theme() {
    let drawn = |look: Look, f: &Figure| {
        let style = look.style();
        let ground = style.ground;
        f.by_hand(AREA, Colors { style, ground }, Hand::of(look.id()))
    };
    let named =
        |spots: &[Spot], name: &str| spots.iter().find(|s| s.name == name).cloned().unwrap();
    let ink = |spot: &Spot| spot.text.as_ref().unwrap().paragraphs[0].rgb;

    let cards = drawn(Look::SLATE, &Family::Cards.start());
    assert_eq!(
        ink(&named(&cards, "Part 1 number")),
        Look::SLATE.style().pattern_colors[0]
    );

    // The one lime heart, with dark words on it.
    let forest = Look::from_id("forest");
    let hub = named(&drawn(forest, &Family::Hub.start()), "Middle");
    assert!(
        lightness(hub.fill.unwrap()) > 80.0 && lightness(ink(&hub)) < 20.0,
        "{hub:?}"
    );

    // A step that warns keeps the color of its warning.
    let mut meters = Family::Meters.start();
    meters.choices.insert("colors".into(), 1);
    let warned = drawn(forest, &meters);
    let colors = Colors {
        style: forest.style(),
        ground: forest.style().ground,
    };
    for (was, is) in meters.plan(AREA, colors).iter().zip(&warned) {
        if was.state == State::Usual && was.role == Role::Part {
            assert_eq!(
                (was.fill, None),
                (is.fill, is.gradient.clone()),
                "{}",
                is.name
            );
        }
    }

    // Beside a highlighted part a middle is quiet.
    let mut wheel = Family::Wheel.start();
    let calm = drawn(forest, &wheel);
    wheel.choices.insert("highlight".into(), 1);
    let beside = drawn(forest, &wheel);
    assert_ne!(
        named(&calm, "Middle").gradient,
        named(&beside, "Middle").gradient
    );

    // And the ways in and out of a loop are no louder than the parts that are set back.
    let house = Look::HOUSE.style();
    let mut turns = Family::Loop.start();
    turns.choices.insert("highlight".into(), 1);
    let beside = drawn(Look::HOUSE, &turns);
    let loudest = |role: Role, state: State| {
        let its = beside.iter().filter(|s| s.role == role && s.state == state);
        its.map(|s| apart(in_the_middle(s, house.ground), house.ground))
            .fold(0.0, f64::max)
    };
    let (ways, back) = (
        loudest(Role::Flow, State::Usual),
        loudest(Role::Part, State::Back),
    );
    assert!(0.0 < ways && ways < back + 5.0, "{ways} beside {back}");

    // The light of a meter goes from step to step, also around a ring.
    for form in 0..2 {
        let mut f = Family::Meters.start();
        f.choices.insert("form".into(), form);
        let spots = drawn(Look::SLATE, &f);
        let steps = spots.iter().filter(|s| {
            s.role == Role::Part && s.state == State::Usual && s.name.starts_with("Part 1 ")
        });
        let light: Vec<f64> = steps.map(|s| lightness(s.fill.unwrap())).collect();
        assert!(light[light.len() - 1] > light[0] + 5.0);
        assert!(
            light.windows(2).all(|w| w[0] <= w[1] + 0.5),
            "{form}: {light:?}"
        );
    }

    // What is white between two pieces is the gap of the hand and no more.
    let blue = Look::from_id("deep_blue");
    let pieces = drawn(blue, &Family::Jigsaw.start());
    let [left, right] = ["Part 1", "Part 2"].map(|name| named(&pieces, name));
    let edge = |s: &Spot| s.line.map_or(0.0, |line| line.weight_pt / 2.0);
    let corner = |s: &Spot, first: bool| {
        let top = frame_of(&s.outline).y + 10.0;
        let xs = polygon(&s.outline)
            .into_iter()
            .filter(|p| p.1 < top)
            .map(|p| p.0);
        xs.fold(
            if first { f64::MAX } else { f64::MIN },
            if first { f64::min } else { f64::max },
        )
    };
    let white = corner(&right, true) - corner(&left, false) + edge(&left) + edge(&right);
    assert!((white - 2.0).abs() < 0.2, "{white}");
}
