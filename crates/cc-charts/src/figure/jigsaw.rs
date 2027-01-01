//! The jigsaw: pieces in a grid that fit each other with round knobs. What the cogs share with it is here too: what
//! stands inside a part, and the part that is pulled out.

use super::common::{deep, icon_color, mark_part, one_part, paragraphs, pick, pictured, Paint};
use super::draw::{height_of, hues, label, longest_word, on, wrap};
use super::icons::{self, icon};
use super::{
    Choice, Colors, Control, Family, Figure, Frame, Kind, Line, Outline, Paragraph, Point, Role,
    Row, Side, Spot, Stand, State, Text, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;

pub(super) static JIGSAW: Kind = Kind {
    name: "Jigsaw",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "piece",
    levels: 0,
    parts: (2, 16),
    words: &[],
    start,
    choices,
    plan,
    hooks: USUAL,
};

pub(super) const INSIDE: i32 = 0;
pub(super) const BESIDE: i32 = 1;
pub(super) const BOTH: i32 = 2;

/// A figure as it comes from the menu, from names and texts of our own.
pub(super) fn started(family: Family, rows: &[(&str, &str)]) -> Figure {
    let rows = rows.iter().map(|&(name, text)| Row {
        cells: vec![name.into(), text.into()],
        ..Row::default()
    });
    Figure {
        family,
        rows: rows.collect(),
        choices: Default::default(),
        words: Default::default(),
    }
}

fn start() -> Figure {
    started(
        Family::Jigsaw,
        &[
            ("Strategy", "Where we play and how we win"),
            ("People", "The right skills in every team"),
            ("Processes", "One way of working across sites"),
            ("Data", "A single source for every number"),
            ("Technology", "Tools that talk to each other"),
            ("Governance", "Clear owners and fast decisions"),
        ],
    )
}

/// The part that stands out, by its place among the parts.
pub(super) fn pulled(f: &Figure) -> Option<usize> {
    usize::try_from(f.choice("pulled", 0) - 1)
        .ok()
        .filter(|&i| i < f.rows.len())
}

/// What both families offer behind their own choice.
pub(super) fn shared_choices(f: &Figure, colors: Colors, usual_texts: i32) -> Vec<Choice> {
    let icons = f.choice("icons", 0);
    let mut out = vec![
        pick(
            "texts",
            "Texts",
            &["Inside", "Beside", "Both"],
            f.choice("texts", usual_texts),
        ),
        pick("icons", "Icons", &["Off", "On"], icons),
    ];
    if icons == 1 {
        out.push(icon_color(f, colors));
    }
    out.push(one_part(f, "pulled", "Pulled out"));
    out
}

fn choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let mut out = vec![Choice {
        id: "columns",
        label: "Columns".into(),
        control: Control::Slide {
            least: 1,
            most: 6,
            step: 1,
            unit: "",
            value: f.choice("columns", usual_columns(f.parts().len())),
        },
    }];
    out.extend(shared_choices(f, colors, INSIDE));
    out
}

/// The grid that gives the largest pieces on a wide slide, wider than high, with few places left empty.
fn usual_columns(n: usize) -> i32 {
    let score = |columns: usize| {
        let rows = n.div_ceil(columns);
        let (width, height) = cell(872.0, 390.0, columns as f64, rows as f64);
        let empty = (rows * columns - n) as f64 / columns as f64;
        width * height * (1.0 - 0.7 * empty)
    };
    (1..=n.min(6))
        .filter(|&c| c >= n.div_ceil(c))
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))
        .unwrap_or(6) as i32
}

/// The size of one piece: never much wider than high or the other way, never larger than it needs to be.
fn cell(width: f64, height: f64, columns: f64, rows: f64) -> (f64, f64) {
    let high = (height / rows).min(170.0);
    let wide = (width / columns).min(high * 1.6);
    (wide, high.min(wide / 1.1))
}

/// The colors of the parts: one hue.
pub(super) struct Tones {
    pub part: u32,
    pub pulled: u32,
    /// Where the pulled part was.
    pub hole: u32,
    pub ink: u32,
    pub deep: u32,
}

