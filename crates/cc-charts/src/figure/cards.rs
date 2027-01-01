//! Cards and ribbons: the parts next to each other or one below the other, each with its name and its text.

use super::common::{deep, filled, icon_color, mark_part, one_part, pick, pictured};
use super::draw::{closed, height_of, label, longest_word, on, width_of, wrap};
use super::icons::{self, icon};
use super::{
    Choice, Colors, Family, Figure, Frame, Kind, Outline, Paragraph, Role, Row, Side, Source, Spot,
    Stand, Text, USUAL,
};
use crate::palette::{contrast_ratio, readable_on};
use crate::style::mix;

pub(super) static CARDS: Kind = Kind {
    name: "Cards",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 10),
    words: &[],
    start: || {
        start(
            Family::Cards,
            &[
                ("Diagnose", "Find where time and money are lost today"),
                ("Design", "Agree the target model and its owners"),
                ("Pilot", "Prove it in one region within a quarter"),
                ("Scale", "Roll out in waves and track the gains"),
            ],
        )
    },
    choices: card_choices,
    plan: plan_cards,
    hooks: USUAL,
};

pub(super) static RIBBONS: Kind = Kind {
    name: "Ribbons",
    columns: &["Name", "Text"],
    name_column: 0,
    part: "part",
    levels: 0,
    parts: (2, 8),
    words: &[],
    start: || {
        start(
            Family::Ribbons,
            &[
                ("Purpose", "Why we exist and whom we serve"),
                ("Ambition", "Where we want to be in five years"),
                ("Priorities", "The three moves that matter most"),
                ("Capabilities", "What we must be able to do well"),
                ("Measures", "How we will know that it works"),
            ],
        )
    },
    choices: ribbon_choices,
    plan: plan_ribbons,
    hooks: USUAL,
};

fn start(family: Family, rows: &[(&str, &str)]) -> Figure {
    Figure {
        family,
        rows: rows
            .iter()
            .map(|&(name, text)| Row {
                cells: vec![name.into(), text.into()],
                ..Row::default()
            })
            .collect(),
        choices: Default::default(),
        words: Default::default(),
    }
}

fn numbers(f: &Figure) -> Choice {
    pick("numbers", "Numbers", &["Off", "On"], f.choice("numbers", 1))
}

fn card_choices(f: &Figure, colors: Colors) -> Vec<Choice> {
    let icons_on = f.choice("icons", 0);
    let mut out = vec![
        pick(
            "form",
            "Cards",
            &["Side by side", "Below each other"],
            f.choice("form", 0),
        ),
        numbers(f),
        pick("icons", "Icons", &["Off", "On"], icons_on),
    ];
    if icons_on == 1 {
        out.push(icon_color(f, colors));
    }
    out.push(one_part(f, "highlight", "Highlight"));
    out
}

fn ribbon_choices(f: &Figure, _: Colors) -> Vec<Choice> {
    vec![
        pick("side", "Texts", &["Right", "In turn"], f.choice("side", 0)),
        pick(
            "steps",
            "Bands",
            &["Same length", "Growing"],
            f.choice("steps", 0),
        ),
        numbers(f),
    ]
}

const NAME_SIZES: [f64; 7] = [16.0, 14.0, 13.0, 12.0, 11.0, 10.0, 9.0];
const TEXT_SIZES: [f64; 6] = [14.0, 13.0, 12.0, 11.0, 10.0, 9.0];
/// Inside a band, left and right of its texts.
const PAD: f64 = 10.0;

/// The largest sizes of names and texts for so many parts: few of them have room to be read from further away.
fn largest(n: usize) -> (f64, f64) {
    if n > 5 {
        (14.0, 12.0)
    } else {
        (16.0, 14.0)
    }
}

