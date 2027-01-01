//! Layers that lie on each other, as a pyramid or as bands, each with its boxes.
//!
//! A heading of the list is a layer and a part is a box in it.

use super::common::{deep, one_of, paragraphs, pick};
use super::draw::{closed, height_of, label, longest_word, on, open, width_of};
use super::{
    Choice, Colors, End, Family, Figure, Frame, Hooks, Kind, Line, Outline, Paragraph, Point, Role,
    Row, Side, Spot, Stand, State, Text, USUAL,
};
use crate::style::mix;
use std::collections::BTreeMap;

pub(super) static LAYERS: Kind = Kind {
    name: "Layers",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 1,
    parts: (2, 24),
    words: &[],
    start,
    choices,
    plan,
    hooks: Hooks {
        choose,
        add_group: |f, after| Some(f.layer_behind(after)),
        settle: |f, was, at| f.settle_layers(was, at),
        ..USUAL
    },
};

const MOST_LAYERS: usize = 6;

const UPSIDE_DOWN: i32 = 1;
const BANDS: i32 = 2;

fn start() -> Figure {
    let layers: [(&str, &[(&str, &str)]); 4] = [
        (
            "Ambition",
            &[("Trusted partner", "First choice of our key accounts")],
        ),
        (
            "Strategy",
            &[
                ("Grow the core", "Win more in our home markets"),
                ("Open new ground", "Two new services that pay"),
            ],
        ),
        (
            "Capabilities",
            &[
                ("Insight", "Know early what clients need"),
                ("Delivery", "On time and right first time"),
                ("Talent", "A leader for every key role"),
            ],
        ),
        (
            "Foundations",
            &[
                ("Data", "One source for every number"),
                ("Systems", "The same tools at all sites"),
                ("Governance", "Clear owners, fast decisions"),
                ("Culture", "We keep our promises"),
            ],
        ),
    ];
    let mut rows = Vec::new();
    for (layer, boxes) in layers {
        rows.push(Row {
            level: 1,
            cells: vec![layer.into(), String::new()],
            ..Row::default()
        });
        rows.extend(boxes.iter().map(|&(name, text)| Row {
            cells: vec![name.into(), text.into()],
            ..Row::default()
        }));
    }
    Figure {
        family: Family::Layers,
        rows,
        choices: BTreeMap::new(),
        words: BTreeMap::new(),
    }
}

impl Figure {
    /// The rows of the headings, from the top.
    fn layer_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].level > 0)
            .collect()
    }

    /// The layer in full color, counted from 1; 0 for none. Stored is its heading's row, so that it can be followed.
    fn strong_layer(&self) -> usize {
        let row = self.choice("strong", 0) - 1;
        self.layer_rows()
            .iter()
            .position(|&r| r as i32 == row)
            .map_or(0, |at| at + 1)
    }

    /// "+ Group": a layer with one box, behind the layer of the selected row.
    fn layer_behind(&mut self, after: Option<usize>) -> Result<usize, String> {
        let layers = self.layer_rows();
        if layers.len() >= MOST_LAYERS {
            return Err(format!("There are {MOST_LAYERS} layers at most."));
        }
        self.room_for_a_part()?;
        let at = after
            .and_then(|row| layers.iter().copied().find(|&head| head > row))
            .unwrap_or(self.rows.len());
        let layer = self.row(1, format!("Layer {}", layers.len() + 1));
        let part = self.row(0, self.new_name());
        self.rows.splice(at..at, [layer, part]);
        Ok(at)
    }

    /// Every box lies in a layer and there are six at most; a list without layers gets one for every line.
    fn settle_layers(&mut self, was: &[Option<usize>], at: usize) -> usize {
        let selected = self.rows.get(at).cloned();
        let layers = self.layer_rows();
        if layers.is_empty() {
            let lines = self.rows.len().min(MOST_LAYERS);
            for n in (0..lines).rev() {
                let layer = self.row(1, format!("Layer {}", n + 1));
                self.rows.insert(n, layer);
            }
        } else {
            if layers[0] > 0 {
                let first = self.rows.remove(layers[0]);
                self.rows.insert(0, first);
            }
            // The boxes of a seventh layer go to the sixth.
            let mut count = 0;
            self.rows.retain(|r| {
                count += usize::from(r.level > 0);
                r.level == 0 || count <= MOST_LAYERS
            });
        }
        if let Some(&stored) = self.choices.get("strong") {
            let old = was.iter().flatten().find(|&&w| w as i32 == stored - 1);
            let now = old.and_then(|&old| {
                self.rows
                    .iter()
                    .position(|r| r.level > 0 && r.was == Some(old))
            });
            match now {
                Some(row) => self.choices.insert("strong".into(), row as i32 + 1),
                None => self.choices.remove("strong"),
            };
        }
        selected
            .and_then(|row| self.rows.iter().position(|r| *r == row))
            .unwrap_or(at)
    }

    fn layer_name(&self, row: usize) -> String {
        self.cell(row, 0).replace('\n', " ")
    }
}