pub(super) fn tones(colors: Colors) -> Tones {
    let ground = colors.ground;
    let paint = Paint::new(colors);
    let hues = hues(colors.style, ground);
    let deep = paint.deep(hues[0]);
    Tones {
        part: paint.tint(hues[0]),
        // The second color of the theme, so that the part that stands out is seen at once.
        pulled: paint.deep(*hues.get(1).unwrap_or(&hues[0])),
        hole: mix(deep, ground, 82),
        ink: paint.ink,
        deep: readable_on(deep, ground),
    }
}

/// Where something upright may stand inside a part.
#[derive(Clone, Copy)]
pub(super) enum Space {
    Box(Frame),
    Round(Point, f64),
}

impl Space {
    fn middle(self) -> Point {
        match self {
            Space::Box(f) => (f.x + f.width / 2.0, f.y + f.height / 2.0),
            Space::Round(middle, _) => middle,
        }
    }

    fn across(self) -> f64 {
        match self {
            Space::Box(f) => f.width.min(f.height),
            Space::Round(_, radius) => 2.0 * radius,
        }
    }

    /// The widest room in the middle, at least `least` wide and as high as `high` says for its width.
    fn fit(self, least: f64, high: impl Fn(f64) -> f64) -> Option<Frame> {
        let (x, y) = self.middle();
        let around = |width: f64, height: f64| Frame {
            x: x - width / 2.0,
            y: y - height / 2.0,
            width,
            height,
        };
        match self {
            Space::Box(f) => {
                let height = high(f.width);
                (f.width >= least && height <= f.height)
                    .then(|| around(f.width, (height + 2.0).min(f.height)))
            }
            Space::Round(_, radius) => (0..)
                .map(|step| 2.0 * radius - 4.0 * f64::from(step))
                .take_while(|&width| width >= least)
                .find_map(|width| {
                    let height = high(width);
                    ((width / 2.0).hypot(height / 2.0) <= radius)
                        .then(|| around(width, height + 1.0))
                }),
        }
    }
}

/// Between an icon and the name under it.
const BELOW_ICON: f64 = 2.0;

/// What stands in one part: an icon, a text, or both.
#[derive(Default)]
struct Inside {
    /// Its middle and half its size.
    icon: Option<(Point, f64)>,
    text: Option<(Vec<Paragraph>, Frame)>,
}

pub(super) struct Filled {
    pub spots: Vec<Spot>,
    /// Whether the names stand in the parts, and their texts too.
    pub has_names: bool,
    pub has_texts: bool,
    pub pictured: Vec<Option<usize>>,
}

