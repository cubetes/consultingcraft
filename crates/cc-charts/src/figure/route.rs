//! The route: stops on a line with their dates, evenly or at their real distance, and once forked into two ways.
//!
//! The fork lies in the list: what stands before the first heading is the common way, each of the two headings is a way.

use super::common::{filled, name_or, one_of, pick};
use super::draw::{closed, frame_of, height_of, hues, label, longest_word, open, width_of, wrap};
use super::edit::is_bullet;
use super::{
    Choice, Colors, End, Family, Figure, Frame, Hooks, Kind, Line, Outline, Paragraph, Point, Role,
    Row, Side, Source, Spot, Stand, State, USUAL,
};
use crate::palette::readable_on;
use crate::style::mix;
use chrono::{Datelike, NaiveDate};
use std::collections::BTreeMap;

pub(super) static ROUTE: Kind = Kind {
    name: "Route",
    columns: &["Date", "Name", "Text"],
    name_column: 1,
    part: "stop",
    levels: 1,
    parts: (2, 14),
    words: &[],
    start,
    choices,
    plan,
    hooks: Hooks {
        choose,
        add_group: |f, after| Some(f.fork_behind(after)),
        paste: |_, records| Some(pasted(records)),
        settle: |f, _, at| f.settle_ways(at),
        ..USUAL
    },
};

const DATE: usize = 0;
const NAME: usize = 1;
const TEXT: usize = 2;

const ABOVE: i32 = 0;
const BELOW: i32 = 1;
const IN_TURN: i32 = 2;

fn start() -> Figure {
    let rows = [
        ("Jan 2026", "Kick-off", "Goals and team agreed"),
        ("Mar 2026", "Diagnosis", "Where time and money go"),
        ("May 2026", "Design", "Target model and business case"),
        ("Jul 2026", "Pilot", "Two sites test the new way"),
        ("Oct 2026", "Rollout", "All sites, one wave a month"),
        ("Jan 2027", "Handover", "The line runs it on its own"),
    ];
    Figure {
        family: Family::Route,
        rows: rows
            .iter()
            .map(|&(date, name, text)| Row {
                cells: vec![date.into(), name.into(), text.into()],
                ..Row::default()
            })
            .collect(),
        choices: BTreeMap::new(),
        words: BTreeMap::new(),
    }
}

fn choices(f: &Figure, _: Colors) -> Vec<Choice> {
    let spacing = f.choice("spacing", 0);
    let mut out = vec![
        pick("spacing", "Distance", &["Even", "By date"], spacing),
        pick(
            "texts",
            "Texts",
            &["Above", "Below", "In turn"],
            f.choice("texts", IN_TURN),
        ),
    ];
    if spacing == 1 {
        out.push(pick("today", "Today", &["Off", "On"], f.choice("today", 0)));
    }
    let parts = f.parts();
    let stops = parts.iter().take(parts.len().saturating_sub(1)).enumerate();
    let stops = stops.map(|(n, &row)| name_or(f, row, NAME, format!("Stop {}", n + 1)));
    let first_way = f.rows.iter().position(|r| r.level > 0);
    let common = first_way.map_or(0, |at| parts.iter().filter(|&&row| row < at).count());
    out.push(one_of("fork", "Fork after", stops, common as i32));
    out
}

/// The fork is in the list, not among the stored choices.
fn choose(f: &mut Figure, id: &str, value: i32) -> Option<Result<(), String>> {
    let after = usize::try_from(value).ok().filter(|&v| v < f.parts().len());
    (id == "fork").then(|| match after {
        Some(after) => f.fork_after(after),
        None => Err("That cannot be chosen.".into()),
    })
}