/// One size for all names: the largest at which each breaks between its words, on two lines at most, in its room.
/// Gives it with the height of the tallest one.
fn name_size(f: &Figure, parts: &[usize], rooms: &[(f64, f64)]) -> (f64, f64) {
    let lines = |row: usize, size: f64, width: f64| {
        let name = f.cell(row, 0).replace('\n', " ");
        (wrap(&name, size, true, width).len(), name)
    };
    let fits = |size: f64| {
        parts.iter().zip(rooms).all(|(&row, &(width, height))| {
            let (count, name) = lines(row, size, width);
            let word = name
                .split_whitespace()
                .map(|w| width_of(w, size, true))
                .fold(0.0, f64::max);
            count <= 2 && word <= width && count as f64 * size * 1.2 <= height
        })
    };
    // lean: a name too long even at 9 pt takes more lines than its room has; PowerPoint shows it all the same.
    let most = largest(parts.len()).0;
    let size = NAME_SIZES
        .into_iter()
        .find(|&s| s <= most && fits(s))
        .unwrap_or(9.0);
    let tallest = parts
        .iter()
        .zip(rooms)
        .map(|(&row, &(width, _))| lines(row, size, width).0)
        .max()
        .unwrap_or(1);
    (size, tallest as f64 * size * 1.2)
}

/// The phrases of a text, one paragraph each, with an empty one between them where `spaced`.
fn phrases(f: &Figure, row: usize, size_pt: f64, rgb: u32, spaced: bool) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let lines = f.cell(row, 1).split('\n').map(str::trim);
    for line in lines.filter(|l| !l.is_empty()) {
        let mut paragraph = Paragraph {
            text: String::new(),
            size_pt,
            rgb,
            is_strong: false,
            source: None,
        };
        if spaced && !out.is_empty() {
            out.push(paragraph.clone());
        }
        paragraph.text = line.into();
        paragraph.source = Some(Source::Cell(row, 1));
        out.push(paragraph);
    }
    out
}

/// The texts of all parts in one size, each in its room (width and height). `airy` puts room between phrases
/// where all rooms allow it.
fn texts(
    f: &Figure,
    parts: &[usize],
    rooms: &[(f64, f64)],
    rgb: &[u32],
    airy: bool,
) -> Vec<Vec<Paragraph>> {
    let all = |size: f64, spaced: bool| -> Vec<Vec<Paragraph>> {
        parts
            .iter()
            .zip(rgb)
            .map(|(&row, &rgb)| phrases(f, row, size, rgb, spaced))
            .collect()
    };
    let fits = |paragraphs: &[Paragraph], (width, height): (f64, f64)| {
        height_of(paragraphs, width) <= height && longest_word(paragraphs) <= width
    };
    let most = largest(parts.len()).1;
    for size in TEXT_SIZES.into_iter().filter(|&s| s <= most) {
        for spaced in [airy, false] {
            let out = all(size, spaced);
            if out.iter().zip(rooms).all(|(p, &room)| fits(p, room)) {
                return out;
            }
        }
    }
    // lean: a text too long even at 9 pt shows its first phrases only, and one phrase that is too long on its own
    // runs over. A slide with that much text needs another figure.
    let mut out = all(9.0, false);
    for (paragraphs, &room) in out.iter_mut().zip(rooms) {
        while paragraphs.len() > 1 && !fits(paragraphs, room) {
            paragraphs.pop();
        }
    }
    out
}

fn plain(frame: Frame) -> Outline {
    Outline::Rounded { frame, radius: 0.0 }
}

/// Puts a text into a filled spot of its own, hung from the top or around the middle.
fn with_text(mut spot: Spot, room: Frame, stand: Stand, paragraphs: Vec<Paragraph>) -> Spot {
    if !paragraphs.is_empty() {
        spot.text = Some(Text {
            paragraphs,
            room,
            side: Side::Left,
            stand,
        });
    }
    spot
}

fn strong(text: String, size_pt: f64, rgb: u32, source: Option<Source>) -> Vec<Paragraph> {
    vec![Paragraph {
        text,
        size_pt,
        rgb,
        is_strong: true,
        source,
    }]
}

fn name_of(f: &Figure, row: usize, size: f64, rgb: u32) -> Option<Vec<Paragraph>> {
    let name = f.cell(row, 0).replace('\n', " ");
    (!name.is_empty()).then(|| strong(name, size, rgb, Some(Source::Cell(row, 0))))
}