/// What stands in the parts: what stands in one stands in all, in one size and one way. Names, or else numbers; with
/// icons the icon over the name, or else the icon alone.
pub(super) fn fill_parts(
    f: &Figure,
    colors: Colors,
    spaces: &[Space],
    fills: &[u32],
    texts: i32,
) -> Filled {
    let parts = f.parts();
    let n = parts.len();
    let inside = |i: usize, size: f64, with_text: bool, as_number: bool| -> Vec<Paragraph> {
        let rgb = on(fills[i]);
        let mut out = if as_number {
            Vec::new()
        } else {
            paragraphs(f, parts[i], 0, size, rgb)
        };
        if out.is_empty() {
            out.push(Paragraph {
                text: (i + 1).to_string(),
                size_pt: size,
                rgb,
                is_strong: true,
                source: None,
            });
        }
        if with_text && !as_number {
            out.extend(paragraphs(f, parts[i], 1, (size - 1.0).max(9.0), rgb));
        }
        out
    };
    let pictured = pictured(f, &parts);
    let has_pictures = pictured.iter().any(Option::is_some);
    let text_only = |i: usize, size: f64, with_text: bool, as_number: bool| -> Option<Inside> {
        let p = inside(i, size, with_text, as_number);
        let room = spaces[i].fit(longest_word(&p) + 1.0, |width| height_of(&p, width))?;
        // A tall column of words reads worse than a text beside.
        let lines: usize = p
            .iter()
            .map(|p| wrap(&p.text, p.size_pt, p.is_strong, room.width).len())
            .sum();
        (!with_text || lines <= 5).then_some(Inside {
            icon: None,
            text: Some((p, room)),
        })
    };
    let every =
        |one: &dyn Fn(usize) -> Option<Inside>| (0..n).map(one).collect::<Option<Vec<Inside>>>();
    let across = spaces.iter().map(|s| s.across()).fold(f64::MAX, f64::min);
    // From the largest icon that suits the parts down to `least`.
    let icon_sizes = |share: f64, least: f64| {
        let best = (across * share).clamp(16.0, 40.0);
        (0..)
            .map(move |step| best - 3.0 * f64::from(step))
            .take_while(move |&s| s > least)
            .chain([least])
    };
    let named = |with_text: bool| -> Option<Vec<Inside>> {
        let names = [14.0, 13.0, 12.0, 11.0, 10.0];
        if !has_pictures {
            return names
                .into_iter()
                .find_map(|size| every(&|i| text_only(i, size, with_text, false)));
        }
        icon_sizes(0.36, 16.0).find_map(|picture| {
            names.into_iter().chain([9.0]).find_map(|size| {
                every(&|i| {
                    if pictured[i].is_none() {
                        return text_only(i, size, with_text, false);
                    }
                    let p = inside(i, size, with_text, false);
                    let high = |width: f64| {
                        let name = wrap(&p[0].text, p[0].size_pt, p[0].is_strong, width).len();
                        if name > 2 {
                            f64::INFINITY
                        } else {
                            picture + BELOW_ICON + height_of(&p, width)
                        }
                    };
                    let room = spaces[i].fit(picture.max(longest_word(&p) + 1.0), high)?;
                    let below = picture + BELOW_ICON;
                    let text = Frame {
                        y: room.y + below,
                        height: room.height - below,
                        ..room
                    };
                    Some(Inside {
                        icon: Some((
                            (room.x + room.width / 2.0, room.y + picture / 2.0),
                            picture / 2.0,
                        )),
                        text: Some((p, text)),
                    })
                })
            })
        })
    };
    // Else the icon alone, or the number.
    let bare = || -> Option<Vec<Inside>> {
        let alone = |picture: f64| {
            every(&|i| match pictured[i] {
                Some(_) => spaces[i].fit(picture, |_| picture).map(|_| Inside {
                    icon: Some((spaces[i].middle(), picture / 2.0)),
                    text: None,
                }),
                None => text_only(i, 10.0, false, true),
            })
        };
        let numbers = [14.0, 13.0, 12.0, 11.0, 10.0, 9.0];
        icon_sizes(0.6, 8.0)
            .filter(|_| has_pictures)
            .find_map(alone)
            .or_else(|| {
                numbers
                    .into_iter()
                    .find_map(|size| every(&|i| text_only(i, size, false, true)))
            })
    };
    let with_texts = (texts == INSIDE).then(|| named(true)).flatten();
    let has_texts = with_texts.is_some();
    let names = with_texts.or_else(|| (texts != BESIDE).then(|| named(false)).flatten());
    let has_names = names.is_some();
    // Parts too small for anything still have their number.
    let what = names.or_else(bare).unwrap_or_else(|| {
        (0..n)
            .map(|i| {
                let (x, y) = spaces[i].middle();
                let room = Frame {
                    x: x - 10.0,
                    y: y - 6.0,
                    width: 20.0,
                    height: 12.0,
                };
                Inside {
                    icon: None,
                    text: Some((inside(i, 9.0, false, true), room)),
                }
            })
            .collect()
    });
    let (mut icons_at, mut labels) = (Vec::new(), Vec::new());
    for (i, what) in what.into_iter().enumerate() {
        if let (Some(which), Some((at, half))) = (pictured[i], what.icon) {
            let rgb = icons::color(f.choice("icon_color", 0), colors.style, fills[i]);
            let name = format!("Part {} icon", i + 1);
            icons_at.push(icon(which, name, Some(parts[i]), at, half, rgb));
        }
        if let Some((p, room)) = what.text {
            let name = format!("Part {} name", i + 1);
            labels.push(label(name, Some(parts[i]), room, Side::Middle, 0.0, p));
        }
    }
    icons_at.extend(labels);
    Filled {
        spots: icons_at,
        has_names,
        has_texts,
        pictured,
    }
}