fn choose(f: &mut Figure, id: &str, value: i32) -> Option<Result<(), String>> {
    (id == "strong").then(|| {
        let layers = f.layer_rows();
        match usize::try_from(value) {
            Ok(0) => {
                f.choices.remove("strong");
            }
            Ok(n) if n <= layers.len() => {
                f.choices.insert("strong".into(), layers[n - 1] as i32 + 1);
            }
            _ => return Err("That cannot be chosen.".into()),
        }
        Ok(())
    })
}

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let layers = f.layer_rows().into_iter().enumerate().map(|(n, row)| {
        Some(f.layer_name(row))
            .filter(|s| !s.is_empty())
            .unwrap_or(format!("Layer {}", n + 1))
    });
    vec![
        pick(
            "form",
            "Form",
            &["Pyramid", "Upside down", "Bands"],
            f.choice("form", 0),
        ),
        pick(
            "names",
            "Layer names",
            &["Beside", "Inside"],
            f.choice("names", 0),
        ),
        one_of("strong", "Highlight", layers, f.strong_layer() as i32),
    ]
}

/// A layer: its heading, if it has one, and its boxes.
struct Layer {
    head: Option<usize>,
    boxes: Vec<usize>,
}

fn layers(f: &Figure) -> Vec<Layer> {
    let mut out: Vec<Layer> = Vec::new();
    for (i, row) in f.rows.iter().enumerate() {
        if row.level > 0 {
            out.push(Layer {
                head: Some(i),
                boxes: Vec::new(),
            });
            continue;
        }
        match out.last_mut() {
            Some(layer) => layer.boxes.push(i),
            None => out.push(Layer {
                head: None,
                boxes: vec![i],
            }),
        }
    }
    out
}

/// Sizes of the name and the text of a box, from the usual to the smallest.
const SIZES: [(f64, f64); 6] = [
    (14.0, 12.0),
    (13.0, 11.0),
    (12.0, 10.0),
    (11.0, 9.0),
    (10.0, 9.0),
    (9.0, 9.0),
];

struct Placed {
    row: usize,
    layer: usize,
    frame: Frame,
}

/// The text of a box that goes beside its layer.
struct Aside {
    number: usize,
    row: usize,
    layer: usize,
}

fn room_in(frame: Frame) -> Frame {
    Frame {
        x: frame.x + 1.0,
        y: frame.y + 1.0,
        width: frame.width - 2.0,
        height: frame.height - 2.0,
    }
}

fn fits(paragraphs: &[Paragraph], room: Frame) -> bool {
    longest_word(paragraphs) <= room.width && height_of(paragraphs, room.width) <= room.height
}

/// One size for all names and one for all texts, the largest at which the fewest texts have to leave their box.
fn box_sizes(f: &Figure, boxes: &[Placed], with_texts: bool) -> (f64, f64, Vec<usize>) {
    let mut best: Option<(f64, f64, Vec<usize>)> = None;
    for (name_pt, text_pt) in SIZES {
        let mut aside = Vec::new();
        let mut names_fit = true;
        for (n, b) in boxes.iter().enumerate() {
            let room = room_in(b.frame);
            let mut words = paragraphs(f, b.row, 0, name_pt, 0);
            names_fit &= fits(&words, room);
            words.extend(paragraphs(f, b.row, 1, text_pt, 0));
            if with_texts && !f.cell(b.row, 1).is_empty() && !fits(&words, room) {
                aside.push(n);
            }
        }
        if names_fit && best.as_ref().is_none_or(|b| aside.len() < b.2.len()) {
            best = Some((name_pt, text_pt, aside));
        }
    }
    best.unwrap_or_else(|| {
        let (name_pt, text_pt) = SIZES[SIZES.len() - 1];
        let aside = boxes.iter().enumerate().filter(|(_, b)| {
            let mut words = paragraphs(f, b.row, 0, name_pt, 0);
            words.extend(paragraphs(f, b.row, 1, text_pt, 0));
            with_texts && !f.cell(b.row, 1).is_empty() && !fits(&words, room_in(b.frame))
        });
        (name_pt, text_pt, aside.map(|(n, _)| n).collect())
    })
}