/// The day a date stands for, read generously; a month, quarter, half or year stands for its first day.
pub(super) fn date_of(text: &str) -> Option<NaiveDate> {
    let words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(|w| w.trim_end_matches('.').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let number = |w: &str| w.parse::<u32>().ok();
    let year = |w: &str| {
        (w.len() == 4)
            .then(|| number(w))
            .flatten()
            .filter(|y| (1900..2200).contains(y))
            .map(|y| y as i32)
    };
    let month = |w: &str| {
        const MONTHS: [&str; 12] = [
            "january",
            "february",
            "march",
            "april",
            "may",
            "june",
            "july",
            "august",
            "september",
            "october",
            "november",
            "december",
        ];
        let at = MONTHS
            .iter()
            .position(|m| w.len() >= 3 && m.starts_with(w) || w == "sept" && *m == "september");
        at.map(|i| i as u32 + 1)
    };
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
    match words.as_slice() {
        [one] => {
            if let Some(y) = year(one) {
                return day(y, 1, 1);
            }
            let pieces: Vec<&str> = one.split(['-', '.', '/']).collect();
            let [a, b, c] = pieces.as_slice() else {
                return None;
            };
            match year(a) {
                Some(y) => day(y, number(b)?, number(c)?),
                None => day(year(c)?, number(b)?, number(a)?),
            }
        }
        [first, y] => {
            let y = year(y)?;
            let part = |letter, of: u32| {
                number(first.strip_prefix(letter)?).filter(|n| (1..=of).contains(n))
            };
            let m = month(first)
                .or_else(|| part('q', 4).map(|q| 3 * q - 2))
                .or_else(|| part('h', 2).map(|h| 6 * h - 5))?;
            day(y, m, 1)
        }
        [d, m, y] => day(year(y)?, month(m)?, number(d)?),
        _ => None,
    }
}

/// The rows of a pasted table: date, name and text. Two columns are date and name when most of the first ones are dates.
pub(super) fn pasted(records: &[Vec<String>]) -> Vec<Row> {
    let columns = records
        .iter()
        .map(|r| r.iter().filter(|c| !c.trim().is_empty()).count())
        .max()
        .unwrap_or(0);
    let cell = |r: &[String], i: usize| r.get(i).map_or("", |c| c.trim()).to_string();
    let dates = records
        .iter()
        .filter(|r| date_of(&cell(r, 0)).is_some())
        .count();
    let has_dates = columns >= 3 || (columns == 2 && 2 * dates > records.len());
    records
        .iter()
        .map(|r| {
            let cells = if has_dates {
                [cell(r, 0), cell(r, 1), cell(r, 2)]
            } else {
                // A list from Word brings its bullets along, as words of their own or as cells of their own.
                let mut left = r.iter().map(|c| c.trim());
                let mut name = left.find(|c| !c.is_empty() && !is_bullet(c)).unwrap_or("");
                if let Some((mark, rest)) = name.split_once(' ') {
                    if is_bullet(mark) {
                        name = rest.trim();
                    }
                }
                let rest: Vec<&str> = left.filter(|c| !c.is_empty()).collect();
                [String::new(), name.to_string(), rest.join("\n")]
            };
            Row {
                cells: cells.into(),
                ..Row::default()
            }
        })
        .collect()
}

impl Figure {
    /// The stops of the common way and of each of the two ways, by their rows.
    fn ways(&self) -> [Vec<usize>; 3] {
        let mut out = [Vec::new(), Vec::new(), Vec::new()];
        let mut way = 0;
        for (i, row) in self.rows.iter().enumerate() {
            if row.level > 0 {
                way = (way + 1).min(2);
            } else {
                out[way].push(i);
            }
        }
        out
    }

    fn headings(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].level > 0)
            .collect()
    }

    /// Splits the route behind its `after`th stop, or moves the split there; 0 makes it one way again.
    pub(super) fn fork_after(&mut self, after: usize) -> Result<(), String> {
        let heads: Vec<Row> = self.rows.iter().filter(|r| r.level > 0).cloned().collect();
        let second = self.ways()[2].len();
        let mut next = self.clone();
        next.rows.retain(|r| r.level == 0);
        if after == 0 {
            *self = next;
            return Ok(());
        }
        let stops = next.rows.len();
        let mut second = second.min(stops.saturating_sub(after + 1));
        if second == 0 {
            next.room_for_a_part()?;
            let new = next.row(0, next.new_name());
            next.rows.push(new);
            second = 1;
        }
        let head = |i: usize, name: &str| {
            heads
                .get(i)
                .cloned()
                .unwrap_or_else(|| next.row(1, name.into()))
        };
        let (first_head, second_head) = (head(0, "First way"), head(1, "Second way"));
        let at = next.rows.len() - second;
        next.rows.insert(at, second_head);
        next.rows.insert(after, first_head);
        *self = next;
        Ok(())
    }

    /// "+ Group": a fork behind the stop that is selected. Gives the row of the first way.
    pub(super) fn fork_behind(&mut self, after: Option<usize>) -> Result<usize, String> {
        if self.rows.iter().any(|r| r.level > 0) {
            return Err("A route splits once. Choose where under \"Fork after\".".into());
        }
        let last = self.rows.len().saturating_sub(1);
        let after = after.map_or(last, |row| row + 1).clamp(1, last.max(1));
        self.fork_after(after)?;
        Ok(after)
    }

    /// A route has two ways or none, and a common stop in front of them. Gives where the row `at` went.
    pub(super) fn settle_ways(&mut self, at: usize) -> usize {
        let heads = self.headings();
        let [common, first, second] = self.ways();
        if heads.len() == 2 && common.is_empty() {
            // The first stop of a way that can spare one leads up to the fork.
            let spare = [&first, &second].into_iter().find(|way| way.len() > 1);
            if let Some(&from) = spare.and_then(|way| way.first()) {
                let row = self.rows.remove(from);
                self.rows.insert(0, row);
                return at;
            }
        }
        if heads.is_empty() || (heads.len() == 2 && !common.is_empty()) {
            return at;
        }
        self.rows.retain(|r| r.level == 0);
        at - heads.iter().filter(|&&h| h < at).count()
    }
}