/// Where the things of one card go.
struct Card {
    head: Frame,
    body: Frame,
    /// Middle and half size of the icon.
    icon: ((f64, f64), f64),
    /// Nothing when the card has no number.
    number: Option<(Frame, Side)>,
    name: Frame,
    text: Frame,
}

fn plan_cards(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let parts = f.parts();
    let n = parts.len();
    let pictured = pictured(f, &parts);
    let chosen = usize::try_from(f.choice("highlight", 0) - 1)
        .ok()
        .filter(|&i| i < n);
    let hue = deep(colors);
    let ground = colors.ground;
    // Head and body of each card: the chosen one in the full hue, the others pale.
    let fills: Vec<(u32, u32)> = (0..n)
        .map(|i| match chosen {
            Some(c) if c == i => (hue, mix(hue, ground, 84)),
            Some(_) => (mix(hue, ground, 76), mix(hue, ground, 95)),
            None => (hue, mix(hue, ground, 91)),
        })
        .collect();
    let ink = readable_on(colors.style.ink, ground);
    let inks: Vec<u32> = fills
        .iter()
        .map(|&(_, body)| readable_on(ink, body))
        .collect();
    let is_band = f.choice("form", 0) == 1;
    let has_numbers = f.choice("numbers", 1) == 1;
    let has_pictures = pictured.iter().any(Option::is_some);
    let layout = if is_band { bands } else { upright };
    // Once with all the height there is, to set the texts; then as high as the longest of them needs.
    let (cards, ..) = layout(f, &parts, area, has_numbers, has_pictures, None);
    let rooms: Vec<(f64, f64)> = cards
        .iter()
        .map(|c| (c.text.width, c.text.height))
        .collect();
    let body_texts = texts(f, &parts, &rooms, &inks, !is_band);
    let need = body_texts
        .iter()
        .zip(&rooms)
        .map(|(text, room)| height_of(text, room.0))
        .fold(0.0, f64::max);
    let (cards, name_pt, number_pt) =
        layout(f, &parts, area, has_numbers, has_pictures, Some(need));

    let mut shapes = Vec::new();
    let mut words = Vec::new();
    for (i, (card, text)) in cards.into_iter().zip(body_texts).enumerate() {
        let row = parts[i];
        let (head, body) = fills[i];
        let key = format!("Part {}", i + 1);
        shapes.push(Spot {
            role: Role::Heading,
            own: hue,
            ..filled(key.clone(), Some(row), plain(card.head), head)
        });
        let below = Spot {
            role: Role::Body,
            own: hue,
            ..filled(format!("{key} text"), Some(row), plain(card.body), body)
        };
        let stand = if is_band { Stand::Middle } else { Stand::Top };
        shapes.push(with_text(below, card.text, stand, text));
        if let Some(which) = pictured[i] {
            let rgb = icons::color(f.choice("icon_color", 0), colors.style, head);
            let (center, half) = card.icon;
            shapes.push(icon(
                which,
                format!("{key} icon"),
                Some(row),
                center,
                half,
                rgb,
            ));
        }
        if let Some((mut room, mut side)) = card.number {
            // A part without an icon has its number where the others have theirs.
            if has_pictures && pictured[i].is_none() {
                let ((x, _), half) = card.icon;
                room.width += room.x - (x - half);
                room.x = x - half;
                side = Side::Left;
            }
            let number = strong((i + 1).to_string(), number_pt, on(head), None);
            words.push(label(
                format!("{key} number"),
                Some(row),
                room,
                side,
                0.0,
                number,
            ));
        }
        if let Some(name) = name_of(f, row, name_pt, on(head)) {
            words.push(label(
                format!("{key} name"),
                Some(row),
                card.name,
                Side::Left,
                0.0,
                name,
            ));
        }
    }
    shapes.extend(words);
    mark_part(f, &mut shapes, chosen.map(|i| parts[i]));
    shapes
}

