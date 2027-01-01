//! Boxes that line up by themselves: rows and columns with equal gaps, solved one axis at a time.
//!
//! When there is not enough room, gaps give way before minimum sizes, and minimum sizes before the slide margins.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// That of the title and the other slide parts, so that a grid as wide as the title stays flush with it.
pub const MARGIN: f64 = 44.0;
/// How far the tip of a chevron reaches.
pub const FLOW_TIP: f64 = 16.0;
/// Size of a symbol inside a box.
pub const SYMBOL: f64 = 20.0;
/// Of the round corners of a box in a theme.
pub const TILE_RADIUS: f64 = 14.0;
/// How far the cells of one row lie over each other: where the corner of one begins, that of the other has ended.
pub const TILE_OVERLAP: f64 = 2.0 * TILE_RADIUS;
const SYMBOL_GAP: f64 = 6.0;
/// PowerPoint rounds a little.
const TOLERANCE: f64 = 0.5;

/// One row or column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub want: f64,
    /// Smallest size its text fits in.
    pub need: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub want: f64,
    /// Negative for chevrons, whose tips reach into the next one, and for cells that hide each other's round corners.
    pub least: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Solved {
    /// Start and size of every track.
    pub spans: Vec<(f64, f64)>,
    /// Some track is smaller than its text needs.
    pub is_squeezed: bool,
}

/// Lays the tracks out one after the other from `start`, inside `limits`.
pub fn solve_axis(start: f64, tracks: &[Track], gap: Gap, limits: (f64, f64)) -> Solved {
    let room = (limits.1 - limits.0).max(0.0);
    let gaps = tracks.len().saturating_sub(1) as f64;
    let needs: Vec<f64> = tracks.iter().map(|t| t.need).collect();
    let needed: f64 = needs.iter().sum();
    let mut sizes: Vec<f64> = tracks.iter().map(|t| t.want.max(t.need)).collect();
    let mut gap_size = gap.want;
    let mut is_squeezed = false;
    if sizes.iter().sum::<f64>() + gaps * gap.want > room {
        if needed + gaps * gap.want <= room {
            sizes = capped(&sizes, &needs, room - gaps * gap.want);
        } else {
            sizes = needs;
            gap_size = if gaps > 0.0 { ((room - needed) / gaps).max(gap.least) } else { gap.least };
            let left = (room - gaps * gap_size).max(0.0);
            is_squeezed = needed > left;
            if is_squeezed && needed > 0.0 {
                sizes.iter_mut().for_each(|s| *s *= left / needed);
            }
        }
    }
    let length = sizes.iter().sum::<f64>() + gaps * gap_size;
    let mut at = start.min(limits.1 - length).max(limits.0);
    let spans = sizes
        .into_iter()
        .map(|size| {
            let span = (at, size);
            at += size + gap_size;
            span
        })
        .collect();
    Solved { spans, is_squeezed }
}

/// The largest tracks give way, down to one common size, until all of them fit into `room`.
/// The needs have to fit.
fn capped(sizes: &[f64], needs: &[f64], room: f64) -> Vec<f64> {
    let at_most = |level: f64| -> Vec<f64> { sizes.iter().zip(needs).map(|(s, n)| s.min(level).max(*n)).collect() };
    let (mut low, mut high) = (0.0, room);
    for _ in 0..60 {
        let level = (low + high) / 2.0;
        if at_most(level).iter().sum::<f64>() > room { high = level } else { low = level }
    }
    at_most(low)
}

/// What a shape of a grid carries in its tag. The first entry of a pair is horizontal, the second vertical.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub grid: String,
    pub kind: GridKind,
    /// Column and row.
    pub place: [usize; 2],
    /// Which of the symbols inside the box this is; `None` is the box itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// Size asked for. The text or the slide may force another.
    pub want: [f64; 2],
    /// Start and size as last laid out.
    pub at: [(f64, f64); 2],
    /// How many symbols the text of the box leaves room for.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub symbols: usize,
    /// The theme the box was painted in. Boxes from before the themes have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
}

impl Cell {
    /// From a tag. In a deck of somebody else it can say anything, and a layout is as large as the last place in it.
    pub fn read(json: &str) -> Option<Cell> {
        let cell: Cell = serde_json::from_str(json).ok()?;
        cell.place.iter().all(|&place| place < 10_000).then_some(cell)
    }

    /// Whether this is the box that symbol sits in.
    pub fn holds(&self, symbol: &Cell) -> bool {
        self.slot.is_none() && symbol.slot.is_some() && self.grid == symbol.grid && self.place == symbol.place
    }

    fn gap(&self, axis: usize) -> Gap {
        match (self.kind, &self.look) {
            (GridKind::Flow, _) => Gap { want: 5.0 - FLOW_TIP, least: -FLOW_TIP },
            (GridKind::Boxes, _) => Gap { want: 12.0, least: 0.0 },
            (GridKind::Table, None) => Gap { want: 0.0, least: 0.0 },
            // The cells of a row lie over each other's round corners, so that together they are one card.
            (GridKind::Table, Some(_)) if axis == 0 => Gap { want: -TILE_OVERLAP, least: -TILE_OVERLAP },
            (GridKind::Table, Some(_)) => Gap { want: 10.0, least: 0.0 },
        }
    }

    /// Left and right, top and bottom margin of the text.
    pub fn margins(&self) -> (f64, f64) {
        match (self.kind, &self.look) {
            (GridKind::Flow, _) => (4.0, 4.0),
            (GridKind::Boxes, None) => (10.0, 8.0),
            (GridKind::Boxes, Some(_)) => (16.0, 14.0),
            (GridKind::Table, None) => (6.0, 4.0),
            (GridKind::Table, Some(_)) => (24.0, 6.0),
        }
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridKind {
    Flow,
    Boxes,
    Table,
}

/// A shape on the slide: what its tag says, and where it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub id: u32,
    pub cell: Cell,
    pub now: [(f64, f64); 2],
}

impl GridKind {
    /// Whether all columns are as wide as each other.
    fn is_even(self, axis: usize) -> bool {
        axis == 0 && self != GridKind::Table
    }
}

/// Width that the symbols of a box take from its text.
pub fn symbol_room(count: usize) -> f64 {
    count as f64 * (SYMBOL + SYMBOL_GAP)
}

fn is_near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < TOLERANCE && (a[1] - b[1]).abs() < TOLERANCE
}

fn middle(span: (f64, f64)) -> f64 {
    span.0 + span.1 / 2.0
}

impl Live {
    /// How far it is from where the plugin put it.
    fn offset(&self) -> [f64; 2] {
        [0, 1].map(|axis| self.now[axis].0 - self.cell.at[axis].0)
    }

    fn is_resized(&self, axis: usize) -> bool {
        (self.now[axis].1 - self.cell.at[axis].1).abs() > TOLERANCE
    }
}

/// The grid each copy was given, by the grid in its tag and its shape.
pub type Names = BTreeMap<(String, u32), String>;

