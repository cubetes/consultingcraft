//! What the families share: outlines, room for texts, the columns of texts at the sides.

use super::icons;
use super::make::is_in;
use super::{End, Frame, Line, Outline, Paragraph, Point, Role, Side, Spot, Stand, State, Text};
use crate::palette::{contrast_ratio, least_on, pick_contrast_text_rgb, readable_on};
use crate::style::Style;

/// Angles are in degrees, clockwise from 12 o'clock.
pub(crate) fn polar(center: Point, radius: f64, degrees: f64) -> Point {
    let (s, c) = degrees.to_radians().sin_cos();
    (center.0 + radius * s, center.1 - radius * c)
}

/// A straight step of a path.
pub(super) fn line_to(end: Point) -> [Point; 3] {
    [end; 3]
}

/// Curves along a circle, one for every 45° at most. The path is already at `from`.
pub(crate) fn arc(
    center: Point,
    radius: f64,
    from: f64,
    to: f64,
) -> impl Iterator<Item = [Point; 3]> {
    let pieces = ((to - from).abs() / 45.0).ceil().max(1.0);
    let each = (to - from) / pieces;
    let handle = 4.0 / 3.0 * (each.to_radians() / 4.0).tan() * radius;
    (0..pieces as usize).map(move |i| {
        let (a, b) = (from + each * i as f64, from + each * (i + 1) as f64);
        let (p, q) = (polar(center, radius, a), polar(center, radius, b));
        let (ta, tb) = (a.to_radians().sin_cos(), b.to_radians().sin_cos());
        [
            (p.0 + handle * ta.1, p.1 + handle * ta.0),
            (q.0 - handle * tb.1, q.1 - handle * tb.0),
            q,
        ]
    })
}

/// How a piece of a ring starts or ends.
#[derive(Clone, Copy)]
pub(super) enum Cut {
    /// Along the radius, with half the gap to its neighbor.
    Radius,
    /// Along the radius with a point, or the notch that takes one; in degrees.
    Point(f64),
    /// Level, this far above or below the center: along a band that runs to the side.
    Level(f64),
}

/// A piece of a ring, from one angle to another, with a gap of the same width to its neighbors.
/// A level cut lies before 6 o'clock's left or right side: a start past 180°, an end short of 360°.
pub(super) fn ring_piece(
    center: Point,
    inner: f64,
    outer: f64,
    from: f64,
    to: f64,
    gap: f64,
    start: Cut,
    end: Cut,
) -> Outline {
    // A slanted end needs more angle for the same distance between the two edges.
    let half = |radius: f64, slant: f64| {
        let along = radius * (slant / 2.0).to_radians();
        let stretch = (1.0 + (along / ((outer - inner) / 2.0)).powi(2)).sqrt();
        (gap / 2.0 * stretch / radius).min(1.0).asin().to_degrees()
    };
    let is_whole = to - from >= 359.9 && matches!(start, Cut::Radius);
    let gap_at = |radius: f64, slant: f64| if is_whole { 0.0 } else { half(radius, slant) };
    let level = |radius: f64, height: f64| (height / radius).min(1.0).acos().to_degrees();
    let slant = |cut: Cut| if let Cut::Point(by) = cut { by } else { 0.0 };
    let (notch, tip) = (slant(start), slant(end));
    let first = |radius: f64| match start {
        Cut::Level(height) => 180.0 + level(radius, height),
        _ => from + gap_at(radius, notch) - notch / 2.0,
    };
    let last = |radius: f64| match end {
        Cut::Level(height) => 360.0 - level(radius, height),
        _ => to - gap_at(radius, tip) - tip / 2.0,
    };
    let middle = (inner + outer) / 2.0;
    let mut steps = vec![line_to(polar(center, outer, first(outer)))];
    steps.extend(arc(center, outer, first(outer), last(outer)));
    if tip != 0.0 {
        steps.push(line_to(polar(
            center,
            middle,
            to - gap_at(middle, tip) + tip / 2.0,
        )));
    }
    steps.push(line_to(polar(center, inner, last(inner))));
    steps.extend(arc(center, inner, last(inner), first(inner)));
    if notch != 0.0 {
        steps.push(line_to(polar(
            center,
            middle,
            from + gap_at(middle, notch) + notch / 2.0,
        )));
    }
    Outline::Path {
        steps,
        is_closed: true,
    }
}