/// How deep a knob is, against the shorter side of a piece.
const KNOB: f64 = 0.2;

/// One side of a piece, from where the path is to `to`. `way` 1 has a knob, -1 the hole for one, 0 is straight.
/// The outline runs clockwise, and the knob is the same seen from both ends, so neighbors fit exactly.
fn side(steps: &mut Vec<[Point; 3]>, from: Point, to: Point, depth: f64, way: f64) {
    if way != 0.0 {
        let long = (to.0 - from.0).hypot(to.1 - from.1);
        let along = ((to.0 - from.0) / long, (to.1 - from.1) / long);
        let at = |u: f64, v: f64| {
            let (u, v) = (long / 2.0 + u * depth, v * depth * way);
            (
                from.0 + along.0 * u + along.1 * v,
                from.1 + along.1 * u - along.0 * v,
            )
        };
        // The neck and the round head, then the same mirrored.
        steps.push([at(-0.5, 0.0); 3]);
        steps.push([at(-0.15, 0.0), at(-0.18, 0.17), at(-0.3, 0.32)]);
        steps.push([at(-0.44, 0.44), at(-0.55, 0.53), at(-0.55, 0.66)]);
        steps.push([at(-0.55, 0.86), at(-0.3, 1.0), at(0.0, 1.0)]);
        steps.push([at(0.3, 1.0), at(0.55, 0.86), at(0.55, 0.66)]);
        steps.push([at(0.55, 0.53), at(0.44, 0.44), at(0.3, 0.32)]);
        steps.push([at(0.18, 0.17), at(0.15, 0.0), at(0.5, 0.0)]);
    }
    steps.push([to; 3]);
}

/// The outline of the piece in row `r` and column `c`.
fn piece(at: Frame, r: usize, c: usize, columns: usize, n: usize, depth: f64) -> Vec<[Point; 3]> {
    // Across every other side the knobs point the other way, so that all pieces look alike.
    let right = if (r + c) % 2 == 0 { 1.0 } else { -1.0 };
    let below = if (r + c) % 2 == 1 { 1.0 } else { -1.0 };
    let has = |yes: bool, way: f64| if yes { way } else { 0.0 };
    let ways = [
        has(r > 0, if (r + c) % 2 == 0 { -1.0 } else { 1.0 }),
        has(c + 1 < columns && r * columns + c + 1 < n, right),
        has((r + 1) * columns + c < n, below),
        has(c > 0, if (r + c) % 2 == 1 { -1.0 } else { 1.0 }),
    ];
    let (x, y, x1, y1) = (at.x, at.y, at.x + at.width, at.y + at.height);
    let corners = [(x, y), (x1, y), (x1, y1), (x, y1)];
    let mut steps = vec![[corners[0]; 3]];
    for (k, way) in ways.into_iter().enumerate() {
        side(&mut steps, corners[k], corners[(k + 1) % 4], depth, way);
    }
    steps
}

/// The room that pulling a part out takes, in pieces to each side (left, top, right, bottom), and how far it goes.
fn pull(r: usize, c: usize, columns: usize, rows: usize) -> ([f64; 4], [f64; 2]) {
    let (left, right) = (c == 0, c + 1 == columns);
    let (top, bottom) = (r == 0, r + 1 == rows);
    let way = |first: bool, last: bool| match (first, last) {
        (true, _) => -1.0,
        (_, true) => 1.0,
        _ => 0.0,
    };
    let (x, y): (f64, f64) = (way(left, right), way(top, bottom));
    let corner = x != 0.0 && y != 0.0;
    // Only a corner comes out on the slant. Another piece on the edge has to clear the knobs beside it.
    let (x, y) = match (corner, y != 0.0) {
        (true, _) => (x, y),
        (false, true) => (0.0, y),
        (false, false) => (x, 0.0),
    };
    let much = if corner { 0.4 } else { 0.7 };
    let mut room = [0.0; 4];
    if x == 0.0 && y == 0.0 {
        // From the inside it goes out past the end of its row.
        room[2] = 1.5;
    } else {
        if x != 0.0 {
            room[if x < 0.0 { 0 } else { 2 }] = much;
        }
        if y != 0.0 {
            room[if y < 0.0 { 1 } else { 3 }] = much;
        }
    }
    (room, [x, y])
}