/// A line of 1 pt with a dot of its own where it meets the figure.
fn leader(name: &str, row: Option<usize>, points: &[Point], rgb: u32, ground: u32) -> [Spot; 2] {
    let line = |rgb| {
        Some(Line {
            rgb,
            weight_pt: 1.0,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        })
    };
    let at = points[0];
    let spot = |what: &str, role, outline, fill, line| Spot {
        name: format!("{name} {what}"),
        row,
        role,
        own: rgb,
        state: State::Usual,
        outline,
        fill,
        line,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    };
    [
        spot("line", Role::Line, open(points), None, line(rgb)),
        spot(
            "dot",
            Role::Mark,
            Outline::Oval(Frame {
                x: at.0 - 3.0,
                y: at.1 - 3.0,
                width: 6.0,
                height: 6.0,
            }),
            Some(rgb),
            line(ground),
        ),
    ]
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let mut spots = placed(f, area, colors);
    let strong = f.strong_layer();
    let layers = layers(f);
    if let Some(layer) = strong.checked_sub(1).and_then(|i| layers.get(i)) {
        for spot in &mut spots {
            if let Some(row) = spot.row {
                let is_in = layer.head == Some(row) || layer.boxes.contains(&row);
                spot.state = if is_in { State::Marked } else { State::Back };
            }
        }
    }
    spots
}

fn placed(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let full = draw(f, area, colors, 0.0, true);
    if !full.is_crowded {
        return full.spots;
    }
    // Some texts do not fit their boxes: they go to the right, if there is room for every one of them there.
    let beside = draw(
        f,
        area,
        colors,
        (area.width * 0.24).clamp(96.0, 220.0),
        true,
    );
    if beside.is_complete {
        beside.spots
    } else {
        // Texts in some boxes and not in others look like gaps: then the boxes hold names only.
        draw(f, area, colors, 0.0, false).spots
    }
}

struct Drawn {
    spots: Vec<Spot>,
    /// Some texts have no place in their boxes, and there is none beside them.
    is_crowded: bool,
    /// Every name fits its box and every text has its place.
    is_complete: bool,
}