pub(super) fn closed(points: &[Point]) -> Outline {
    Outline::Path {
        steps: points.iter().map(|&p| line_to(p)).collect(),
        is_closed: true,
    }
}

pub(super) fn open(points: &[Point]) -> Outline {
    Outline::Path {
        steps: points.iter().map(|&p| line_to(p)).collect(),
        is_closed: false,
    }
}

/// The outline as points, curves as short lines.
pub(super) fn polygon(outline: &Outline) -> Vec<Point> {
    let frame = match outline {
        Outline::Path { steps, .. } => {
            let mut out: Vec<Point> = steps.first().map(|s| s[2]).into_iter().collect();
            for [a, b, end] in steps.iter().skip(1) {
                let from = out[out.len() - 1];
                if a == end && b == end {
                    out.push(*end);
                    continue;
                }
                out.extend((1..=8).map(|i| {
                    let t = i as f64 / 8.0;
                    (
                        cubic(from.0, a.0, b.0, end.0, t),
                        cubic(from.1, a.1, b.1, end.1, t),
                    )
                }));
            }
            return out;
        }
        Outline::Rounded { frame, .. } => *frame,
        Outline::Oval(f) => {
            let (cx, cy) = (f.x + f.width / 2.0, f.y + f.height / 2.0);
            return (0..48)
                .map(|i| {
                    let (s, c) = (i as f64 / 48.0 * std::f64::consts::TAU).sin_cos();
                    (cx + f.width / 2.0 * c, cy + f.height / 2.0 * s)
                })
                .collect();
        }
    };
    let (r, b) = (frame.x + frame.width, frame.y + frame.height);
    vec![(frame.x, frame.y), (r, frame.y), (r, b), (frame.x, b)]
}

/// The outline as the steps of a closed path, like those of an icon: two handles and the end of each, the start first.
pub fn steps_of(outline: &Outline) -> Vec<[Point; 3]> {
    let (f, radius) = match outline {
        Outline::Path { steps, .. } => return steps.clone(),
        Outline::Rounded { frame, radius } => (frame, (*radius, *radius)),
        Outline::Oval(frame) => (frame, (frame.width / 2.0, frame.height / 2.0)),
    };
    let (right, bottom) = (f.x + f.width - radius.0, f.y + f.height - radius.1);
    let (left, top) = (f.x + radius.0, f.y + radius.1);
    let mut steps = vec![line_to((left, f.y))];
    for (n, corner) in [(right, top), (right, bottom), (left, bottom), (left, top)]
        .into_iter()
        .enumerate()
    {
        let at = |p: Point| (corner.0 + p.0 * radius.0, corner.1 + p.1 * radius.1);
        let from = 90.0 * n as f64;
        steps.push(line_to(at(polar((0.0, 0.0), 1.0, from))));
        if radius.0 > 0.0 {
            steps.extend(arc((0.0, 0.0), 1.0, from, from + 90.0).map(|step| step.map(at)));
        }
    }
    steps.dedup_by(|a, b| (a[2].0 - b[2].0).hypot(a[2].1 - b[2].1) < 1e-6);
    steps
}

/// Whether a point lies inside the outline.
pub fn holds(outline: &Outline, p: Point) -> bool {
    is_in(&polygon(outline), p)
}

fn cubic(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let u = 1.0 - t;
    u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
}