/// Cards side by side, in two rows from six on. Gives them with the sizes of the names and the numbers.
fn upright(
    f: &Figure,
    parts: &[usize],
    area: Frame,
    has_numbers: bool,
    has_pictures: bool,
    need: Option<f64>,
) -> (Vec<Card>, f64, f64) {
    let n = parts.len();
    let rows = if n > 5 { 2 } else { 1 };
    let columns = n.div_ceil(rows);
    let gap = (area.width / 70.0).clamp(5.0, 12.0);
    let width = ((area.width - gap * (columns - 1) as f64) / columns as f64).min(300.0);
    let left = area.x + (area.width - width * columns as f64 - gap * (columns - 1) as f64) / 2.0;
    let most = (area.height - gap * (rows - 1) as f64) / rows as f64;
    let pad = (width * 0.08).clamp(4.0, 14.0);
    let up = pad.min(most * 0.05);
    let inner = width - 2.0 * pad;
    let (name_pt, name_high) = name_size(f, parts, &vec![(inner, most * 0.24); n]);
    let number_pt = (name_pt * 1.6).min(24.0);
    let half = if has_pictures {
        (width * 0.1).clamp(8.0, 16.0).min(most * 0.1)
    } else {
        0.0
    };
    let number_wide = width_of(&n.to_string(), number_pt, true) + 2.0;
    // The icon takes the place of the number where the row has no room for both.
    let has_numbers = has_numbers && (!has_pictures || 2.0 * half + 4.0 + number_wide <= inner);
    let mark = if has_pictures {
        (2.0 * half).max(if has_numbers { number_pt * 1.2 } else { 0.0 })
    } else if has_numbers {
        number_pt * 1.2
    } else {
        0.0
    };
    let under = if mark > 0.0 { 3.0 } else { 0.0 };
    let head = 2.0 * up + mark + under + name_high;

    // The same air over and under the text, and a body no lower than the head.
    let air = pad.min(most * 0.05);
    let high = need.map_or(most, |need| {
        (head + (need + 2.0 * air + 0.5).max(head)).min(most)
    });
    let top = area.y + (area.height - high * rows as f64 - gap * (rows - 1) as f64) / 2.0;

    let cards = (0..n)
        .map(|i| {
            let x = left + (width + gap) * (i % columns) as f64;
            let y = top + (high + gap) * (i / columns) as f64;
            let number = has_numbers.then(|| {
                let left = if has_pictures { 2.0 * half + 4.0 } else { 0.0 };
                let room = Frame {
                    x: x + pad + left,
                    y: y + up,
                    width: inner - left,
                    height: mark,
                };
                let side = if has_pictures {
                    Side::Right
                } else {
                    Side::Left
                };
                (room, side)
            });
            Card {
                head: Frame {
                    x,
                    y,
                    width,
                    height: head,
                },
                body: Frame {
                    x,
                    y: y + head,
                    width,
                    height: high - head,
                },
                icon: ((x + pad + half, y + up + mark / 2.0), half),
                number,
                name: Frame {
                    x: x + pad,
                    y: y + up + mark + under,
                    width: inner,
                    height: name_high,
                },
                text: Frame {
                    x: x + pad,
                    y: y + head + air,
                    width: inner,
                    height: high - head - 2.0 * air,
                },
            }
        })
        .collect();
    (cards, name_pt, number_pt)
}