/// Days of the stops of one path, those without a date between their neighbors, at the ends one usual step further.
fn filled_in(known: &[Option<f64>], step: f64) -> Vec<f64> {
    let dated: Vec<(usize, f64)> = known
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.map(|d| (i, d)))
        .collect();
    (0..known.len())
        .map(|i| {
            let before = dated.iter().rev().find(|d| d.0 <= i);
            let after = dated.iter().find(|d| d.0 >= i);
            match (before, after) {
                (Some(a), Some(b)) if a.0 == b.0 => a.1,
                (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (i - a.0) as f64 / (b.0 - a.0) as f64,
                (Some(a), None) => a.1 + step * (i - a.0) as f64,
                (None, Some(b)) => b.1 - step * (b.0 - i) as f64,
                (None, None) => step * i as f64,
            }
        })
        .collect()
}

/// Moves positions apart until none is closer than `gap` to the next, all between `low` and `high`, in their order.
fn spread(x: &mut [f64], low: f64, high: f64, gap: f64) {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let gap = gap.min((high - low) / (x.len().max(2) - 1) as f64);
    let mut least = low;
    for &i in &order {
        x[i] = x[i].max(least);
        least = x[i] + gap;
    }
    let mut most = high;
    for &i in order.iter().rev() {
        x[i] = x[i].min(most);
        most = x[i] - gap;
    }
}

/// Where the stops of the three ways stand, from left to right, and where the common way ends.
struct Places {
    x: [Vec<f64>; 3],
    split: f64,
    /// Days and places of the dated stops, when they stand by date.
    dated: Vec<(f64, f64)>,
}

/// `bend` is the room the curves of a fork take; 0 without one.
fn places(
    f: &Figure,
    ways: &[Vec<usize>; 3],
    left: f64,
    right: f64,
    bend: f64,
    gap: f64,
) -> Places {
    let [common, first, second] = ways;
    let (c, m) = (common.len(), first.len().max(second.len()));
    let day = |&row: &usize| date_of(f.cell(row, DATE)).map(|d| f64::from(d.num_days_from_ce()));
    let known: Vec<f64> = ways.iter().flatten().filter_map(day).collect();
    let least = known.iter().copied().fold(f64::MAX, f64::min);
    let most = known.iter().copied().fold(f64::MIN, f64::max);
    if f.choice("spacing", 0) != 1 || most <= least {
        let slots = (c + m).max(2) as f64;
        let mut step = (right - left) / (slots - 1.0);
        let mut lead = step.max(bend);
        if m > 0 && step < bend {
            step = (right - left - bend) / (slots - 2.0).max(1.0);
            lead = bend;
        }
        // Without a common stop the fork is at the very start.
        if c == 0 {
            lead = bend;
            step = (right - left - bend) / (m.max(2) - 1) as f64;
        }
        let split = left + step * c.saturating_sub(1) as f64;
        let way = |count: usize| (0..count).map(|j| split + lead + step * j as f64).collect();
        return Places {
            x: [
                (0..c).map(|i| left + step * i as f64).collect(),
                way(first.len()),
                way(second.len()),
            ],
            split,
            dated: Vec::new(),
        };
    }
    let step = (most - least) / (known.len() - 1) as f64;
    // The days of a way follow on those of the common way.
    let days: [Vec<f64>; 2] = [first, second].map(|way| {
        let path: Vec<Option<f64>> = common.iter().chain(way).map(day).collect();
        filled_in(&path, step)
    });
    // A stop without a date can reach past the first or last dated one.
    let all = days.iter().flatten().copied();
    let (low, high) = all.fold((least, most), |(a, b), d| (a.min(d), b.max(d)));
    let (least, most) = (low, high);
    let at = |d: f64| left + (d - least) / (most - least) * (right - left);
    let mut x = [
        days[0][..c].iter().map(|&d| at(d)).collect::<Vec<_>>(),
        days[0][c..].iter().map(|&d| at(d)).collect(),
        days[1][c..].iter().map(|&d| at(d)).collect(),
    ];
    let room = if m > 0 {
        bend + gap * (m - 1) as f64
    } else {
        0.0
    };
    spread(&mut x[0], left, right - room, gap);
    let split = x[0].iter().copied().fold(left, f64::max);
    for way in &mut x[1..] {
        spread(way, split + bend, right, gap);
    }
    let rows = common.iter().chain(first).chain(second);
    let dated = rows
        .zip(x.iter().flatten())
        .filter_map(|(row, &x)| day(row).map(|d| (d, x)))
        .collect();
    Places { x, split, dated }
}

/// Where a day lies on the route, between the stops around it. Nothing outside of the route.
fn place_of(day: f64, dated: &[(f64, f64)]) -> Option<f64> {
    let mut points = dated.to_vec();
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut far = f64::MIN;
    for p in &mut points {
        far = far.max(p.1);
        p.1 = far;
    }
    points.windows(2).find_map(|w| {
        let ((a, from), (b, to)) = (w[0], w[1]);
        (day >= a && day <= b && b > a).then(|| from + (to - from) * (day - a) / (b - a))
    })
}

/// A stop as it is laid out.
struct Stop {
    row: usize,
    /// Its number in the list, from 1.
    number: usize,
    x: f64,
    line: f64,
    is_up: bool,
    way: usize,
    rgb: u32,
}

/// Sizes of the name and of the text under it, from the usual to the smallest.
const SIZES: [(f64, f64); 5] = [
    (13.0, 12.0),
    (12.0, 11.0),
    (11.0, 10.0),
    (10.0, 9.0),
    (9.0, 9.0),
];