/// The figure with `side` points kept free at the right, with or without the texts of the boxes.
fn draw(f: &Figure, area: Frame, colors: Colors, side: f64, with_texts: bool) -> Drawn {
    let style = colors.style;
    let ground = colors.ground;
    let layers = layers(f);
    let count = layers.len().max(1);
    let form = f.choice("form", 0);
    let inside = f.choice("names", 0) == 1;
    let strong = f.strong_layer();

    let deep = deep(colors);
    // Even steps from the full color at the top to a light one at the bottom.
    let fill_of = |i: usize| match strong {
        0 => mix(deep, ground, (i * 66 / (count - 1).max(1)) as u32),
        n if n == i + 1 => deep,
        _ => mix(deep, ground, 80),
    };

    let gap = (area.height / 80.0).clamp(3.0, 5.0);
    let high = ((area.height - gap * (count - 1) as f64) / count as f64).min(120.0);
    let total = high * count as f64 + gap * (count - 1) as f64;
    let top = area.y + (area.height - total) / 2.0;
    let y_of = |i: usize| top + i as f64 * (high + gap);
    let pad = (high * 0.08).clamp(3.0, 7.0);

    let names: Vec<String> = layers
        .iter()
        .map(|l| l.head.map_or(String::new(), |h| f.layer_name(h)))
        .collect();
    // No word of a layer's name is broken while a smaller size can keep it whole.
    let longest = |pt| {
        names
            .iter()
            .flat_map(|n| n.split_whitespace())
            .map(|w| width_of(w, pt, true))
            .fold(0.0, f64::max)
    };
    let mut name_pt = (high * 0.18).clamp(9.0, 14.0).floor();
    while name_pt > 9.0 && longest(name_pt) > area.width * 0.2 {
        name_pt -= 1.0;
    }
    let name_width = names
        .iter()
        .map(|n| width_of(n, name_pt, true))
        .fold(0.0, f64::max);
    let name_width = if name_width > 0.0 {
        (name_width + 2.0)
            .min((longest(name_pt) + 2.0).max(area.width * 0.2))
            .min(area.width * 0.3)
    } else {
        0.0
    };
    let names_left = !inside && form != BANDS && name_width > 0.0;
    let left = area.x + if names_left { name_width + 22.0 } else { 0.0 };
    let right = area.x + area.width - if side > 0.0 { side + 20.0 } else { 0.0 };
    // A pyramid much wider than high is none.
    let wide = if form == BANDS {
        right - left
    } else {
        (right - left).min(total * 2.1)
    };
    let center = left + (right - left) / 2.0;
    let between = (wide / 90.0).clamp(3.0, 8.0);
    // How wide the narrow end must be for every layer to hold boxes of a width between its slanted sides.
    let needed_for = |least_box: f64| {
        layers
            .iter()
            .enumerate()
            .fold(0.0_f64, |narrow, (i, layer)| {
                let n = layer.boxes.len() as f64;
                let need = n * least_box + (n - 1.0).max(0.0) * between + 2.0 * pad;
                let from_narrow_end = if form == UPSIDE_DOWN {
                    top + total - y_of(i) - high
                } else {
                    y_of(i) - top
                };
                let share = from_narrow_end / total;
                narrow.max((need - wide * share) / (1.0 - share))
            })
    };
    // Comfortable boxes must not turn the pyramid into a block; boxes of the least width may.
    let narrow = needed_for((wide * 0.12).clamp(40.0, 96.0))
        .clamp(wide * 0.24, wide * 0.62)
        .max(needed_for(40.0))
        .min(wide);
    let width_at = |y: f64| match form {
        BANDS => wide,
        UPSIDE_DOWN => wide - (wide - narrow) * (y - top) / total,
        _ => narrow + (wide - narrow) * (y - top) / total,
    };

    let mut grounds = Vec::new();
    let mut texts = Vec::new();
    let mut boxes = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        let (y, fill) = (y_of(i), fill_of(i));
        let (upper, lower) = (width_at(y), width_at(y + high));
        grounds.push(Spot {
            name: format!("Layer {} ground", i + 1),
            row: layer.head,
            role: Role::Layer,
            own: deep,
            state: State::Usual,
            outline: closed(&[
                (center - upper / 2.0, y),
                (center + upper / 2.0, y),
                (center + lower / 2.0, y + high),
                (center - lower / 2.0, y + high),
            ]),
            fill: Some(fill),
            line: None,
            turn: 0.0,
            joint: Some(gap),
            gradient: None,
            text: None,
        });
        let room = upper.min(lower) - 2.0 * pad;
        let mut x = center - upper.min(lower) / 2.0 + pad;
        let mut inner = room;
        let (mut above, mut under) = (pad, pad);
        if let Some(head) = layer.head.filter(|_| !names[i].is_empty()) {
            let pale = strong != 0 && strong != i + 1;
            let name = |size, rgb| paragraphs(f, head, 0, size, rgb);
            let spot_name = format!("Layer {} name", i + 1);
            if inside {
                let size = name_pt.min(12.0);
                let height = height_of(&name(size, 0), room).min(high * 0.45);
                let at = Frame {
                    x,
                    y: y + 1.0,
                    width: room,
                    height,
                };
                texts.push(label(
                    spot_name,
                    layer.head,
                    at,
                    Side::Middle,
                    0.0,
                    name(size, on(fill)),
                ));
                above = height + 2.0;
                under = pad.min(4.0);
            } else if form == BANDS {
                let taken = name_width.min(room * 0.3);
                let at = Frame {
                    x,
                    y,
                    width: taken,
                    height: high,
                };
                texts.push(label(
                    spot_name,
                    layer.head,
                    at,
                    Side::Left,
                    0.0,
                    name(name_pt, on(fill)),
                ));
                x += taken + pad;
                inner -= taken + pad;
            } else {
                let rgb = if pale { style.soft } else { style.ink };
                let at = Frame {
                    x: area.x,
                    y,
                    width: name_width,
                    height: high,
                };
                texts.push(label(
                    spot_name,
                    layer.head,
                    at,
                    Side::Right,
                    0.0,
                    name(name_pt, rgb),
                ));
                let middle = y + high / 2.0;
                let edge = center - width_at(middle) / 2.0;
                texts.extend(leader(
                    &format!("Layer {}", i + 1),
                    layer.head,
                    &[(edge, middle), (area.x + name_width + 6.0, middle)],
                    style.soft,
                    ground,
                ));
            }
        }
        let n = layer.boxes.len();
        let each = (inner - between * n.saturating_sub(1) as f64) / n.max(1) as f64;
        for (j, &row) in layer.boxes.iter().enumerate() {
            let frame = Frame {
                x: x + j as f64 * (each + between),
                y: y + above,
                width: each,
                height: high - above - under,
            };
            boxes.push(Placed {
                row,
                layer: i,
                frame,
            });
        }
    }

    let (box_pt, text_pt, aside) = box_sizes(f, &boxes, with_texts);
    let mut out = grounds;
    out.extend(texts);
    for (n, b) in boxes.iter().enumerate() {
        let mut words = paragraphs(f, b.row, 0, box_pt, style.ink);
        if with_texts && !aside.contains(&n) {
            words.extend(paragraphs(f, b.row, 1, text_pt, style.ink));
        }
        let text = (!words.is_empty()).then(|| Text {
            paragraphs: words,
            room: room_in(b.frame),
            side: Side::Middle,
            stand: Stand::Middle,
        });
        out.push(Spot {
            name: format!("Part {} name", n + 1),
            row: Some(b.row),
            role: Role::Tile,
            own: ground,
            state: State::Usual,
            outline: Outline::Rounded {
                frame: b.frame,
                radius: 0.0,
            },
            fill: Some(ground),
            line: None,
            turn: 0.0,
            joint: None,
            gradient: None,
            text,
        });
    }
    let names_fit = boxes
        .iter()
        .all(|b| fits(&paragraphs(f, b.row, 0, box_pt, 0), room_in(b.frame)));
    if aside.is_empty() || side == 0.0 {
        return Drawn {
            spots: out,
            is_crowded: !aside.is_empty(),
            is_complete: names_fit && aside.is_empty(),
        };
    }

    let aside: Vec<Aside> = aside
        .into_iter()
        .map(|n| Aside {
            number: n + 1,
            row: boxes[n].row,
            layer: boxes[n].layer,
        })
        .collect();
    let words = |a: &Aside, size: f64| {
        let mut words = paragraphs(f, a.row, 0, size, style.ink);
        // The name is repeated to say whose text it is; typing belongs to the box.
        for p in &mut words {
            p.source = None;
        }
        words.extend(paragraphs(f, a.row, 1, size, style.ink));
        words
    };
    let needed = |list: &[Aside], size| {
        list.iter()
            .map(|a| height_of(&words(a, size), side) + 4.0)
            .sum::<f64>()
            - 4.0
    };
    let size = [11.0, 10.0, 9.0]
        .into_iter()
        .find(|&size| needed(&aside, size) <= area.height)
        .unwrap_or(9.0);
    if needed(&aside, size) > area.height {
        return Drawn {
            spots: out,
            is_crowded: true,
            is_complete: false,
        };
    }
    let heights: Vec<f64> = aside
        .iter()
        .map(|a| height_of(&words(a, size), side))
        .collect();
    let mut tops: Vec<f64> = Vec::new();
    let mut free = area.y;
    for (a, h) in aside.iter().zip(&heights) {
        let at = (y_of(a.layer) + high / 2.0 - h / 2.0).max(free);
        tops.push(at);
        free = at + h + 4.0;
    }
    let mut end = area.y + area.height;
    for (at, h) in tops.iter_mut().zip(&heights).rev() {
        *at = at.min(end - h);
        end = *at - 4.0;
    }
    let column = area.x + area.width - side;
    let bend = center + wide / 2.0 + 4.0;
    let mut spots = Vec::new();
    for (i, (a, at)) in aside.iter().zip(&tops).enumerate() {
        let same = aside.iter().filter(|b| b.layer == a.layer).count();
        let before = aside[..i].iter().filter(|b| b.layer == a.layer).count();
        let y = y_of(a.layer) + high * (before + 1) as f64 / (same + 1) as f64;
        let name = format!("Part {}", a.number);
        out.extend(leader(
            &name,
            Some(a.row),
            &[
                (center + width_at(y) / 2.0, y),
                (bend.min(column - 8.0), y),
                (column - 4.0, at + size * 0.6),
            ],
            style.soft,
            ground,
        ));
        let room = Frame {
            x: column,
            y: *at,
            width: side,
            height: heights[i],
        };
        let mut spot = label(
            format!("{name} text"),
            Some(a.row),
            room,
            Side::Left,
            0.0,
            words(a, size),
        );
        if let Some(text) = &mut spot.text {
            text.stand = Stand::Top;
        }
        spots.push(spot);
    }
    out.extend(spots);
    Drawn {
        spots: out,
        is_crowded: false,
        is_complete: names_fit,
    }
}