/// Cards below each other: number block, name, and the text next to it.
fn bands(
    f: &Figure,
    parts: &[usize],
    area: Frame,
    has_numbers: bool,
    has_pictures: bool,
    need: Option<f64>,
) -> (Vec<Card>, f64, f64) {
    let n = parts.len();
    let gap = (area.height * 0.025).clamp(3.0, 10.0);
    let most = ((area.height - gap * (n - 1) as f64) / n as f64).min(72.0);
    let high = need.map_or(most, |need| (need + 2.0 * PAD).max(44.0).min(most));
    let top = area.y + (area.height - high * n as f64 - gap * (n - 1) as f64) / 2.0;
    let pad = PAD;
    let name_wide = (area.width * 0.2).min(190.0);
    let (name_pt, _) = name_size(f, parts, &vec![(name_wide - pad, high - 2.0); n]);
    let number_pt = (name_pt * 1.3).min(20.0).min((high - 2.0) / 1.2);
    let half = if has_pictures {
        (high * 0.28).clamp(8.0, 16.0).min(high / 2.0 - 2.0)
    } else {
        0.0
    };
    let number_wide = width_of(&n.to_string(), number_pt, true) + 2.0;
    let both = 2.0 * half + number_wide + 3.0 * pad;
    let has_numbers = has_numbers && (!has_pictures || both <= area.width * 0.18);
    let block = if has_pictures && has_numbers {
        both
    } else if has_pictures {
        2.0 * half + 2.0 * pad
    } else if has_numbers {
        (number_wide + 2.0 * pad).max(high.min(52.0))
    } else {
        0.0
    };
    let head = block + name_wide + if block > 0.0 { 0.0 } else { pad };

    let cards = (0..n)
        .map(|i| {
            let y = top + (high + gap) * i as f64;
            let whole = |x: f64, width: f64| Frame {
                x,
                y: y + 1.0,
                width,
                height: high - 2.0,
            };
            let number = has_numbers.then(|| {
                if has_pictures {
                    let x = area.x + 2.0 * pad + 2.0 * half;
                    (whole(x, number_wide), Side::Right)
                } else {
                    (whole(area.x, block), Side::Middle)
                }
            });
            let after = if block > 0.0 { block } else { pad };
            Card {
                head: Frame {
                    x: area.x,
                    y,
                    width: head,
                    height: high,
                },
                body: Frame {
                    x: area.x + head,
                    y,
                    width: area.width - head,
                    height: high,
                },
                icon: ((area.x + pad + half, y + high / 2.0), half),
                number,
                name: whole(area.x + after, name_wide - pad),
                text: whole(area.x + head + pad, area.width - head - 2.0 * pad),
            }
        })
        .collect();
    (cards, name_pt, number_pt)
}

/// One ribbon: where it lies, and which edge it is folded around.
struct Band {
    y: f64,
    long: f64,
    is_right: bool,
}