struct Grid {
    columns: usize,
    wide: f64,
    high: f64,
    depth: f64,
    /// The top left corner of the first piece.
    origin: Point,
    /// How far the pulled piece stands from its place.
    shift: Point,
    /// Around all pieces.
    frame: Frame,
}

fn grid(f: &Figure, area: Frame) -> Grid {
    let n = f.parts().len().max(1);
    let columns = (f.choice("columns", usual_columns(n)).clamp(1, 6) as usize).min(n);
    let rows = n.div_ceil(columns);
    let out = pulled(f).map(|i| (i / columns, i % columns));
    let (room, way) = out.map_or(([0.0; 4], [0.0; 2]), |(r, c)| pull(r, c, columns, rows));
    let (wide, high) = cell(
        area.width,
        area.height,
        columns as f64 + room[0] + room[2],
        rows as f64 + room[1] + room[3],
    );
    let depth = (KNOB * wide.min(high)).min(30.0);
    let size = (
        wide * (columns as f64 + room[0] + room[2]),
        high * (rows as f64 + room[1] + room[3]),
    );
    let frame = Frame {
        x: area.x + (area.width - size.0) / 2.0,
        y: area.y + (area.height - size.1) / 2.0,
        width: size.0,
        height: size.1,
    };
    let shift = match out {
        None => (0.0, 0.0),
        Some((_, c)) if way == [0.0; 2] => ((columns - c) as f64 * wide + depth + 4.0, 0.0),
        Some(_) if way[0] != 0.0 && way[1] != 0.0 => {
            let far = (depth * 1.4 + 3.0).min(high * 0.4).min(wide * 0.4);
            (way[0] * far, way[1] * far)
        }
        Some(_) => (
            way[0] * (wide / 2.0 + depth * 0.6 + 3.0),
            way[1] * (high / 2.0 + depth * 0.6 + 3.0),
        ),
    };
    Grid {
        columns,
        wide,
        high,
        depth,
        origin: (frame.x + room[0] * wide, frame.y + room[1] * high),
        shift,
        frame,
    }
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let texts = f.choice("texts", INSIDE);
    let any_text = f.parts().iter().any(|&row| !f.cell(row, 1).is_empty());
    let has_list = texts == BESIDE || (texts == BOTH && any_text);
    let (spots, is_short) = draw(f, area, colors, texts, has_list);
    // Something did not fit inside: the pieces make room for a list.
    if is_short && !has_list {
        draw(f, area, colors, texts, true).0
    } else {
        spots
    }
}