/// Gives copies PowerPoint made a grid of their own. Until the next edit they carry the tags of the original.
/// A copy is told by its common distance from the original, which is lost once PowerPoint changes some of its boxes.
/// So `known` keeps the names given, as long as the copy is there.
pub fn tell_copies_apart(all: &mut [Live], known: &mut Names) {
    let tagged: Vec<(String, u32)> = all.iter().map(|live| (live.cell.grid.clone(), live.id)).collect();
    for (live, tag) in all.iter_mut().zip(&tagged) {
        live.cell.grid = known.get(tag).unwrap_or(&tag.0).clone();
    }
    let mut grids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, live) in all.iter().enumerate() {
        grids.entry(live.cell.grid.clone()).or_default().push(i);
    }
    let key = |live: &Live| (live.cell.place, live.cell.slot);
    for (grid, mut members) in grids {
        if members.iter().map(|&i| key(&all[i])).collect::<BTreeSet<_>>().len() == members.len() {
            continue;
        }
        members.sort_by_key(|&i| all[i].id);
        let mut copies: Vec<Vec<usize>> = Vec::new();
        for i in members {
            let is_home = |copy: &&mut Vec<usize>| {
                is_near(all[copy[0]].offset(), all[i].offset()) && copy.iter().all(|&j| key(&all[j]) != key(&all[i]))
            };
            match copies.iter_mut().find(is_home) {
                Some(copy) => copy.push(i),
                None => copies.push(vec![i]),
            }
        }
        for copy in &copies[1..] {
            let name = format!("{grid}.{}", all[copy[0]].id);
            copy.iter().for_each(|&i| all[i].cell.grid = name.clone());
        }
    }
    *known = tagged.into_iter().zip(all.iter()).filter(|(tag, live)| tag.0 != live.cell.grid).map(|(tag, live)| (tag, live.cell.grid.clone())).collect();
}

/// The grids with a box that cannot be seen, because it is hidden or in a group. They wait until it is back: closing the
/// gap would put another box into its place. `away` holds what is together in one group.
/// Copies of boxes that are still in the grid do not count.
pub fn resting(seen: &[Live], away: &[Vec<Cell>]) -> BTreeSet<String> {
    let is_there = |c: &Cell| seen.iter().any(|s| (&s.cell.grid, s.cell.place, s.cell.slot) == (&c.grid, c.place, c.slot));
    let is_missing = |group: &[Cell], c: &Cell| !group.iter().any(|other| other.grid == c.grid && is_there(other));
    away.iter().flat_map(|group| group.iter().filter(|c| is_missing(group, c))).map(|c| c.grid.clone()).collect()
}

/// Takes over what PowerPoint did to the boxes of one grid: moved, resized or deleted.
/// Boxes dropped outside become the grid named `new_grid`.
pub fn adopt(boxes: &mut [Live], new_grid: &str) {
    close_ranks(boxes);
    // What most boxes did, the grid did. With a tie, the smaller move.
    let agreeing = |offset: [f64; 2]| boxes.iter().filter(|b| is_near(b.offset(), offset)).count();
    let distance = |offset: [f64; 2]| offset[0].abs() + offset[1].abs();
    let offsets = boxes.iter().map(Live::offset);
    let Some(common) = offsets.max_by(|a, b| agreeing(*a).cmp(&agreeing(*b)).then(distance(*b).total_cmp(&distance(*a)))) else { return };
    let shift = |b: &mut Live, by: [f64; 2]| [0, 1].iter().for_each(|&axis| b.cell.at[axis].0 += by[axis]);
    boxes.iter_mut().for_each(|b| shift(b, common));

    // Read before the first of them changes what the others are compared with.
    let changes: Vec<([f64; 2], [bool; 2])> = boxes.iter().map(|b| (b.offset(), [0, 1].map(|axis| b.is_resized(axis)))).collect();
    let mut pulled = [0.0, 0.0];
    for (i, (offset, resized)) in changes.into_iter().enumerate() {
        let (place, now) = (boxes[i].cell.place, boxes[i].now);
        if resized == [false, false] {
            if is_near(offset, [0.0, 0.0]) {
                continue;
            }
            if boxes[i].cell.kind == GridKind::Table {
                move_line(boxes, i, usize::from(offset[1].abs() > offset[0].abs()));
            } else {
                relocate(boxes, i, new_grid);
            }
            continue;
        }
        for axis in (0..2).filter(|&axis| resized[axis]) {
            for b in boxes.iter_mut().filter(|b| b.cell.kind.is_even(axis) || b.cell.place[axis] == place[axis]) {
                b.cell.want[axis] = now[axis].1;
            }
            // Pulled at the outer edge: the grid starts there now.
            if place[axis] == 0 && offset[axis].abs() > f64::abs(pulled[axis]) {
                pulled[axis] = offset[axis];
            }
        }
    }
    boxes.iter_mut().filter(|b| b.cell.grid != new_grid).for_each(|b| shift(b, pulled));
    close_ranks(boxes);
}

/// A cell of a table was moved: its column (axis 0) or its row (axis 1) goes there with it. The header stays on top.
fn move_line(cells: &mut [Live], i: usize, axis: usize) {
    let (from, to) = (cells[i].cell.place[axis], middle(cells[i].now[axis]));
    let is_before = |c: &&Live| c.cell.place[axis] != from && middle(c.cell.at[axis]) < to;
    let before = cells.iter().filter(is_before).map(|c| c.cell.place[axis]).collect::<BTreeSet<_>>().len();
    let new = if axis == 0 { before } else if from == 0 { 0 } else { before.max(1) };
    for place in cells.iter_mut().map(|c| &mut c.cell.place[axis]) {
        *place = if *place == from {
            new
        } else {
            let closed = *place - usize::from(*place > from);
            closed + usize::from(closed >= new)
        };
    }
}

/// A single box was moved: along its row it changes places, further away it leaves. The next free place at each end of the
/// row still counts.
fn relocate(boxes: &mut [Live], i: usize, new_grid: &str) {
    let grid = boxes[i].cell.grid.clone();
    let to = boxes[i].now.map(middle);
    let members: Vec<usize> = (0..boxes.len()).filter(|&j| boxes[j].cell.grid == grid).collect();
    let is_outside = |axis: usize| {
        let edge = |pick: fn(f64, f64) -> f64, first: f64, end: f64| {
            members.iter().map(|&j| boxes[j].cell.at[axis]).map(|s| s.0 + s.1 * end).fold(first, pick)
        };
        let is_row = members.iter().any(|&j| boxes[j].cell.place[axis] > 0);
        let reach = if is_row { boxes[i].cell.gap(axis).want + boxes[i].now[axis].1 } else { 0.0 };
        to[axis] + reach < edge(f64::min, f64::INFINITY, 0.0) || to[axis] - reach > edge(f64::max, f64::NEG_INFINITY, 1.0)
    };
    if is_outside(0) || is_outside(1) {
        let (cell, now) = (&mut boxes[i].cell, boxes[i].now);
        (cell.grid, cell.at) = (new_grid.into(), now);
        return;
    }
    let others: Vec<usize> = members.into_iter().filter(|&j| j != i).collect();
    let from = boxes[i].cell.place;
    let is_line = |axis: usize| others.iter().all(|&j| boxes[j].cell.place[1 - axis] == from[1 - axis]);
    if let Some(axis) = [0, 1].into_iter().find(|&axis| is_line(axis)) {
        let new = others.iter().filter(|&&j| middle(boxes[j].cell.at[axis]) < to[axis]).count();
        for j in others {
            let place = &mut boxes[j].cell.place[axis];
            *place -= usize::from(*place > from[axis]);
            *place += usize::from(*place >= new);
        }
        boxes[i].cell.place[axis] = new;
    } else {
        let new = [0, 1].map(|axis| {
            let far = |j: usize| (middle(boxes[j].cell.at[axis]) - to[axis]).abs();
            others.iter().fold(i, |near, &j| if far(j) < far(near) { j } else { near })
        });
        let new = [boxes[new[0]].cell.place[0], boxes[new[1]].cell.place[1]];
        if let Some(&j) = others.iter().find(|&&j| boxes[j].cell.place == new) {
            boxes[j].cell.place = from;
        }
        boxes[i].cell.place = new;
    }
}