/// The widest a text gets.
const WIDEST: f64 = 176.0;
/// Between two texts side by side, and one above the other.
const BETWEEN: f64 = 8.0;
const STACKED: f64 = 5.0;
/// Nearer than this to a stop, the line of today is the day of that stop.
const ON_IT: f64 = 5.0;

/// The texts on one side of one line, which make room for each other.
struct Group {
    /// The stops, from left to right.
    stops: Vec<usize>,
    low: f64,
    high: f64,
    /// From the line to the edge of the area.
    space: f64,
    /// From the line to the first texts.
    near: f64,
}

/// A text block: where it stands, and how far from its line.
#[derive(Clone, Copy)]
struct Block {
    stop: usize,
    frame: Frame,
    off: f64,
}

/// The blocks of one side on `tiers` heights, taken in turn from left to right, and whether all of them fit.
/// `walls` are lines that run through all heights.
fn blocks(
    group: &Group,
    stops: &[Stop],
    texts: &[Vec<Paragraph>],
    tiers: usize,
    walls: &[f64],
    lines_most: usize,
) -> (Vec<Block>, bool) {
    let list: Vec<usize> = group
        .stops
        .iter()
        .copied()
        .filter(|&s| !texts[s].is_empty())
        .collect();
    let mut fits = true;
    let mut sized: Vec<(usize, f64, f64, f64, usize)> = Vec::new(); // stop, left, width, height, tier
    for (i, &s) in list.iter().enumerate() {
        let (x, tier) = (stops[s].x, i % tiers);
        let (mut low, mut high) = (group.low, group.high);
        for (j, &other) in list.iter().enumerate() {
            let there = stops[other].x;
            // A text on the same height takes half of the way; the line to a higher one passes through this height.
            let keep = match (j % tiers).cmp(&tier) {
                _ if j == i => continue,
                std::cmp::Ordering::Equal => {
                    (x + there) / 2.0 + BETWEEN / 2.0 * (x - there).signum()
                }
                std::cmp::Ordering::Greater => there + 5.0 * (x - there).signum(),
                std::cmp::Ordering::Less => continue,
            };
            if j < i {
                low = low.max(keep);
            } else {
                high = high.min(keep);
            }
        }
        // A text stands to one side of such a line, unless the stop itself is too near to it.
        for &wall in walls {
            let (from, to) = if wall < x {
                (low.max(wall + 4.0), high)
            } else {
                (low, high.min(wall - 4.0))
            };
            // Where little would be left, the line of today ends at this text instead.
            if (x - wall).abs() >= ON_IT && to - from >= 56.0 {
                (low, high) = (from, to);
            }
        }
        let free = (high - low).max(1.0);
        let centered = 2.0 * (x - low).min(high - x);
        let mut width = if centered >= 96.0 { centered } else { free }.min(WIDEST);
        let paragraphs = &texts[s];
        // No narrower than its number of lines needs, so that no word is left alone on the last one.
        let tall = height_of(paragraphs, width);
        let least = longest_word(paragraphs) + 1.0;
        while width - 4.0 >= least && height_of(paragraphs, width - 4.0) <= tall {
            width -= 4.0;
        }
        width = (width + 4.0).min(free.min(WIDEST));
        let left = (x - width / 2.0).clamp(low, (high - width).max(low));
        let height = height_of(paragraphs, width);
        fits &= width >= longest_word(paragraphs) + 1.0
            && paragraphs
                .iter()
                .all(|p| wrap(&p.text, p.size_pt, p.is_strong, width).len() <= lines_most);
        sized.push((s, left, width, height, tier));
    }
    let mut off = vec![group.near; tiers + 1];
    for t in 0..tiers {
        let tallest = sized
            .iter()
            .filter(|b| b.4 == t)
            .map(|b| b.3)
            .fold(0.0, f64::max);
        off[t + 1] = off[t] + tallest + STACKED;
    }
    let out = sized
        .into_iter()
        .map(|(s, left, width, height, tier)| {
            let stop = &stops[s];
            fits &= off[tier] + height <= group.space + 0.01;
            // lean: a side too full even at 9 pt has its texts cut short by their rooms. A route with that much text
            // needs fewer stops.
            let off = off[tier].min(group.space - 12.0).max(group.near);
            let height = height.min(group.space - off).max(1.0);
            let top = if stop.is_up {
                stop.line - off - height
            } else {
                stop.line + off
            };
            Block {
                stop: s,
                off,
                frame: Frame {
                    x: left,
                    y: top,
                    width,
                    height,
                },
            }
        })
        .collect();
    (out, fits)
}

fn overlaps(a: Frame, b: Frame, gap: f64) -> bool {
    a.x < b.x + b.width + gap
        && b.x < a.x + a.width + gap
        && a.y < b.y + b.height
        && b.y < a.y + a.height
}

fn stroke(name: String, row: Option<usize>, outline: Outline, rgb: u32, weight_pt: f64) -> Spot {
    Spot {
        name,
        row,
        role: Role::Line,
        own: rgb,
        state: State::Usual,
        outline,
        fill: None,
        line: Some(Line {
            rgb,
            weight_pt,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        }),
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    }
}