/// True when something has to go to the list.
fn draw(f: &Figure, area: Frame, colors: Colors, texts: i32, has_list: bool) -> (Vec<Spot>, bool) {
    let parts = f.parts();
    let n = parts.len();
    let tones = tones(colors);
    let gap = 24.0;
    let list_width = (area.width * 0.3).clamp(170.0, 260.0);
    let board = Frame {
        width: area.width - if has_list { list_width + gap } else { 0.0 },
        ..area
    };
    let mut g = grid(f, board);
    if has_list {
        // The puzzle and its list stand together in the middle.
        let left = (board.width - g.frame.width) / 2.0;
        let spare = (area.width - g.frame.width - gap - list_width).max(0.0) / 2.0;
        g.origin.0 += spare - left;
        g.frame.x += spare - left;
    }
    let out = pulled(f);
    let edge = Some(Line {
        rgb: colors.ground,
        weight_pt: 2.0,
        is_dashed: false,
        ends: Default::default(),
        clear: 0.0,
    });
    let (mut pieces, mut spaces, mut fills) = (Vec::new(), Vec::new(), Vec::new());
    let mut hole = None;
    for (i, &row) in parts.iter().enumerate() {
        let (r, c) = (i / g.columns, i % g.columns);
        let mut at = Frame {
            x: g.origin.0 + c as f64 * g.wide,
            y: g.origin.1 + r as f64 * g.high,
            width: g.wide,
            height: g.high,
        };
        let shape = |at| Outline::Path {
            steps: piece(at, r, c, g.columns, n, g.depth),
            is_closed: true,
        };
        let is_out = out == Some(i);
        if is_out {
            hole = Some(Spot {
                name: "Hole".into(),
                row: Some(row),
                role: Role::Part,
                own: deep(colors),
                state: State::Empty,
                outline: shape(at),
                fill: Some(tones.hole),
                line: edge,
                turn: 0.0,
                joint: Some(0.0),
                gradient: None,
                text: None,
            });
            at.x += g.shift.0;
            at.y += g.shift.1;
        }
        let fill = if is_out { tones.pulled } else { tones.part };
        pieces.push(Spot {
            name: format!("Part {}", i + 1),
            row: Some(row),
            role: Role::Part,
            own: if is_out { fill } else { deep(colors) },
            state: State::Usual,
            outline: shape(at),
            fill: Some(fill),
            line: edge,
            turn: 0.0,
            joint: Some(0.0),
            gradient: None,
            text: None,
        });
        fills.push(fill);
        // Text stays clear of the knobs and their holes; a very small piece gives all it has.
        let inset = (g.depth + 2.0).min(g.high / 4.0);
        spaces.push(Space::Box(Frame {
            x: at.x + inset,
            y: at.y + inset,
            width: at.width - 2.0 * inset,
            height: at.height - 2.0 * inset,
        }));
    }
    let filled = fill_parts(f, colors, &spaces, &fills, texts);
    // The hole lies behind the piece that left it.
    let mut spots: Vec<Spot> = hole.into_iter().chain(pieces).collect();
    let is_listed = |i: usize| {
        let (name, text) = (
            !f.cell(parts[i], 0).is_empty(),
            !f.cell(parts[i], 1).is_empty(),
        );
        if filled.has_names {
            text && !filled.has_texts
        } else {
            name || text
        }
    };
    let listed: Vec<usize> = (0..n).filter(|&i| is_listed(i)).collect();
    spots.extend(filled.spots);
    let chosen = out.map(|i| parts[i]);
    if !has_list {
        mark_part(f, &mut spots, chosen);
        return (spots, !listed.is_empty());
    }
    let x = g.frame.x + g.frame.width + gap;
    let room = Frame {
        x,
        y: area.y,
        width: (area.x + area.width - x).min(list_width),
        height: area.height,
    };
    // Without names in the pieces, a chip with the number or the icon says which is which.
    let chips = (!filled.has_names).then_some(&filled.pictured[..]);
    spots.extend(list(f, colors, &tones, &listed, chips, room));
    mark_part(f, &mut spots, chosen);
    (spots, false)
}