/// What a row is sorted by. Numbers come before words, and empty cells at the end.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum SortKey {
    Number(f64),
    Text(String),
    Empty,
}

impl SortKey {
    /// Empty cells stay at the end, whichever way round.
    pub fn order(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Number(_), _) => Ordering::Less,
            (_, Self::Number(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Text(_), Self::Empty) => Ordering::Less,
            (Self::Empty, Self::Text(_)) => Ordering::Greater,
            (Self::Empty, Self::Empty) => Ordering::Equal,
        };
        if descending && *self != Self::Empty && *other != Self::Empty { order.reverse() } else { order }
    }
}

/// Sorts the rows of a table below its header. `key` gives the content of a cell.
pub fn sort_rows(cells: &mut [Live], column: usize, descending: bool, key: impl Fn(u32) -> SortKey) {
    let rows: BTreeSet<usize> = cells.iter().map(|c| c.cell.place[1]).filter(|&row| row > 0).collect();
    let in_row = |row: usize| cells.iter().find(|c| c.cell.place == [column, row]).map_or(SortKey::Empty, |c| key(c.id));
    let mut keyed: Vec<(SortKey, usize)> = rows.into_iter().map(|row| (in_row(row), row)).collect();
    keyed.sort_by(|(a, _), (b, _)| a.order(b, descending));
    for cell in cells.iter_mut().map(|c| &mut c.cell) {
        if let Some(new) = keyed.iter().position(|(_, row)| *row == cell.place[1]) {
            cell.place[1] = new + 1;
        }
    }
}

/// The box each symbol belongs to. One that was moved by itself goes into the box it was dropped on, if any.
pub fn homes(boxes: &[Live], symbols: &[Live]) -> Vec<Option<u32>> {
    let home = |s: &Live| {
        let own = boxes.iter().find(|b| b.cell.holds(&s.cell));
        let has_stayed = is_near(s.offset(), [0.0, 0.0]);
        if has_stayed || own.is_some_and(|b| is_near(s.offset(), b.offset())) {
            return own.map(|b| b.id);
        }
        // In its own box first, because PowerPoint can leave boxes lying over each other.
        let is_on = |b: &&Live| [0, 1].iter().all(|&axis| (middle(b.now[axis]) - middle(s.now[axis])).abs() <= b.now[axis].1 / 2.0);
        own.into_iter().chain(boxes).find(is_on).map(|b| b.id)
    };
    symbols.iter().map(home).collect()
}

/// Puts the symbols of each box side by side at its right end, in the order they lie in now.
pub fn place_symbols(boxes: &[Live], symbols: &mut [Live], homes: &[Option<u32>]) {
    for b in boxes {
        let mut own: Vec<usize> = (0..symbols.len()).filter(|&i| homes[i] == Some(b.id)).collect();
        own.sort_by(|&i, &j| symbols[i].now[0].0.total_cmp(&symbols[j].now[0].0));
        let [(left, width), vertical] = b.cell.at;
        let tip = if b.cell.kind == GridKind::Flow { FLOW_TIP } else { 0.0 };
        let start = left + width - b.cell.margins().0 - tip + SYMBOL_GAP - symbol_room(own.len());
        for (slot, i) in own.into_iter().enumerate() {
            let at = [(start + symbol_room(slot), SYMBOL), (middle(vertical) - SYMBOL / 2.0, SYMBOL)];
            symbols[i].cell = Cell { slot: Some(slot), want: [SYMBOL; 2], at, symbols: 0, ..b.cell.clone() };
        }
    }
}

/// Two boxes trade places, also between two grids.
pub fn swap_places(boxes: &mut [Live], a: u32, b: u32) {
    let at = |id: u32| boxes.iter().position(|b| b.id == id);
    let (Some(a), Some(b)) = (at(a), at(b)) else { return };
    let (old_a, old_b) = (boxes[a].cell.clone(), boxes[b].cell.clone());
    (boxes[a].cell, boxes[b].cell) = (Cell { symbols: old_a.symbols, ..old_b }, Cell { symbols: old_b.symbols, ..old_a });
    for i in [a, b] {
        boxes[i].now = boxes[i].cell.at;
    }
}

/// Closes the holes left by boxes that are gone.
fn close_ranks(boxes: &mut [Live]) {
    for axis in 0..2 {
        let mut used: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for b in boxes.iter() {
            used.entry(b.cell.grid.clone()).or_default().insert(b.cell.place[axis]);
        }
        for b in boxes.iter_mut() {
            b.cell.place[axis] = used[&b.cell.grid].range(..b.cell.place[axis]).count();
        }
    }
}

/// Makes room right after a box of a grid. Returns which boxes to copy, and the cells of the copies: in a table a whole
/// row or column.
pub fn open_place(boxes: &mut [Live], id: u32, axis: usize) -> Vec<(u32, Cell)> {
    let Some(Cell { kind, place, .. }) = boxes.iter().find(|b| b.id == id).map(|b| b.cell.clone()) else { return Vec::new() };
    let is_table = kind == GridKind::Table;
    let new = place[axis] + 1;
    // The row after the header of a table looks like the first row.
    let model = if is_table && axis == 1 && place[1] == 0 && boxes.iter().any(|b| b.cell.place[1] == 1) { 1 } else { place[axis] };
    let is_model = |b: &&Live| if is_table { b.cell.place[axis] == model } else { b.id == id };
    let mut copies: Vec<(u32, Cell)> = boxes.iter().filter(is_model).map(|b| (b.id, b.cell.clone())).collect();
    copies.iter_mut().for_each(|(_, cell)| cell.place[axis] = new);
    for b in boxes.iter_mut().filter(|b| is_table || b.cell.place[1 - axis] == place[1 - axis]) {
        b.cell.place[axis] += usize::from(b.cell.place[axis] >= new);
    }
    copies
}