/// Around the whole outline, as PowerPoint measures the shape.
pub fn frame_of(outline: &Outline) -> Frame {
    let steps = match outline {
        Outline::Rounded { frame, .. } | Outline::Oval(frame) => return *frame,
        Outline::Path { steps, .. } => steps,
    };
    let range = |axis: fn(Point) -> f64| {
        let mut from = steps.first().map_or(0.0, |s| axis(s[2]));
        let (mut low, mut high) = (from, from);
        for [a, b, end] in steps.iter().skip(1) {
            let (p1, p2, p3) = (axis(*a), axis(*b), axis(*end));
            // Where the curve turns around: the roots of its slope.
            let (qa, qb, qc) = (
                -from + 3.0 * p1 - 3.0 * p2 + p3,
                2.0 * (from - 2.0 * p1 + p2),
                p1 - from,
            );
            let root = (qb * qb - 4.0 * qa * qc).max(0.0).sqrt();
            let turns = if qa.abs() < 1e-9 {
                [-qc / qb, -1.0]
            } else {
                [(-qb + root) / (2.0 * qa), (-qb - root) / (2.0 * qa)]
            };
            let values = turns
                .into_iter()
                .filter(|t| *t > 0.0 && *t < 1.0)
                .map(|t| cubic(from, p1, p2, p3, t));
            for v in values.chain([p3]) {
                (low, high) = (low.min(v), high.max(v));
            }
            from = p3;
        }
        (low, high - low)
    };
    let ((x, width), (y, height)) = (range(|p| p.0), range(|p| p.1));
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// White or dark, whichever reads better on the fill; black where neither does well enough.
pub(super) fn on(fill: u32) -> u32 {
    let rgb = pick_contrast_text_rgb(fill);
    if contrast_ratio(rgb, fill) >= 4.5 {
        rgb
    } else {
        0
    }
}

/// The colors of the theme that can be told apart from grey and from the slide.
pub(super) fn hues(style: &Style, ground: u32) -> Vec<u32> {
    let mut out: Vec<u32> = style
        .series
        .iter()
        .copied()
        .filter(|&c| icons::chroma(c) >= 40 && contrast_ratio(c, ground) >= least_on(ground))
        .collect();
    if out.is_empty() {
        out.push(readable_on(style.accent, ground));
    }
    out
}

/// Widths of ' ' to '~' in Aptos.ttf, thousandths of an em; '&', '/', 'M' and '|' are Calibri's, which is wider there.
#[rustfmt::skip]
const APTOS: [u16; 95] = [
    203, 293, 370, 537, 534, 826, 682, 210, 293, 293, 457, 534, 286, 340, 286, 386, // space to /
    534, 534, 534, 534, 534, 534, 534, 534, 534, 534, 286, 286, 534, 534, 534, 501, // 0 to ?
    895, 589, 604, 692, 686, 556, 524, 709, 707, 260, 331, 568, 500, 855, 706, 732, // @ to O
    577, 732, 606, 566, 479, 681, 585, 892, 553, 540, 516, 294, 339, 294, 534, 460, // P to _
    552, 531, 561, 525, 561, 527, 301, 484, 551, 239, 239, 487, 260, 853, 551, 552, // ` to o
    561, 561, 334, 486, 323, 559, 452, 721, 442, 452, 438, 294, 460, 294, 534,      // p to ~
];

fn letter_width(c: char) -> u16 {
    let c = match c {
        'à'..='å' => 'a',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'À'..='Å' => 'A',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ò'..='Ö' | 'Ø' => 'O',
        'Ù'..='Ü' => 'U',
        'ç' => 'c',
        'ñ' => 'n',
        'Ç' => 'C',
        'Ñ' => 'N',
        _ => c,
    };
    match c {
        ' '..='~' => APTOS[c as usize - ' ' as usize],
        '‘' | '’' => 270,
        '“' | '”' => 453,
        '—' => 920,
        '…' => 818,
        // Chinese, Japanese and Korean.
        '\u{2e80}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ff60}' => 1000,
        _ => 650,
    }
}

/// With a little to spare, as PowerPoint rounds; strong is Aptos SemiBold.
pub(super) fn width_of(text: &str, size_pt: f64, is_strong: bool) -> f64 {
    let em: f64 = text
        .chars()
        .map(|c| f64::from(letter_width(c)))
        .sum::<f64>()
        / 1000.0;
    em * size_pt * 1.02 * if is_strong { 1.04 } else { 1.0 }
}

/// Greedy lines, as PowerPoint breaks them. A word wider than the room is cut.
pub(super) fn wrap(text: &str, size_pt: f64, is_strong: bool, width: f64) -> Vec<String> {
    let fits = |line: &str| width_of(line, size_pt, is_strong) <= width + 0.01;
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&longer) {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if !fits(&line) && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

pub fn height_of(paragraphs: &[Paragraph], width: f64) -> f64 {
    paragraphs
        .iter()
        .map(|p| wrap(&p.text, p.size_pt, p.is_strong, width).len() as f64 * p.size_pt * 1.2)
        .sum()
}

/// The top of each line of a text on the slide, and what it says.
pub fn lines_of(text: &Text) -> Vec<(f64, String, &Paragraph)> {
    let room = text.room;
    let free = room.height - height_of(&text.paragraphs, room.width);
    let mut y = room.y
        + match text.stand {
            Stand::Top => 0.0,
            Stand::Middle => free / 2.0,
            Stand::Bottom => free,
        };
    let mut lines = Vec::new();
    for p in &text.paragraphs {
        for line in wrap(&p.text, p.size_pt, p.is_strong, room.width) {
            lines.push((y, line, p));
            y += p.size_pt * 1.2;
        }
    }
    lines
}

pub(super) fn longest_word(paragraphs: &[Paragraph]) -> f64 {
    let words = paragraphs.iter().flat_map(|p| {
        p.text
            .split_whitespace()
            .map(|w| width_of(w, p.size_pt, p.is_strong))
    });
    words.fold(0.0, f64::max)
}

/// A piece of a ring that has to hold an upright text: between two radii and two angles.
pub(super) struct Sector {
    pub center: Point,
    pub inner: f64,
    pub outer: f64,
    pub from: f64,
    pub to: f64,
    /// Nothing of the text above the first or below the second height.
    pub between: (f64, f64),
}

impl Sector {
    fn holds(&self, frame: Frame) -> bool {
        if frame.y < self.between.0 || frame.y + frame.height > self.between.1 {
            return false;
        }
        let (cx, cy) = self.center;
        let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
        let (mid, half) = ((self.from + self.to) / 2.0, (self.to - self.from) / 2.0);
        let corners = [
            (frame.x, frame.y),
            (right, frame.y),
            (right, bottom),
            (frame.x, bottom),
        ];
        let inside = corners.iter().all(|&(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            let degrees = dx.atan2(-dy).to_degrees();
            let off = (degrees - mid + 540.0).rem_euclid(360.0) - 180.0;
            dx.hypot(dy) <= self.outer && (half >= 180.0 || off.abs() <= half)
        });
        inside
            && (cx.clamp(frame.x, right) - cx).hypot(cy.clamp(frame.y, bottom) - cy) >= self.inner
    }

    /// The widest upright room, at least `least` wide and as high as `high` says for its width, as near to the radius
    /// `ideal` as it goes.
    pub fn room(&self, least: f64, high: impl Fn(f64) -> f64, ideal: f64) -> Option<Frame> {
        let mid = (self.from + self.to) / 2.0;
        let steps = ((self.outer - self.inner) / 4.0).ceil() as i32;
        let radii = (0..=steps * 2)
            .map(|i| ideal + f64::from((i + 1) / 2) * 4.0 * if i % 2 == 0 { 1.0 } else { -1.0 });
        let radii: Vec<f64> = radii
            .filter(|r| *r >= self.inner && *r <= self.outer)
            .collect();
        let mut width = 2.0 * self.outer;
        while width >= least {
            let height = high(width);
            for &radius in &radii {
                let c = polar(self.center, radius, mid);
                // A little air around the room, less in a thin ring.
                let air = ((self.outer - self.inner) / 12.0).min(3.0);
                let around = Frame {
                    x: c.0 - width / 2.0 - air,
                    y: c.1 - height / 2.0 - air * 0.7,
                    width: width + 2.0 * air,
                    height: height + 1.4 * air,
                };
                if self.holds(around) {
                    return Some(Frame {
                        x: c.0 - width / 2.0,
                        y: c.1 - height / 2.0 - 1.0,
                        width,
                        height: height + 2.0,
                    });
                }
            }
            // The narrowest one is tried too.
            width = if width > least {
                (width - 4.0).max(least)
            } else {
                0.0
            };
        }
        None
    }
}

/// A text without a shape of its own around it.
pub(super) fn label(
    name: String,
    row: Option<usize>,
    room: Frame,
    side: Side,
    turn: f64,
    paragraphs: Vec<Paragraph>,
) -> Spot {
    let text = Text {
        paragraphs,
        room,
        side,
        stand: Stand::Middle,
    };
    Spot {
        name,
        row,
        role: Role::Words,
        own: text.paragraphs.first().map_or(0, |p| p.rgb),
        state: State::Usual,
        outline: Outline::Rounded {
            frame: room,
            radius: 0.0,
        },
        fill: None,
        line: None,
        turn,
        joint: None,
        gradient: None,
        text: Some(text),
    }
}

/// PowerPoint gives a free form no room for words, so they stand on a plain frame right above it. The frame has the name
/// in the plan, by which a text typed on the slide is found.
// lean: a turned form would need its words turned around its own middle; no figure has one with words.
pub(super) fn words_apart(spots: Vec<Spot>) -> Vec<Spot> {
    let mut out = Vec::with_capacity(spots.len());
    for mut spot in spots {
        let text = match spot.outline {
            Outline::Path { .. } => spot.text.take(),
            _ => None,
        };
        let words = text.map(|text| Spot {
            role: Role::Words,
            own: text.paragraphs.first().map_or(0, |p| p.rgb),
            outline: Outline::Rounded {
                frame: text.room,
                radius: 0.0,
            },
            fill: None,
            line: None,
            joint: None,
            gradient: None,
            text: Some(text),
            ..spot.clone()
        });
        if words.is_some() {
            spot.name += " ground";
        }
        out.push(spot);
        out.extend(words);
    }
    out
}

/// A text that goes to the side of the figure, with a line to what it names.
pub(super) struct Entry {
    /// "Part 3": the shapes are "Part 3 text" and "Part 3 line".
    pub key: String,
    pub row: usize,
    pub angle: f64,
    /// The name first.
    pub paragraphs: Vec<Paragraph>,
    pub line_rgb: u32,
}

/// Across the dot where a line starts.
const DOT: f64 = 6.0;

/// From the edge of the figure to where a column of texts starts.
pub(super) const TO_TEXT: f64 = 28.0;

/// Sizes of the name and of the text under it, from the usual to the smallest.
const SIZES: [(f64, f64); 5] = [
    (13.0, 12.0),
    (12.0, 11.0),
    (11.0, 10.0),
    (10.0, 9.0),
    (9.0, 9.0),
];

const BETWEEN: f64 = 6.0;

/// Where the texts of one column start, in the order given: as near to where they are wanted as they can be without
/// touching. Each is wanted at a top and has a height.
fn stack(wanted: &[(f64, f64)], low: f64, high: f64, between: f64) -> Vec<f64> {
    // Neighbors that would touch move as one block, around the middle of where they want to be.
    let mut blocks: Vec<(usize, f64, f64, f64)> = Vec::new(); // count, sum of wanted tops of the block, height, top
    for &(top, height) in wanted {
        let mut block = (1, top, height, top);
        loop {
            block.3 = (block.1 / block.0 as f64).min(high - block.2).max(low);
            match blocks.last() {
                Some(last) if last.3 + last.2 + between > block.3 => {
                    let offset = last.2 + between;
                    block = (
                        last.0 + block.0,
                        last.1 + block.1 - offset * block.0 as f64,
                        offset + block.2,
                        0.0,
                    );
                    blocks.pop();
                }
                _ => break,
            }
        }
        blocks.push(block);
    }
    let mut at = wanted.iter();
    let mut tops = Vec::new();
    for (count, _, _, mut top) in blocks {
        for _ in 0..count {
            tops.push(top);
            top += at.next().map_or(0.0, |w| w.1) + between;
        }
    }
    tops
}

/// Two columns of texts beside a round figure, each at the height of what it names, and the lines to them.
/// `left` and `right` are the heights each column may use: top and bottom.
pub(super) fn columns(
    entries: Vec<Entry>,
    center: Point,
    radius: f64,
    width: f64,
    left: (f64, f64),
    right: (f64, f64),
    ground: u32,
) -> (Vec<Spot>, Vec<Spot>) {
    let (mut lines, mut dots, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    let is_right = |e: &Entry| {
        let (s, c) = e.angle.to_radians().sin_cos();
        s > 1e-6 || (s.abs() <= 1e-6 && c > 0.0)
    };
    let (mut on_right, mut on_left): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(is_right);
    let height = |e: &Entry| -polar((0.0, 0.0), 1.0, e.angle).1;
    on_right.sort_by(|a, b| height(b).total_cmp(&height(a)));
    on_left.sort_by(|a, b| height(b).total_cmp(&height(a)));
    let columns = [(on_left, -1.0, left), (on_right, 1.0, right)];
    let room = |e: &Entry| height_of(&e.paragraphs, width);
    let total = |list: &[Entry]| list.iter().map(|e| room(e) + BETWEEN).sum::<f64>() - BETWEEN;
    // All texts of a figure have one size, so the fullest column decides.
    let mut columns = columns.map(|(list, side, bounds)| (list, side, bounds));
    for (name_pt, text_pt) in SIZES {
        for (list, ..) in &mut columns {
            for e in list {
                for (i, p) in e.paragraphs.iter_mut().enumerate() {
                    p.size_pt = if i == 0 { name_pt } else { text_pt };
                }
            }
        }
        if columns
            .iter()
            .all(|(list, _, bounds)| total(list) <= bounds.1 - bounds.0)
        {
            break;
        }
    }
    for (mut list, side, (low, high)) in columns {
        // lean: a column that is too full even at 9 pt loses the texts under its names, the longest first, and then
        // lines of names. A slide with that much text needs another figure.
        while total(&list) > high - low {
            let longest = list.iter_mut().max_by_key(|e| {
                if e.paragraphs.len() > 1 {
                    room(e) as i64
                } else {
                    -1
                }
            });
            match longest {
                Some(e) if e.paragraphs.len() > 1 => {
                    e.paragraphs.pop();
                }
                _ => break,
            }
        }
        // What is left of a column that is still too full moves close together, and only then are lines cut short.
        let between = if total(&list) > high - low {
            1.0
        } else {
            BETWEEN
        };
        let each = (high - low + between) / list.len().max(1) as f64 - between;
        let is_full = list.iter().map(|e| room(e) + between).sum::<f64>() - between > high - low;
        let heights: Vec<f64> = list
            .iter()
            .map(|e| if is_full { room(e).min(each) } else { room(e) })
            .collect();
        let elbows: Vec<Point> = list
            .iter()
            .map(|e| polar(center, radius + 6.0, e.angle))
            .collect();
        // The line meets the name, not the middle of the text.
        let above = |e: &Entry| e.paragraphs.first().map_or(0.0, |p| p.size_pt * 0.6);
        let wanted: Vec<(f64, f64)> = list
            .iter()
            .zip(&elbows)
            .zip(&heights)
            .map(|((e, p), &h)| (p.1 - above(e), h))
            .collect();
        let tops = stack(&wanted, low, high, between);
        for (((e, elbow), top), height) in list.into_iter().zip(elbows).zip(tops).zip(heights) {
            let x = |out: f64| center.0 + side * (radius + out);
            let y = top + above(&e);
            let mut points = vec![
                polar(center, radius, e.angle),
                elbow,
                (x(10.0), elbow.1),
                (x(22.0), y),
                (x(TO_TEXT - 3.0), y),
            ];
            points.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
            lines.push(Spot {
                name: format!("{} line", e.key),
                row: Some(e.row),
                role: Role::Line,
                own: e.line_rgb,
                state: State::Usual,
                outline: open(&points),
                fill: None,
                line: Some(Line {
                    rgb: e.line_rgb,
                    weight_pt: 1.0,
                    is_dashed: false,
                    ends: [End::Plain; 2],
                    clear: 0.0,
                }),
                turn: 0.0,
                joint: None,
                gradient: None,
                text: None,
            });
            // PowerPoint's own dot at the end of a line is too small to be seen; the ring around it stands off any color.
            let at = polar(center, radius, e.angle);
            let frame = Frame {
                x: at.0 - DOT / 2.0,
                y: at.1 - DOT / 2.0,
                width: DOT,
                height: DOT,
            };
            dots.push(Spot {
                name: format!("{} dot", e.key),
                row: Some(e.row),
                role: Role::Mark,
                own: e.line_rgb,
                state: State::Usual,
                outline: Outline::Oval(frame),
                fill: Some(e.line_rgb),
                line: Some(Line {
                    rgb: ground,
                    weight_pt: 1.0,
                    is_dashed: false,
                    ends: [End::Plain; 2],
                    clear: 0.0,
                }),
                turn: 0.0,
                joint: None,
                gradient: None,
                text: None,
            });
            let frame = Frame {
                x: x(TO_TEXT) - if side < 0.0 { width } else { 0.0 },
                y: top,
                width,
                height,
            };
            let text_side = if side < 0.0 { Side::Right } else { Side::Left };
            let mut spot = label(
                format!("{} text", e.key),
                Some(e.row),
                frame,
                text_side,
                0.0,
                e.paragraphs,
            );
            if let Some(text) = &mut spot.text {
                text.stand = Stand::Top;
            }
            texts.push(spot);
        }
    }
    lines.extend(dots);
    (lines, texts)
}