fn plan_ribbons(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    let parts = f.parts();
    let n = parts.len();
    let has_numbers = f.choice("numbers", 1) == 1;
    let (in_turn, is_growing) = (f.choice("side", 0) == 1, f.choice("steps", 0) == 1);
    // A very dark hue is lifted, so that the darker fold can still be told from its ribbon. A style gets the hue itself.
    let own = deep(colors);
    let mut hue = own;
    if contrast_ratio(hue, 0) < 2.5 {
        hue = mix(hue, 0xFFFFFF, 16);
    }
    let shade = mix(hue, 0x000000, 50);
    let ink = readable_on(colors.style.ink, colors.ground);

    let high = (area.height / (1.45 * n as f64)).min(48.0);
    let gap = (high * 0.45).min(22.0);
    let top = area.y + (area.height - (high + gap) * n as f64) / 2.0 + gap / 2.0;
    let fold = (high * 0.32).clamp(6.0, 14.0);
    let fold_high = (fold * 0.8).min(gap / 2.0);
    let tip = high * 0.3;
    let ribbons: Vec<Band> = (0..n)
        .map(|i| {
            let share = if is_growing {
                0.3 + 0.24 * i as f64 / (n - 1) as f64
            } else {
                0.38
            };
            Band {
                y: top + (high + gap) * i as f64,
                long: area.width * share,
                is_right: in_turn && i % 2 == 1,
            }
        })
        .collect();

    // From the fold: air, the number, the name, air, the point.
    let lead = fold + 6.0;
    let widest = |size: f64| {
        if has_numbers {
            width_of(&n.to_string(), size, true) + 2.0
        } else {
            0.0
        }
    };
    let gap_after = if has_numbers { 8.0 } else { 0.0 };
    let tallest = ((high - 2.0) / 1.2).min(18.0);
    let rooms: Vec<(f64, f64)> = ribbons
        .iter()
        .map(|b| {
            let wide = b.long - lead - widest(tallest) - gap_after - tip - 4.0;
            (wide, high - 2.0)
        })
        .collect();
    let (name_pt, _) = name_size(f, &parts, &rooms);
    // The number leads: a little larger than the name.
    let number_pt = (name_pt + 2.0).min(tallest);
    let number_wide = widest(number_pt);
    let after = number_wide + gap_after;
    let name_wide = |band: &Band| band.long - lead - after - tip - 4.0;
    let beside = 12.0;
    // With all texts on the right, a figure with short ones moves to the middle.
    let shift = if in_turn {
        0.0
    } else {
        let wide = ribbons.iter().zip(&parts).map(|(band, &row)| {
            let lines = f.cell(row, 1).split('\n');
            let text = lines
                .map(|l| width_of(l.trim(), largest(n).1, false))
                .fold(0.0, f64::max);
            band.long + beside + text + 8.0
        });
        ((area.width - wide.fold(0.0, f64::max)) / 2.0).max(0.0)
    };
    let text_at = |band: &Band| {
        let (x, width) = if band.is_right {
            let x = area.x + fold + 4.0;
            (x, area.x + area.width - band.long - beside - x)
        } else {
            let x = area.x + shift + band.long + beside;
            (x, area.x + area.width - x)
        };
        Frame {
            x,
            y: band.y - gap / 2.0 + 1.0,
            width,
            height: high + gap - 2.0,
        }
    };
    let rooms: Vec<(f64, f64)> = ribbons
        .iter()
        .map(|b| (text_at(b).width, text_at(b).height))
        .collect();
    // Under one another the parts are close: room between phrases would pull them apart.
    let at_side = texts(f, &parts, &rooms, &vec![ink; n], false);

    let mut shapes = Vec::new();
    let mut words = Vec::new();
    for (i, (band, text)) in ribbons.iter().zip(at_side).enumerate() {
        let row = parts[i];
        let key = format!("Part {}", i + 1);
        // Measured from the edge the ribbon is folded around.
        let edge = if band.is_right {
            area.x + area.width
        } else {
            area.x + shift
        };
        let way = if band.is_right { -1.0 } else { 1.0 };
        let at = |out: f64, y: f64| (edge + way * out, y);
        let (y, bottom) = (band.y, band.y + high);
        let outline = closed(&[
            at(0.0, y),
            at(band.long - tip, y),
            at(band.long, y + high / 2.0),
            at(band.long - tip, bottom),
            at(0.0, bottom),
        ]);
        shapes.push(Spot {
            role: Role::Heading,
            own,
            ..filled(key.clone(), Some(row), outline, hue)
        });
        let under = closed(&[
            at(0.0, bottom),
            at(fold, bottom),
            at(fold, bottom + fold_high),
        ]);
        shapes.push(Spot {
            role: Role::Fold,
            own,
            ..filled(format!("{key} fold"), Some(row), under, shade)
        });
        let room = |from: f64, width: f64| Frame {
            x: if band.is_right {
                edge - from - width
            } else {
                edge + from
            },
            y: y + 1.0,
            width,
            height: high - 2.0,
        };
        let side = if band.is_right {
            Side::Right
        } else {
            Side::Left
        };
        if has_numbers {
            let number = strong((i + 1).to_string(), number_pt, on(hue), None);
            let room = room(lead, number_wide);
            words.push(label(
                format!("{key} number"),
                Some(row),
                room,
                side,
                0.0,
                number,
            ));
        }
        if let Some(name) = name_of(f, row, name_pt, on(hue)) {
            let room = room(lead + after, name_wide(band));
            words.push(label(
                format!("{key} name"),
                Some(row),
                room,
                side,
                0.0,
                name,
            ));
        }
        if !text.is_empty() {
            // Toward its ribbon.
            let side = if band.is_right {
                Side::Right
            } else {
                Side::Left
            };
            words.push(label(
                format!("{key} text"),
                Some(row),
                text_at(band),
                side,
                0.0,
                text,
            ));
        }
    }
    shapes.extend(words);
    shapes
}