/// Lays the boxes of one grid out along one axis. True when the text of a box does not fit.
pub fn lay_out(boxes: &mut [Live], needs: &[f64], axis: usize, slide: f64) -> bool {
    let Some((kind, gap)) = boxes.first().map(|b| (b.cell.kind, b.cell.gap(axis))) else { return false };
    let count = boxes.iter().map(|b| b.cell.place[axis] + 1).max().unwrap_or(0);
    let mut tracks = vec![Track { want: 0.0, need: 0.0 }; count];
    for (b, need) in boxes.iter().zip(needs) {
        let track = &mut tracks[b.cell.place[axis]];
        (track.want, track.need) = (track.want.max(b.cell.want[axis]), track.need.max(*need));
    }
    if kind.is_even(axis) {
        let widest = tracks.iter().map(|t| t.want.max(t.need)).fold(0.0, f64::max);
        tracks.iter_mut().for_each(|t| t.want = widest);
    }
    let start = boxes.iter().map(|b| b.cell.at[axis].0).fold(f64::INFINITY, f64::min);
    let end = boxes.iter().map(|b| b.cell.at[axis].0 + b.cell.at[axis].1).fold(f64::NEG_INFINITY, f64::max);
    // A grid the user put over the margin stays there.
    let (mut low, high) = (start.min(MARGIN), end.max(slide - MARGIN));
    if axis == 1 {
        // Above it is the title: the rows get lower first, and the grid moves up only as far as its text needs.
        let needed = tracks.iter().map(|t| t.need).sum::<f64>() + count.saturating_sub(1) as f64 * gap.want;
        low = low.max(start.min(high - needed));
    }
    let solved = solve_axis(start, &tracks, gap, (low, high));
    boxes.iter_mut().for_each(|b| b.cell.at[axis] = solved.spans[b.cell.place[axis]]);
    solved.is_squeezed
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDE: (f64, f64) = (36.0, 924.0);
    const GAP: Gap = Gap { want: 10.0, least: 0.0 };

    fn tracks(sizes: &[(f64, f64)]) -> Vec<Track> {
        sizes.iter().map(|&(want, need)| Track { want, need }).collect()
    }

    fn end(solved: &Solved) -> f64 {
        solved.spans.last().map_or(0.0, |s| s.0 + s.1)
    }

    #[test]
    fn a_track_that_grows_pushes_the_ones_after_it() {
        let even = solve_axis(50.0, &tracks(&[(100.0, 40.0); 4]), GAP, SLIDE);
        assert_eq!(even.spans, [(50.0, 100.0), (160.0, 100.0), (270.0, 100.0), (380.0, 100.0)]);
        let grown = solve_axis(50.0, &tracks(&[(100.0, 40.0), (100.0, 150.0), (100.0, 40.0), (100.0, 40.0)]), GAP, SLIDE);
        assert_eq!(grown.spans, [(50.0, 100.0), (160.0, 150.0), (320.0, 100.0), (430.0, 100.0)]);
        assert!(!grown.is_squeezed);
    }

    #[test]
    fn a_grid_at_the_margin_moves_back_before_it_shrinks() {
        let solved = solve_axis(700.0, &tracks(&[(100.0, 40.0); 3]), GAP, SLIDE);
        assert_eq!(solved.spans, [(604.0, 100.0), (714.0, 100.0), (824.0, 100.0)]);
    }

    #[test]
    fn tracks_share_the_room_evenly_and_keep_their_gaps() {
        let solved = solve_axis(36.0, &tracks(&[(200.0, 40.0); 5]), GAP, SLIDE);
        assert!(solved.spans.iter().all(|s| (s.1 - 169.6).abs() < 1e-9), "{solved:?}");
        assert!(solved.spans.windows(2).all(|w| (w[1].0 - w[0].0 - w[0].1 - 10.0).abs() < 1e-9));
        assert!((end(&solved) - 924.0).abs() < 1e-9 && !solved.is_squeezed);

        let one_long_word = solve_axis(36.0, &tracks(&[(200.0, 40.0), (200.0, 250.0), (200.0, 40.0), (200.0, 40.0), (200.0, 40.0)]), GAP, SLIDE);
        let sizes: Vec<f64> = one_long_word.spans.iter().map(|s| s.1).collect();
        let wanted = [149.5, 250.0, 149.5, 149.5, 149.5];
        assert!(sizes.iter().zip(wanted).all(|(have, want)| (have - want).abs() < 1e-9), "the others share what is left: {sizes:?}");
        let one_small = solve_axis(36.0, &tracks(&[(50.0, 40.0), (600.0, 40.0), (600.0, 40.0)]), GAP, SLIDE);
        assert_eq!(one_small.spans[0].1, 50.0, "a small one has nothing to give");
        assert_eq!(one_small.spans[1].1, one_small.spans[2].1);
        let level = solve_axis(0.0, &tracks(&[(50.0, 40.0), (600.0, 300.0), (600.0, 40.0)]), GAP, (0.0, 720.0));
        assert!((level.spans[1].1 - 325.0).abs() < 1e-9 && (level.spans[2].1 - 325.0).abs() < 1e-9, "{level:?}");
    }

    #[test]
    fn gaps_give_way_before_the_text_does() {
        let solved = solve_axis(36.0, &tracks(&[(200.0, 175.0); 5]), GAP, SLIDE);
        assert!(solved.spans.iter().all(|s| s.1 == 175.0));
        let gaps: Vec<f64> = solved.spans.windows(2).map(|w| w[1].0 - w[0].0 - w[0].1).collect();
        assert!(gaps.iter().all(|g| (g - 3.25).abs() < 1e-9), "{gaps:?}");
        assert!(!solved.is_squeezed);
    }

    #[test]
    fn with_too_little_room_the_margins_hold_and_it_says_so() {
        let solved = solve_axis(500.0, &tracks(&[(200.0, 300.0), (200.0, 300.0), (200.0, 600.0)]), GAP, SLIDE);
        assert!(solved.is_squeezed);
        assert!((solved.spans[0].0 - 36.0).abs() < 1e-9 && (end(&solved) - 924.0).abs() < 1e-9, "{solved:?}");
        assert_eq!(solved.spans[2].1, 2.0 * solved.spans[0].1, "everyone gives the same share");
        assert!(solved.spans.windows(2).all(|w| w[1].0 >= w[0].0 + w[0].1 - 1e-9), "and nothing overlaps");

        let nested = Gap { want: -11.0, least: -16.0 };
        let chevrons = solve_axis(36.0, &tracks(&[(200.0, 200.0); 5]), nested, SLIDE);
        assert!(chevrons.is_squeezed && (end(&chevrons) - 924.0).abs() < 1e-9);
        assert_eq!(solve_axis(80.0, &[], GAP, SLIDE).spans, []);
    }

    const WIDTH: f64 = 960.0;

    /// A row of boxes as the plugin left it.
    fn row(kind: GridKind, count: usize, width: f64) -> Vec<Live> {
        let mut boxes: Vec<Live> = (0..count)
            .map(|col| {
                let cell = Cell { grid: "g1".into(), kind, place: [col, 0], slot: None, want: [width, 60.0], at: [(100.0, width), (200.0, 60.0)], symbols: 0, look: None };
                Live { id: 10 + col as u32, now: cell.at, cell }
            })
            .collect();
        lay_out_all(&mut boxes, 0.0);
        boxes
    }

    fn lay_out_all(boxes: &mut [Live], need: f64) {
        let grids: BTreeSet<String> = boxes.iter().map(|b| b.cell.grid.clone()).collect();
        for grid in grids {
            let mut own: Vec<Live> = boxes.iter().filter(|b| b.cell.grid == grid).cloned().collect();
            let needs = vec![need; own.len()];
            lay_out(&mut own, &needs, 0, WIDTH);
            for b in own {
                *boxes.iter_mut().find(|other| other.id == b.id).unwrap() = Live { now: b.cell.at, ..b };
            }
        }
    }

    /// Ids from left to right, with their left edge.
    fn order(boxes: &[Live]) -> Vec<(u32, f64)> {
        let mut out: Vec<(u32, f64)> = boxes.iter().filter(|b| b.cell.grid == "g1").map(|b| (b.id, b.cell.at[0].0.round())).collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }

    #[test]
    fn a_cell_survives_its_tag() {
        let mut cell = row(GridKind::Flow, 1, 160.0)[0].cell.clone();
        cell.slot = Some(1);
        let json = serde_json::to_string(&cell).unwrap();
        assert_eq!(serde_json::from_str::<Cell>(&json).unwrap(), cell);
    }

    #[test]
    fn a_fifth_step_fits_in_evenly_and_the_flow_goes_back_when_it_is_deleted() {
        let mut flow = row(GridKind::Flow, 4, 160.0);
        let before = order(&flow);
        let new = open_place(&mut flow, 11, 0);
        assert_eq!(new.iter().map(|(id, cell)| (*id, cell.place)).collect::<Vec<_>>(), [(11, [2, 0])]);
        flow.extend(new.into_iter().map(|(_, cell)| Live { id: 99, now: cell.at, cell }));
        lay_out_all(&mut flow, 0.0);
        assert_eq!(order(&flow).iter().map(|b| b.0).collect::<Vec<_>>(), [10, 11, 99, 12, 13]);
        let mut spans: Vec<(f64, f64)> = flow.iter().map(|b| b.cell.at[0]).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(spans.iter().all(|s| (s.1 - spans[0].1).abs() < 1e-9), "all as wide as each other");
        let gaps: Vec<f64> = spans.windows(2).map(|w| w[1].0 - w[0].0 - w[0].1 + FLOW_TIP).collect();
        assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 1e-9 && *g > 0.0), "the tip never touches the next step: {gaps:?}");

        flow.pop();
        adopt(&mut flow, "g2");
        lay_out_all(&mut flow, 0.0);
        assert_eq!(order(&flow), before);
    }

    #[test]
    fn boxes_stay_equally_wide_and_table_columns_do_not() {
        let resized = |kind| {
            let mut boxes = row(kind, 3, 150.0);
            boxes[1].now[0].1 = 200.0;
            adopt(&mut boxes, "g2");
            lay_out_all(&mut boxes, 0.0);
            boxes.iter().map(|b| b.cell.at[0].1.round()).collect::<Vec<_>>()
        };
        assert_eq!(resized(GridKind::Boxes), [200.0, 200.0, 200.0]);
        assert_eq!(resized(GridKind::Table), [150.0, 200.0, 150.0]);

        let mut boxes = row(GridKind::Boxes, 3, 150.0);
        lay_out(&mut boxes, &[0.0, 180.0, 0.0], 0, WIDTH);
        assert!(boxes.iter().all(|b| b.cell.at[0].1 == 180.0 && b.cell.want[0] == 150.0), "a long word widens all of them, until it is gone");
        assert!(lay_out(&mut boxes, &[400.0; 3], 0, WIDTH), "and says when it cannot fit");
        assert!(boxes.iter().all(|b| b.cell.at[0].0 >= MARGIN - 1e-9 && b.cell.at[0].0 + b.cell.at[0].1 <= WIDTH - MARGIN + 1e-9));
    }

    #[test]
    fn pulling_the_top_or_left_edge_of_a_box_moves_no_other_box_out() {
        // The edge and by how much it is pulled; the other end stays.
        let pulled = |mut boxes: Vec<Live>, i: usize, axis: usize, by: f64| {
            boxes[i].now[axis].0 += by;
            boxes[i].now[axis].1 -= by;
            let to = boxes[i].now[axis];
            adopt(&mut boxes, "g2");
            assert!(boxes.iter().all(|b| b.cell.grid == "g1"), "pulled by {by}: {boxes:?}");
            let needs = vec![0.0; boxes.len()];
            lay_out(&mut boxes, &needs, axis, WIDTH);
            assert_eq!(boxes[i].cell.at[axis], to);
            boxes.iter().map(|b| b.cell.place).collect::<Vec<_>>()
        };
        for by in [-90.0, -40.0, 40.0] {
            assert_eq!(pulled(row(GridKind::Flow, 4, 160.0), 0, 1, by), [[0, 0], [1, 0], [2, 0], [3, 0]]);
        }
        // Two columns: 10 above 11, 12 above 13.
        let mut cards = row(GridKind::Boxes, 4, 150.0);
        let columns = [cards[0].cell.at[0], cards[1].cell.at[0]];
        for (b, place) in cards.iter_mut().zip([[0, 0], [0, 1], [1, 0], [1, 1]]) {
            b.cell.place = place;
            b.cell.at = [columns[place[0]], (150.0 + 72.0 * place[1] as f64, 60.0)];
            b.now = b.cell.at;
        }
        assert_eq!(pulled(cards, 2, 1, -60.0), [[0, 0], [0, 1], [1, 0], [1, 1]], "the other column stays as it is");
    }

    #[test]
    fn a_grid_waits_for_a_box_that_is_hidden_or_in_a_group() {
        let all = row(GridKind::Flow, 4, 160.0);
        let cells = |ids: std::ops::Range<usize>| all[ids].iter().map(|b| b.cell.clone()).collect::<Vec<_>>();
        let seen = [all[..1].to_vec(), all[3..].to_vec()].concat();
        let names = |grids: BTreeSet<String>| grids.into_iter().collect::<Vec<_>>();
        assert_eq!(names(resting(&seen, &[cells(1..3)])), ["g1"], "the second and the third were grouped");
        assert!(resting(&all, &[vec![], cells(1..3)]).is_empty(), "a group of copies");
        assert!(resting(&all[..3], &[cells(1..4)]).is_empty(), "made before the last one was deleted");
        let other = Cell { grid: "g7".into(), ..all[0].cell.clone() };
        assert_eq!(names(resting(&all, &[[cells(1..3), vec![other]].concat()])), ["g7"]);
        assert!(resting(&all, &[]).is_empty());
    }

    #[test]
    fn a_box_dropped_in_the_row_changes_places_and_one_dropped_outside_leaves() {
        let mut boxes = row(GridKind::Boxes, 4, 150.0);
        let was = order(&boxes);
        boxes[3].now[0].0 = boxes[1].now[0].0 - 20.0;
        boxes[3].now[1].0 += 8.0;
        adopt(&mut boxes, "g2");
        lay_out_all(&mut boxes, 0.0);
        let now = order(&boxes);
        assert_eq!(now.iter().map(|b| b.0).collect::<Vec<_>>(), [10, 13, 11, 12]);
        assert_eq!(now.iter().map(|b| b.1).collect::<Vec<_>>(), was.iter().map(|b| b.1).collect::<Vec<_>>(), "same places, other boxes");

        boxes[0].now = [(300.0, 150.0), (420.0, 60.0)];
        adopt(&mut boxes, "g2");
        lay_out_all(&mut boxes, 0.0);
        assert_eq!((boxes[0].cell.grid.as_str(), boxes[0].cell.place), ("g2", [0, 0]));
        assert_eq!(boxes[0].cell.at, [(300.0, 150.0), (420.0, 60.0)], "it stays where it was dropped");
        assert_eq!(order(&boxes).iter().map(|b| b.0).collect::<Vec<_>>(), [13, 11, 12], "the others close ranks");
    }

    #[test]
    fn a_box_dropped_half_over_the_end_of_the_row_goes_there() {
        let mut boxes = row(GridKind::Flow, 3, 160.0);
        boxes[2].now[0].0 = boxes[0].now[0].0 - 110.0;
        adopt(&mut boxes, "g2");
        lay_out_all(&mut boxes, 0.0);
        assert_eq!(order(&boxes).iter().map(|b| b.0).collect::<Vec<_>>(), [12, 10, 11]);

        let mut boxes = row(GridKind::Boxes, 3, 160.0);
        boxes[0].now[0].0 = boxes[2].now[0].0 + 172.0;
        adopt(&mut boxes, "g2");
        lay_out_all(&mut boxes, 0.0);
        assert_eq!(order(&boxes).iter().map(|b| b.0).collect::<Vec<_>>(), [11, 12, 10], "the next free place, where the guides pull it");

        let mut boxes = row(GridKind::Flow, 3, 160.0);
        boxes[2].now[0].0 = boxes[0].now[0].0 - 260.0;
        adopt(&mut boxes, "g2");
        assert_eq!(boxes[2].cell.grid, "g2", "further away than the next place");

        let mut boxes = row(GridKind::Flow, 3, 160.0);
        boxes[2].now[1].0 += 40.0;
        adopt(&mut boxes, "g2");
        assert_eq!(boxes[2].cell.grid, "g2", "mostly below the row");
    }

    #[test]
    fn with_several_rows_a_box_goes_to_the_nearest_place_taken_or_free() {
        // Two rows: 10, free, 12 above 13, 11.
        let dropped = |over: [usize; 2]| {
            let mut boxes = row(GridKind::Boxes, 4, 150.0);
            let (columns, rows) = ([0, 1, 2].map(|i| boxes[i].cell.at[0]), [boxes[0].cell.at[1], (boxes[0].cell.at[1].0 + 72.0, 60.0)]);
            for (b, place) in boxes.iter_mut().zip([[0, 0], [1, 1], [2, 0], [0, 1]]) {
                (b.cell.place, b.cell.at) = (place, [columns[place[0]], rows[place[1]]]);
                b.now = b.cell.at;
            }
            boxes[1].now = [(columns[over[0]].0 + 9.0, 150.0), (rows[over[1]].0 - 7.0, 60.0)];
            adopt(&mut boxes, "g2");
            assert!(boxes.iter().all(|b| b.cell.grid == "g1"));
            boxes.iter().map(|b| b.cell.place).collect::<Vec<_>>()
        };
        assert_eq!(dropped([1, 0]), [[0, 0], [1, 0], [2, 0], [0, 1]], "free");
        assert_eq!(dropped([2, 0]), [[0, 0], [2, 0], [1, 1], [0, 1]], "taken");
        assert_eq!(dropped([1, 1]), [[0, 0], [1, 1], [2, 0], [0, 1]], "not far enough");
    }

    /// Three columns, the header and three rows. The cell in column 1 of row 2 is number 21.
    fn table() -> Vec<Live> {
        let mut cells = Vec::new();
        for (line, col) in (0..4).flat_map(|line| (0..3).map(move |col| (line, col))) {
            let at = [(100.0 + col as f64 * 120.0, 120.0), (200.0 + line as f64 * 30.0, 30.0)];
            let cell = Cell { grid: "g1".into(), kind: GridKind::Table, place: [col, line], slot: None, want: [120.0, 30.0], at, symbols: 0, look: None };
            cells.push(Live { id: (line * 10 + col) as u32, now: at, cell });
        }
        cells
    }

    /// The rows from top to bottom and the columns from left to right, named by their number.
    fn lines(cells: &[Live]) -> (Vec<u32>, Vec<u32>) {
        let along = |axis: usize, other: u32, number: fn(u32) -> u32| {
            let mut line: Vec<&Live> = cells.iter().filter(|c| if axis == 1 { c.id % 10 == other } else { c.id / 10 == other }).collect();
            line.sort_by_key(|c| c.cell.place[axis]);
            line.iter().map(|c| number(c.id)).collect::<Vec<u32>>()
        };
        let (rows, columns) = (along(1, 0, |id| id / 10), along(0, 0, |id| id % 10));
        assert!((1..3).all(|c| along(1, c, |id| id / 10) == rows) && (1..4).all(|r| along(0, r, |id| id % 10) == columns), "a line was torn apart");
        (rows, columns)
    }

    #[test]
    fn a_table_cell_takes_its_row_or_column_along() {
        let dragged = |ids: &[u32], by: [f64; 2]| {
            let mut cells = table();
            for c in cells.iter_mut().filter(|c| ids.contains(&c.id)) {
                [0, 1].iter().for_each(|&axis| c.now[axis].0 += by[axis]);
            }
            adopt(&mut cells, "g2");
            assert!(cells.iter().all(|c| c.cell.grid == "g1"), "a cell never leaves its table");
            lines(&cells)
        };
        let same = vec![0, 1, 2];
        assert_eq!(dragged(&[31], [4.0, -40.0]), (vec![0, 1, 3, 2], same.clone()));
        assert_eq!(dragged(&[11], [-9.0, 400.0]), (vec![0, 2, 3, 1], same.clone()), "far below is the end");
        assert_eq!(dragged(&[21], [0.0, -300.0]), (vec![0, 2, 1, 3], same.clone()), "the header stays on top");
        assert_eq!(dragged(&[1], [3.0, 60.0]), (vec![0, 1, 2, 3], same.clone()));
        assert_eq!(dragged(&[20, 21, 22], [0.0, 35.0]), (vec![0, 1, 3, 2], same), "a row selected as a whole");
        assert_eq!(dragged(&[2], [-200.0, 5.0]), (vec![0, 1, 2, 3], vec![0, 2, 1]), "the header moves its column, too");
        assert_eq!(dragged(&[20], [900.0, 5.0]), (vec![0, 1, 2, 3], vec![1, 2, 0]));
    }

    #[test]
    fn a_table_grows_by_whole_rows_and_columns() {
        let grown = |id: u32, axis: usize| {
            let mut cells = table();
            let new = open_place(&mut cells, id, axis);
            let at = |place: [usize; 2]| cells.iter().filter(|c| c.cell.place == place).count();
            assert!(new.iter().all(|(_, cell)| at(cell.place) == 0), "the others made room");
            assert_eq!(cells.iter().map(|c| c.cell.place[axis]).max(), Some(if axis == 0 { 3 } else { 4 }));
            new.into_iter().map(|(from, cell)| (from, cell.place)).collect::<Vec<_>>()
        };
        assert_eq!(grown(21, 1), [(20, [0, 3]), (21, [1, 3]), (22, [2, 3])]);
        assert_eq!(grown(21, 0), [(1, [2, 0]), (11, [2, 1]), (21, [2, 2]), (31, [2, 3])]);
        assert_eq!(grown(1, 1), [(10, [0, 1]), (11, [1, 1]), (12, [2, 1])], "a table has one header");
        let mut header = table()[..3].to_vec();
        assert_eq!(open_place(&mut header, 1, 1).len(), 3, "with nothing else to copy, the header has to do");
    }

    #[test]
    fn rows_are_sorted_by_one_column_below_the_header() {
        let sorted = |keys: [SortKey; 3], descending: bool| {
            let mut cells = table();
            sort_rows(&mut cells, 1, descending, |id| if id == 1 { SortKey::Number(-9.0) } else { keys[id as usize / 10 - 1].clone() });
            lines(&cells).0
        };
        let (number, text) = (SortKey::Number, |t: &str| SortKey::Text(t.into()));
        assert_eq!(sorted([number(30.0), number(-4.0), number(7.5)], false), [0, 2, 3, 1]);
        assert_eq!(sorted([number(30.0), number(-4.0), number(7.5)], true), [0, 1, 3, 2]);
        assert_eq!(sorted([text("pilot"), text("build"), number(3.0)], false), [0, 3, 2, 1], "numbers come first");
        assert_eq!(sorted([SortKey::Empty, text("a"), text("b")], false), [0, 2, 3, 1]);
        assert_eq!(sorted([SortKey::Empty, text("a"), text("b")], true), [0, 3, 2, 1], "empty cells stay at the end");
        assert_eq!(sorted([text("a"), text("a"), text("a")], true), [0, 1, 2, 3], "equal ones keep their order");
    }

    /// A symbol that is new in the box.
    fn symbol(id: u32, of: &Live) -> Live {
        let cell = Cell { slot: Some(id as usize), at: [(of.cell.at[0].0 + of.cell.at[0].1, SYMBOL), (0.0, SYMBOL)], ..of.cell.clone() };
        Live { id, now: cell.at, cell }
    }

    fn put_down(symbols: &mut [Live]) {
        symbols.iter_mut().for_each(|s| s.now = s.cell.at);
    }

    #[test]
    fn symbols_stand_side_by_side_at_the_end_of_their_box() {
        let boxes = row(GridKind::Boxes, 2, 200.0);
        let mut symbols = vec![symbol(20, &boxes[0]), symbol(21, &boxes[0]), symbol(22, &boxes[1])];
        symbols[1].now[0].0 += 1.0;
        symbols[1].cell.at = symbols[1].now;
        let at_home = homes(&boxes, &symbols);
        assert_eq!(at_home, [Some(10), Some(10), Some(11)]);
        place_symbols(&boxes, &mut symbols, &at_home);
        let end = |i: usize| symbols[i].cell.at[0].0 + SYMBOL;
        assert_eq!(boxes[0].cell.at[0].0 + 200.0 - end(1), 10.0, "as far from the edge as the text");
        assert!(end(0) < symbols[1].cell.at[0].0 && boxes[0].cell.at[0].0 + 200.0 - 10.0 - symbol_room(2) <= symbols[0].cell.at[0].0);
        assert_eq!(middle(symbols[0].cell.at[1]), middle(boxes[0].cell.at[1]));
        assert_eq!([0, 1, 2].map(|i| (symbols[i].cell.place, symbols[i].cell.slot)), [([0, 0], Some(0)), ([0, 0], Some(1)), ([1, 0], Some(0))]);

        let flow = row(GridKind::Flow, 1, 160.0);
        let mut ball = vec![symbol(20, &flow[0])];
        place_symbols(&flow, &mut ball, &[Some(10)]);
        assert_eq!(flow[0].cell.at[0].0 + 160.0 - ball[0].cell.at[0].0 - SYMBOL, FLOW_TIP + 4.0, "clear of the tip");
    }

    #[test]
    fn a_symbol_goes_with_its_box_or_where_it_is_dropped() {
        let mut boxes = row(GridKind::Boxes, 3, 200.0);
        let mut symbols = vec![symbol(20, &boxes[0])];
        place_symbols(&boxes, &mut symbols, &[Some(10)]);
        put_down(&mut symbols);

        boxes[0].now[0].0 += 500.0;
        assert_eq!(homes(&boxes, &symbols), [Some(10)], "left behind by its box");
        symbols[0].now[0].0 += 500.0;
        assert_eq!(homes(&boxes, &symbols), [Some(10)], "moved along with it");
        boxes[0].now[0].0 -= 500.0;
        symbols[0].now[0].0 = boxes[2].now[0].0 + 50.0;
        assert_eq!(homes(&boxes, &symbols), [Some(12)], "dropped on another box");
        symbols[0].now[1].0 += 300.0;
        assert_eq!(homes(&boxes, &symbols), [None], "dropped outside");
        put_down(&mut symbols);
        assert_eq!(homes(&boxes[1..], &symbols), [None], "its box is gone");

        boxes.iter_mut().for_each(|b| b.now = [(100.0, 600.0), (150.0, 120.0)]);
        symbols[0].now = [(400.0, SYMBOL), (190.0, SYMBOL)];
        symbols[0].cell = Cell { slot: Some(0), ..boxes[1].cell.clone() };
        assert_eq!(homes(&boxes, &symbols), [Some(11)], "still in its own box, although the first one lies there too");
    }

    #[test]
    fn two_boxes_trade_places_and_nothing_else_moves() {
        let mut boxes = row(GridKind::Boxes, 2, 200.0);
        let places = order(&boxes);
        swap_places(&mut boxes, 10, 11);
        lay_out_all(&mut boxes, 0.0);
        assert_eq!(order(&boxes), [(11, places[0].1), (10, places[1].1)]);

        let mut other = row(GridKind::Boxes, 1, 120.0);
        (other[0].id, other[0].cell.grid, other[0].cell.at[1].0) = (30, "g9".into(), 400.0);
        let mut boxes = [boxes, other].concat();
        swap_places(&mut boxes, 11, 30);
        let of = |id: u32| boxes.iter().find(|b| b.id == id).map(|b| (b.cell.grid.as_str(), b.cell.place, b.cell.want[0], b.now)).unwrap();
        assert_eq!((of(30).0, of(30).1, of(30).2), ("g1", [0, 0], 200.0), "it takes the size of the row, too");
        assert_eq!((of(11).0, of(11).1, of(11).2), ("g9", [0, 0], 120.0));
        assert!(boxes.iter().all(|b| b.now == b.cell.at), "or the grid would take the swap for a move");
    }

    #[test]
    fn a_grid_moved_as_a_whole_stays_there() {
        let mut boxes = row(GridKind::Boxes, 3, 150.0);
        boxes.iter_mut().for_each(|b| (b.now[0].0, b.now[1].0) = (b.now[0].0 + 40.0, b.now[1].0 - 30.0));
        let moved: Vec<_> = boxes.iter().map(|b| b.now).collect();
        adopt(&mut boxes, "g2");
        lay_out_all(&mut boxes, 0.0);
        let laid_out: Vec<_> = boxes.iter().map(|b| b.cell.at).collect();
        assert_eq!(laid_out, moved);

        let mut alone = row(GridKind::Boxes, 1, 150.0);
        alone[0].now[0].0 = 5.0;
        adopt(&mut alone, "g2");
        lay_out(&mut alone, &[0.0], 0, WIDTH);
        assert_eq!((alone[0].cell.at[0].0, alone[0].cell.grid.as_str()), (5.0, "g1"), "nobody is pulled back over the margin");
    }

    #[test]
    fn a_copy_is_a_grid_of_its_own() {
        let mut slide = row(GridKind::Boxes, 3, 150.0);
        let copies: Vec<Live> = slide.iter().map(|b| Live { id: b.id + 50, now: [(b.now[0].0 + 12.0, 150.0), (b.now[1].0 + 12.0, 60.0)], ..b.clone() }).collect();
        slide.extend(copies);
        slide.remove(1); // The middle one of the original was deleted right after.
        let mut names = Names::new();
        tell_copies_apart(&mut slide, &mut names);
        let of = |grid: &str| slide.iter().filter(|b| b.cell.grid == grid).map(|b| b.id).collect::<Vec<_>>();
        assert_eq!(of("g1"), [10, 12]);
        assert_eq!(of("g1.60"), [60, 61, 62]);
        let named = slide.clone();
        tell_copies_apart(&mut slide, &mut names);
        assert_eq!(slide, named, "looking again changes nothing");
    }

    #[test]
    fn a_copy_stays_one_grid_while_powerpoint_changes_it() {
        let original = row(GridKind::Boxes, 3, 150.0);
        let copy = |by: f64| original.iter().map(move |b| Live { id: b.id + 50, now: [(b.now[0].0 + by, 150.0), (b.now[1].0 + by, 60.0)], ..b.clone() });
        let grids = |slide: &[Live]| slide.iter().map(|b| b.cell.grid.clone()).collect::<Vec<_>>();
        let mut names = Names::new();
        let mut slide: Vec<Live> = original.iter().cloned().chain(copy(12.0)).collect();
        tell_copies_apart(&mut slide, &mut names);
        let apart = grids(&slide);

        // Nothing has written new tags yet, and now one box of the copy goes away from the others.
        let mut slide: Vec<Live> = original.iter().cloned().chain(copy(12.0)).collect();
        slide[4].now[1].0 += 90.0;
        tell_copies_apart(&mut slide, &mut names);
        assert_eq!(grids(&slide), apart);

        // The copy was undone, and `+` gave the original a box with the same number.
        tell_copies_apart(&mut original.clone(), &mut names);
        let mut slide = original.clone();
        slide.push(copy(0.0).next().map(|b| Live { cell: Cell { place: [3, 0], ..b.cell.clone() }, ..b }).unwrap());
        tell_copies_apart(&mut slide, &mut names);
        assert_eq!(grids(&slide), ["g1"; 4]);
    }

    #[test]
    fn the_cells_of_a_themed_table_join_into_one_card_per_row() {
        let mut cells = table();
        cells.iter_mut().for_each(|c| c.cell.look = Some("house".into()));
        lay_out_all(&mut cells, 0.0);
        lay_out(&mut cells, &[0.0; 12], 1, 540.0);
        let at = |id: u32, axis: usize| cells.iter().find(|c| c.id == id).unwrap().cell.at[axis];
        for (left, right) in [(10, 11), (11, 12)] {
            let (start, width) = at(left, 0);
            assert_eq!(start + width - at(right, 0).0, 2.0 * TILE_RADIUS, "where the round corner of one cell begins, that of the other has ended");
        }
        assert_eq!(at(20, 1).0 - at(10, 1).0 - at(10, 1).1, 10.0, "the slide shows between two rows");

        // Seven wide columns do not fit. They get narrower, and stay joined.
        let mut wide: Vec<Live> = row(GridKind::Table, 7, 200.0);
        wide.iter_mut().for_each(|c| c.cell.look = Some("house".into()));
        lay_out_all(&mut wide, 40.0);
        let joined = |w: &[Live]| w[0].cell.at[0].0 + w[0].cell.at[0].1 - w[1].cell.at[0].0 == 2.0 * TILE_RADIUS;
        assert!(wide.windows(2).all(joined) && wide[6].cell.at[0].0 + wide[6].cell.at[0].1 <= WIDTH - MARGIN + 0.01);
    }

    #[test]
    fn a_table_as_wide_as_the_title_stays_flush_with_it_when_it_gets_another_column() {
        let row_of = |left: f64, right: f64| {
            let width = (right - left + 2.0 * TILE_OVERLAP) / 3.0;
            let mut cells = row(GridKind::Table, 3, width);
            cells.iter_mut().for_each(|c| (c.cell.look, c.cell.at[0]) = (Some("house".into()), (left + (width - TILE_OVERLAP) * c.cell.place[0] as f64, width)));
            let new = open_place(&mut cells, 12, 0);
            cells.extend(new.into_iter().map(|(_, cell)| Live { id: 99, now: cell.at, cell }));
            lay_out_all(&mut cells, 0.0);
            let (first, last) = (cells[0].cell.at[0], cells[3].cell.at[0]);
            (first.0.round(), (last.0 + last.1).round())
        };
        assert_eq!(row_of(44.0, 916.0), (44.0, 916.0));
        assert_eq!(row_of(36.0, 924.0), (36.0, 924.0), "one that was wider stays so");
    }

    #[test]
    fn a_table_that_gets_too_tall_shrinks_its_rows_and_moves_up_only_for_its_text() {
        let grown = |need: f64| {
            let mut cells = table();
            cells.iter_mut().for_each(|c| c.cell.want[1] = 100.0);
            let is_squeezed = lay_out(&mut cells, &[need; 12], 1, 540.0);
            let (top, last) = (cells[0].cell.at[1].0, cells[11].cell.at[1]);
            assert!(last.0 + last.1 <= 540.0 - MARGIN + 0.01, "it ends on the slide");
            (top.round(), is_squeezed)
        };
        assert_eq!(grown(20.0), (200.0, false), "the title above it stays free");
        assert_eq!(grown(90.0), (540.0 - MARGIN - 360.0, false), "the text wins");
        assert_eq!(grown(200.0), (MARGIN, true));
    }

    #[test]
    fn a_table_from_before_the_themes_stays_a_grid_without_gaps() {
        let old = serde_json::to_string(&table()[0].cell).unwrap();
        assert!(!old.contains("look"), "{old}");
        let read: Cell = serde_json::from_str(&old).unwrap();
        assert_eq!((read.look.clone(), read.margins()), (None, (6.0, 4.0)));
        let mut cells = table();
        lay_out_all(&mut cells, 0.0);
        lay_out(&mut cells, &[0.0; 12], 1, 540.0);
        assert_eq!((cells[1].cell.at[0].0, cells[3].cell.at[1].0), (220.0, 230.0));
    }

    #[test]
    fn a_tag_is_read_and_written_as_ever() {
        for old in [
            r#"{"grid":"g1","kind":"flow","place":[1,0],"want":[160.0,60.0],"at":[[40.0,160.0],[100.0,60.0]]}"#,
            r#"{"grid":"g1","kind":"boxes","place":[0,1],"slot":0,"want":[20.0,20.0],"at":[[40.0,20.0],[100.0,20.0]],"look":"house"}"#,
            r#"{"grid":"g1","kind":"table","place":[2,3],"want":[300.0,96.0],"at":[[44.0,300.0],[140.0,96.0]],"symbols":2,"look":"house"}"#,
        ] {
            let cell: Cell = serde_json::from_str(old).unwrap();
            assert_eq!(serde_json::to_string(&cell).unwrap(), old);
        }
    }

    #[test]
    fn a_tag_with_a_number_no_grid_can_have_is_no_tag() {
        let read = |place: &str| Cell::read(&format!(r#"{{"grid":"g","kind":"table","place":{place},"want":[1,1],"at":[[0,1],[0,1]]}}"#)).map(|c| c.place);
        assert_eq!(read("[9999,9999]"), Some([9999, 9999]));
        for place in ["", "[]", "[1]", "[1,2,3]", "[-1,0]", "[10000,0]", "[0,10000]", &format!("[{},0]", usize::MAX), &format!("[0,{}]", usize::MAX)] {
            assert_eq!(read(place), None, "{place}");
        }
    }

    #[test]
    fn degenerate_limits_and_nan_sort_keys_stay_safe() {
        for limits in [(500.0, 100.0), (100.0, 100.0)] {
            let solved = solve_axis(50.0, &tracks(&[(100.0, 50.0), (100.0, 50.0)]), Gap { want: 10.0, least: 5.0 }, limits);
            assert!(solved.spans.iter().all(|&(at, size)| at.is_finite() && size.is_finite() && size >= 0.0));

            let zero_need = solve_axis(50.0, &tracks(&[(100.0, 0.0), (100.0, 0.0)]), Gap { want: 10.0, least: 5.0 }, limits);
            assert!(zero_need.spans.iter().all(|&(at, size)| at.is_finite() && size.is_finite() && size >= 0.0));
        }

        let mut keys = [
            SortKey::Number(f64::NAN),
            SortKey::Number(10.0),
            SortKey::Empty,
            SortKey::Number(-5.0),
            SortKey::Text("a".into()),
            SortKey::Number(f64::NAN),
        ];
        keys.sort_by(|a, b| a.order(b, false));
        assert_eq!(keys.last(), Some(&SortKey::Empty));
        keys.sort_by(|a, b| a.order(b, true));
        assert_eq!(keys.last(), Some(&SortKey::Empty));
    }
}