fn disc(at: Point, across: f64) -> Outline {
    Outline::Oval(Frame {
        x: at.0 - across / 2.0,
        y: at.1 - across / 2.0,
        width: across,
        height: across,
    })
}

fn plan(f: &Figure, area: Frame, colors: Colors) -> Vec<Spot> {
    plan_on(f, area, colors, chrono::Local::now().date_naive())
}

pub(super) fn plan_on(f: &Figure, area: Frame, colors: Colors, today: NaiveDate) -> Vec<Spot> {
    let ground = colors.ground;
    let style = colors.style;
    let ink = readable_on(style.ink, ground);
    let soft = readable_on(style.soft, ground);
    let hues: Vec<u32> = hues(style, ground)
        .into_iter()
        .map(|hue| readable_on(hue, ground))
        .collect();
    let ways = f.ways();
    let heads = f.headings();
    let is_forked = !ways[1].is_empty() || !ways[2].is_empty();
    let way_rgb = [hues[0], hues[1 % hues.len()], hues[2 % hues.len()]];
    let texts = f.choice("texts", IN_TURN);
    let is_small = area.height < 300.0 || area.width < 500.0;
    let marker = if is_small { 11.0 } else { 14.0 };
    let (bottom, right_edge) = (area.y + area.height, area.x + area.width);

    // The lines: in the middle, or out of the way of texts that all stand on one side.
    let middle = area.y
        + area.height
            * match texts {
                ABOVE if !is_forked => 0.76,
                BELOW if !is_forked => 0.24,
                _ => 0.5,
            };
    let apart = (area.height * 0.13).clamp(32.0, 56.0);
    let line_of = |way: usize| match way {
        1 => middle - apart,
        2 => middle + apart,
        _ => middle,
    };

    // Across.
    let way_name = |way: usize| {
        heads
            .get(way)
            .map_or(String::new(), |&h| f.cell(h, NAME).replace('\n', " "))
    };
    let name_width = if is_forked {
        let widest = (0..2)
            .map(|w| width_of(&way_name(w), 13.0, true))
            .fold(0.0, f64::max);
        (widest + 4.0).min((area.width * 0.14).min(110.0))
    } else {
        0.0
    };
    let inset = (area.width / (2.0 * f.parts().len().max(2) as f64)).clamp(20.0, 76.0);
    // Behind the last stop: the arrow, and where a way ends, its name.
    let tail = if is_small { 24.0 } else { 36.0 };
    let left = area.x + inset;
    let right = right_edge - inset.max(tail + if is_forked { name_width + 6.0 } else { 0.0 });
    let bend = if is_forked {
        (apart * 1.8).clamp(44.0, 96.0)
    } else {
        0.0
    };
    let p = places(f, &ways, left, right, bend, marker + 5.0);

    // The stops, and the side of each one's text.
    let mut stops: Vec<Stop> = Vec::new();
    let parts = f.parts();
    for (way, rows) in ways.iter().enumerate() {
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by(|&a, &b| p.x[way][a].total_cmp(&p.x[way][b]));
        for (rank, i) in order.into_iter().enumerate() {
            let is_up = match way {
                1 => true,
                2 => false,
                _ => texts == ABOVE || (texts == IN_TURN && rank % 2 == 0),
            };
            let number = parts.iter().position(|&r| r == rows[i]).unwrap_or(0) + 1;
            stops.push(Stop {
                row: rows[i],
                number,
                x: p.x[way][i],
                line: line_of(way),
                is_up,
                way,
                rgb: way_rgb[way],
            });
        }
    }

    let today_x = (f.choice("spacing", 0) == 1 && f.choice("today", 0) == 1)
        .then(|| place_of(f64::from(today.num_days_from_ce()), &p.dated))
        .flatten();
    let walls: Vec<f64> = today_x.into_iter().collect();

    // Common texts end where the curves rise; those of the ways start behind them.
    let border = p.split + bend * 0.3;
    let mut groups = Vec::new();
    for (way, is_up) in [(0, true), (0, false), (1, true), (2, false)] {
        let list: Vec<usize> = (0..stops.len())
            .filter(|&s| stops[s].way == way && stops[s].is_up == is_up)
            .collect();
        if list.is_empty() {
            continue;
        }
        let line = line_of(way);
        groups.push(Group {
            stops: list,
            low: if way > 0 && !ways[0].is_empty() {
                border + BETWEEN
            } else {
                area.x
            },
            high: if way == 0 && is_forked {
                border
            } else {
                right_edge
            },
            space: if is_up { line - area.y } else { bottom - line },
            near: 0.0,
        });
    }

    // The names of the ways, behind their ends: one line, or two small ones, so that they stay level with the line.
    let way_names: Vec<(usize, usize, Paragraph, Frame)> = [1, 2]
        .into_iter()
        .filter_map(|way| {
            let row = *heads.get(way - 1)?;
            let words = way_name(way - 1);
            let x = right + tail * 0.74 + 5.0;
            let width = right_edge - x;
            let paragraph = |size_pt: f64| Paragraph {
                text: words.clone(),
                size_pt,
                rgb: way_rgb[way],
                is_strong: true,
                source: Some(Source::Cell(row, NAME)),
            };
            let fits = |&s: &f64| {
                let p = [paragraph(s)];
                longest_word(&p) <= width && height_of(&p, width) <= marker + 12.0
            };
            let size = SIZES.iter().map(|s| s.0).find(fits).unwrap_or(9.0);
            let paragraph = paragraph(size);
            let high = height_of(std::slice::from_ref(&paragraph), width).min(apart * 1.6);
            let room = Frame {
                x,
                y: line_of(way) - high / 2.0,
                width,
                height: high,
            };
            (is_forked && !words.is_empty()).then_some((way, row, paragraph, room))
        })
        .collect();

    // What stands in each block, and the date across the line from it where all dates find room there.
    let cell = |row: usize, column: usize, size_pt: f64, rgb: u32| -> Vec<Paragraph> {
        let lines = f.cell(row, column).split('\n').map(str::trim);
        lines
            .filter(|line| !line.is_empty())
            .map(|line| Paragraph {
                text: line.into(),
                size_pt,
                rgb,
                is_strong: column != TEXT,
                source: Some(Source::Cell(row, column)),
            })
            .collect()
    };
    let date_rooms = |size: f64| -> Option<Vec<Option<Frame>>> {
        let mut out: Vec<Option<Frame>> = vec![None; stops.len()];
        for (s, stop) in stops.iter().enumerate() {
            let paragraphs = cell(stop.row, DATE, size, stop.rgb);
            if paragraphs.is_empty() {
                continue;
            }
            let width = longest_word(&paragraphs).max(
                paragraphs
                    .iter()
                    .map(|p| width_of(&p.text, size, true))
                    .fold(0.0, f64::max),
            ) + 3.0;
            let mut x = (stop.x - width / 2.0).clamp(area.x, (right_edge - width).max(area.x));
            for &wall in &walls {
                if (stop.x - wall).abs() < ON_IT {
                    // The whole other side of the stop is then left to today.
                    return None;
                } else if wall > x - 2.0 && wall < x + width + 2.0 {
                    x = if wall < stop.x {
                        wall + 2.0
                    } else {
                        wall - 2.0 - width
                    };
                }
            }
            let height = paragraphs.len() as f64 * size * 1.2;
            let y = if stop.is_up {
                stop.line + marker / 2.0 + 3.0
            } else {
                stop.line - marker / 2.0 - 3.0 - height
            };
            let room = Frame {
                x,
                y,
                width,
                height,
            };
            // Not under the curves, and not through the line of today.
            let is_clear = !is_forked
                || if stop.way == 0 {
                    x + width <= border + 4.0
                } else {
                    ways[0].is_empty() || x >= p.split + bend * 0.7
                };
            // At the edge of the area or beside today a date moves over, but never off its marker.
            let is_off = x < area.x
                || x + width > right_edge
                || (x + width / 2.0 - stop.x).abs() > width / 2.0 - 3.0;
            // The lines to the texts of the other side run up through the dates.
            let is_crossed = stops.iter().any(|o| {
                o.way == stop.way && o.is_up != stop.is_up && o.x > x - 3.0 && o.x < x + width + 3.0
            });
            let on_name = way_names.iter().any(|w| overlaps(w.3, room, 2.0));
            if !is_clear
                || is_off
                || is_crossed
                || on_name
                || out.iter().flatten().any(|&o| overlaps(o, room, 7.0))
            {
                return None;
            }
            out[s] = Some(room);
        }
        Some(out)
    };

    let content = |size: (f64, f64), has_dates: bool| -> Vec<Vec<Paragraph>> {
        stops
            .iter()
            .map(|stop| {
                let mut out = Vec::new();
                if has_dates {
                    out.extend(cell(stop.row, DATE, size.0, stop.rgb));
                }
                out.extend(cell(stop.row, NAME, size.0, ink));
                out.extend(cell(stop.row, TEXT, size.1, soft));
                out
            })
            .collect()
    };
    // The first texts begin past the dates, or right at the markers where the dates stand with them.
    let set_near = |groups: &mut Vec<Group>, apart_pt: Option<f64>| {
        for g in groups {
            g.near = match apart_pt {
                Some(size) => marker / 2.0 + 3.0 + size * 1.2 + 6.0,
                None => marker / 2.0 + 7.0,
            };
        }
    };
    // With the blocks, the stops whose side is too full.
    let lay = |groups: &[Group], words: &[Vec<Paragraph>], lines_most: [usize; 5]| {
        let mut out = Vec::new();
        let mut full: Vec<usize> = Vec::new();
        for g in groups {
            let found = (1..=5)
                .map(|tiers| blocks(g, &stops, words, tiers, &walls, lines_most[tiers - 1]))
                .find(|(_, ok)| *ok);
            out.extend(
                found
                    .unwrap_or_else(|| {
                        full.extend(&g.stops);
                        blocks(g, &stops, words, 4, &walls, 99)
                    })
                    .0,
            );
        }
        (out, full)
    };
    let mut chosen = None;
    'sizes: for size in SIZES {
        for is_across in [true, false] {
            let dates = if is_across { date_rooms(size.0) } else { None };
            if is_across && dates.is_none() {
                continue;
            }
            set_near(&mut groups, dates.is_some().then_some(size.0));
            let words = content(size, dates.is_none());
            let (laid, full) = lay(&groups, &words, [2, 3, 5, 5, 5]);
            if full.is_empty() {
                chosen = Some((size, dates, words, laid));
                break 'sizes;
            }
        }
    }
    let (size, dates, words, laid) = match chosen {
        Some(c) => c,
        None => {
            // Too much even at 9 pt: the texts under the names go, the longest first, and then the dates.
            let size = SIZES[SIZES.len() - 1];
            set_near(&mut groups, None);
            let mut words = content(size, true);
            loop {
                let (laid, full) = lay(&groups, &words, [99; 5]);
                let is_of = |p: &Paragraph, column| matches!(p.source, Some(Source::Cell(_, c)) if c == column);
                let longest = [TEXT, DATE].into_iter().find_map(|column| {
                    let length = |w: &Vec<Paragraph>| w.iter().map(|p| p.text.len()).sum::<usize>();
                    full.iter()
                        .copied()
                        .filter(|&i| words[i].iter().any(|p| is_of(p, column)))
                        .max_by_key(|&i| length(&words[i]))
                        .map(|i| (i, column))
                });
                match longest {
                    Some((i, column)) => words[i].retain(|p| !is_of(p, column)),
                    _ => break (size, None, words, laid),
                }
            }
        }
    };

    let mut lines = Vec::new();
    let mut leaders = Vec::new();
    let mut marks = Vec::new();
    let mut names = Vec::new();

    // The line of the route: round at its start, an arrow at each end.
    let weight = if is_small { 4.0 } else { 5.0 };
    let start = (area.x + (inset - 28.0).max(3.0), middle);
    let end_x = right + tail * 0.4;
    let arrow = |name: &str, row: Option<usize>, y: f64, rgb: u32| {
        let long = tail * 0.34;
        let outline = closed(&[
            (end_x, y - weight * 1.3),
            (end_x + long, y),
            (end_x, y + weight * 1.3),
        ]);
        Spot {
            role: Role::Mark,
            ..filled(name.into(), row, outline, rgb)
        }
    };
    marks.push(Spot {
        role: Role::Mark,
        ..filled("Start".into(), None, disc(start, weight), way_rgb[0])
    });
    let road = |name: String, row: Option<usize>, outline: Outline, rgb: u32| Spot {
        role: Role::Road,
        ..stroke(name, row, outline, rgb, weight)
    };
    if is_forked {
        let from = (p.split + bend * 0.12, middle);
        let trunk = open(&[start, from]);
        lines.push(road("Route".into(), None, trunk, way_rgb[0]));
        for way in [1, 2] {
            let (y, rgb) = (line_of(way), way_rgb[way]);
            let to = (p.split + bend * 0.82, y);
            let handle = (to.0 - from.0) * 0.55;
            let outline = Outline::Path {
                steps: vec![
                    [from; 3],
                    [(from.0 + handle, from.1), (to.0 - handle, y), to],
                    [(end_x, y); 3],
                ],
                is_closed: false,
            };
            let row = heads.get(way - 1).copied();
            lines.push(road(format!("Way {way}"), row, outline, rgb));
            marks.push(arrow(&format!("Way {way} arrow"), row, y, rgb));
        }
    } else {
        let whole = open(&[start, (end_x, middle)]);
        lines.push(road("Route".into(), None, whole, way_rgb[0]));
        marks.push(arrow("Arrow", None, middle, way_rgb[0]));
    }

    for (way, row, paragraph, room) in way_names {
        names.push(label(
            format!("Way {way} name"),
            Some(row),
            room,
            Side::Left,
            0.0,
            vec![paragraph],
        ));
    }

    // Markers, dates and texts.
    for stop in &stops {
        let key = format!("Part {}", stop.number);
        let mut spot = filled(
            format!("{key} marker"),
            Some(stop.row),
            disc((stop.x, stop.line), marker),
            stop.rgb,
        );
        spot.role = Role::Mark;
        spot.line = Some(Line {
            rgb: ground,
            weight_pt: 2.0,
            is_dashed: false,
            ends: [End::Plain; 2],
            clear: 0.0,
        });
        marks.push(spot);
    }
    for (s, room) in dates.iter().flatten().enumerate() {
        if let Some(room) = *room {
            let stop = &stops[s];
            names.push(label(
                format!("Part {} date", stop.number),
                Some(stop.row),
                room,
                Side::Middle,
                0.0,
                cell(stop.row, DATE, size.0, stop.rgb),
            ));
        }
    }
    for block in &laid {
        let stop = &stops[block.stop];
        let way = if stop.is_up { -1.0 } else { 1.0 };
        if block.off > marker / 2.0 + 9.0 {
            let points = [
                (stop.x, stop.line + way * (marker / 2.0 + 1.0)),
                (stop.x, stop.line + way * (block.off - 2.0)),
            ];
            leaders.push(stroke(
                format!("Part {} line", stop.number),
                Some(stop.row),
                open(&points),
                mix(ground, stop.rgb, 55),
                1.0,
            ));
        }
        let mut spot = label(
            format!("Part {} name", stop.number),
            Some(stop.row),
            block.frame,
            Side::Middle,
            0.0,
            words[block.stop].clone(),
        );
        if let Some(text) = &mut spot.text {
            text.stand = if stop.is_up {
                Stand::Bottom
            } else {
                Stand::Top
            };
        }
        names.push(spot);
    }

    // Today: a dashed line from the route as far up and down as it is free, with its word at the far end.
    if let Some(x) = today_x {
        let taken: Vec<Frame> = names
            .iter()
            .filter_map(|s| s.text.as_ref())
            .map(|t| t.room)
            .collect();
        // Before the fork there is only the one line.
        let (top_line, bottom_line) = if is_forked && x > p.split {
            (line_of(1), line_of(2))
        } else {
            (middle, middle)
        };
        let word = Paragraph {
            text: "Today".into(),
            size_pt: size.0.min(11.0),
            rgb: soft,
            is_strong: false,
            source: None,
        };
        let width = width_of(&word.text, word.size_pt, false) + 4.0;
        let high = word.size_pt * 1.2;
        // No further than a little past the outermost text.
        let top = taken.iter().map(|f| f.y).fold(top_line, f64::min) - high - 2.0;
        let low = taken
            .iter()
            .map(|f| f.y + f.height)
            .fold(bottom_line, f64::max)
            + high
            + 2.0;
        let on_line = |f: &&Frame| f.x < x + 2.0 && f.x + f.width > x - 2.0;
        let up = taken
            .iter()
            .filter(on_line)
            .filter(|f| f.y < top_line)
            .map(|f| f.y + f.height + 2.0)
            .fold(top.max(area.y), f64::max)
            .min(top_line);
        let down = taken
            .iter()
            .filter(on_line)
            .filter(|f| f.y + f.height > bottom_line)
            .map(|f| f.y - 2.0)
            .fold(low.min(bottom), f64::min)
            .max(bottom_line);
        // Over the end of the line, or beside it, at the longer end first.
        let mut ends = [(up, true), (down - high, false)];
        if down - bottom_line > (top_line - up).min(48.0) && down - bottom_line > top_line - up {
            ends.reverse();
        }
        let found = ends
            .into_iter()
            .flat_map(|(y, is_above)| {
                [x - width / 2.0, x - width - 3.0, x + 3.0].map(|left| {
                    let room = Frame {
                        x: left.clamp(area.x, (right_edge - width).max(area.x)),
                        y,
                        width,
                        height: high,
                    };
                    (room, is_above)
                })
            })
            .find(|(room, _)| {
                let lines = [top_line, middle, bottom_line];
                // Nor on a line to a text.
                let is_crossed = leaders.iter().any(|l: &Spot| {
                    let f = frame_of(&l.outline);
                    f.x > room.x - 1.0
                        && f.x < room.x + room.width + 1.0
                        && f.y < room.y + room.height
                        && room.y < f.y + f.height
                });
                !is_crossed
                    && !taken.iter().any(|&t| overlaps(t, *room, 1.0))
                    && lines.iter().all(|&line| {
                        room.y + room.height <= line - marker / 2.0 || room.y >= line + marker / 2.0
                    })
            });
        // The word over the line takes its place from the line.
        let over = |is_above| {
            found.is_some_and(|(r, a)| a == is_above && r.x < x + 1.0 && r.x + r.width > x - 1.0)
        };
        let from = up + if over(true) { high + 1.0 } else { 0.0 };
        let to = down - if over(false) { high + 1.0 } else { 0.0 };
        let outline = open(&[(x, from), (x, to.max(from))]);
        let mut line = stroke("Today".into(), None, outline, soft, 1.0);
        if let Some(l) = &mut line.line {
            l.is_dashed = true;
        }
        lines.insert(0, line);
        if let Some((room, _)) = found {
            names.push(label(
                "Today words".into(),
                None,
                room,
                Side::Middle,
                0.0,
                vec![word],
            ));
        }
    }

    lines.extend(leaders);
    lines.extend(marks);
    lines.extend(names);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Look;

    #[test]
    fn narrow_route_frame_with_long_date_label_does_not_panic() {
        let mut fig = start();
        fig.rows[0].cells[DATE] = "15 January 2026 - Extended Milestone Date".into();
        fig.rows[1].cells[DATE] = "20 March 2026 - Another Very Long Date Label".into();
        fig.choices.insert("spacing".into(), 1);
        fig.choices.insert("today".into(), 1);
        let area = Frame {
            x: 10.0,
            y: 20.0,
            width: 24.0,
            height: 200.0,
        };
        let colors = Colors {
            style: Look::HOUSE.style(),
            ground: Look::HOUSE.style().ground,
        };
        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let spots = plan_on(&fig, area, colors, today);
        assert!(!spots.is_empty());
    }
}