/// Name and text of each listed part, one under the other; two columns where one is too full.
fn list(
    f: &Figure,
    colors: Colors,
    tones: &Tones,
    listed: &[usize],
    chips: Option<&[Option<usize>]>,
    room: Frame,
) -> Vec<Spot> {
    const SIZES: [(f64, f64); 5] = [
        (13.0, 12.0),
        (12.0, 11.0),
        (11.0, 10.0),
        (10.0, 9.0),
        (9.0, 9.0),
    ];
    let parts = f.parts();
    let indent = if chips.is_some() { 24.0 } else { 0.0 };
    let entry = |i: usize, (name_pt, text_pt): (f64, f64)| {
        let mut p = paragraphs(f, parts[i], 0, name_pt, tones.deep);
        p.extend(paragraphs(f, parts[i], 1, text_pt, tones.ink));
        p
    };
    let mut chosen = None;
    // With more space between the entries first, in one column first. No word is broken.
    'fit: for (columns, between) in [(1, 10.0), (1, 4.0), (2, 10.0), (2, 4.0)] {
        let width = (room.width - (columns - 1) as f64 * 12.0) / columns as f64 - indent;
        let each = listed.len().div_ceil(columns).max(1);
        for size in SIZES {
            let all: Vec<Vec<Paragraph>> = listed.iter().map(|&i| entry(i, size)).collect();
            let fits = all.iter().all(|p| longest_word(p) <= width)
                && all.chunks(each).all(|column| {
                    let high = column
                        .iter()
                        .map(|p| height_of(p, width).max(16.0) + between);
                    high.sum::<f64>() - between <= room.height
                });
            if fits {
                chosen = Some((all, width, each, between));
                break 'fit;
            }
        }
    }
    // lean: a list too full even in two columns at 9 pt loses the texts under its names, and then lines of names. A
    // slide with that much text needs another figure.
    let (all, width, each, between) = chosen.unwrap_or_else(|| {
        let columns: usize = if listed.len() > 8 { 2 } else { 1 };
        let width = (room.width - (columns - 1) as f64 * 12.0) / columns as f64 - indent;
        let names = listed
            .iter()
            .map(|&i| paragraphs(f, parts[i], 0, 9.0, tones.deep));
        let each = listed.len().div_ceil(columns).max(1);
        (names.collect(), width, each, 1.0)
    });
    let mut out = Vec::new();
    for (column, (entries, numbers)) in all.chunks(each).zip(listed.chunks(each)).enumerate() {
        let mut high: Vec<f64> = entries
            .iter()
            .map(|p| height_of(p, width).max(16.0))
            .collect();
        // Only a column that is still too full shares its height out.
        let full = high.iter().map(|h| h + between).sum::<f64>() - between > room.height;
        if full {
            let most = (room.height + between) / entries.len() as f64 - between;
            high.iter_mut().for_each(|h| *h = h.min(most));
        }
        let total = high.iter().map(|h| h + between).sum::<f64>() - between;
        let x = room.x + column as f64 * (width + indent + 12.0);
        // Both columns start at one height.
        let mut y = room.y + ((room.height - total) / 2.0).max(0.0);
        for ((p, &i), h) in entries.iter().zip(numbers).zip(high) {
            let row = parts[i];
            if let Some(pictured) = chips {
                let side = h.min(16.0);
                let chip = Frame {
                    x,
                    y,
                    width: side,
                    height: side,
                };
                let mut spot = Spot {
                    name: format!("Part {} chip", i + 1),
                    row: Some(row),
                    role: Role::Mark,
                    own: deep(colors),
                    state: State::Usual,
                    outline: Outline::Rounded {
                        frame: chip,
                        radius: 2.0,
                    },
                    fill: Some(tones.part),
                    line: None,
                    turn: 0.0,
                    joint: None,
                    gradient: None,
                    text: None,
                };
                match pictured[i] {
                    Some(which) => {
                        let at = (x + side / 2.0, y + side / 2.0);
                        let rgb = icons::color(f.choice("icon_color", 0), colors.style, tones.part);
                        let name = format!("Part {} chip icon", i + 1);
                        out.push(spot);
                        out.push(icon(which, name, Some(row), at, side * 0.4, rgb));
                    }
                    None => {
                        spot.text = Some(Text {
                            paragraphs: vec![Paragraph {
                                text: (i + 1).to_string(),
                                size_pt: 9.0,
                                rgb: on(tones.part),
                                is_strong: true,
                                source: None,
                            }],
                            room: chip,
                            side: Side::Middle,
                            stand: Stand::Middle,
                        });
                        out.push(spot);
                    }
                }
            }
            let at = Frame {
                x: x + indent,
                y,
                width,
                height: h,
            };
            let name = format!("Part {} text", i + 1);
            let mut spot = label(name, Some(row), at, Side::Left, 0.0, p.clone());
            if let Some(text) = &mut spot.text {
                text.stand = Stand::Top;
            }
            out.push(spot);
            y += h + between;
        }
    }
    out
}
