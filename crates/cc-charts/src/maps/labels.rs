//! Labels of a map: inside their area where they fit, else beside it with a thin line, else left out.

use super::data::{Point, Ring};
use super::place::{area_of, centroid};
use cc_ooxml::persistence::RectPtBaseline;

/// Left, top, right, bottom.
pub(crate) type Box4 = [f64; 4];

pub(crate) fn box4(r: RectPtBaseline) -> Box4 {
    [r.left, r.top, r.left + r.width, r.top + r.height]
}

/// The map in small cells, each with the number of its shape: "does this box lie in that country" is then a sum.
pub(crate) struct Raster {
    origin: Point,
    cell: f64,
    across: usize,
    down: usize,
    /// 0 is the sea, else the number of the shape and one.
    cells: Vec<u16>,
    land: Sum,
}

const CELL: f64 = 0.5;
/// Lies in every shape that is looked at, and in none.
const SEA: u16 = 0;

/// How many cells of one kind lie left of and above every cell.
struct Sum {
    x: usize,
    y: usize,
    across: usize,
    sums: Vec<u32>,
    down: usize,
}

impl Sum {
    fn new(cells: &[u16], width: usize, (x, y, across, down): (usize, usize, usize, usize), counts: impl Fn(u16) -> bool) -> Self {
        let mut sums = vec![0u32; (across + 1) * (down + 1)];
        for j in 0..down {
            let row = &cells[(y + j) * width + x..][..across];
            let mut run = 0;
            for (i, c) in row.iter().enumerate() {
                run += u32::from(counts(*c));
                sums[(j + 1) * (across + 1) + i + 1] = sums[j * (across + 1) + i + 1] + run;
            }
        }
        Sum { x, y, across, down, sums }
    }

    /// In the cells from (x0, y0) up to (x1, y1), as far as they are looked at.
    fn count(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> i32 {
        let at = |v: i32, from: usize, most: usize| (v - from as i32).clamp(0, most as i32) as usize;
        let (x0, x1) = (at(x0, self.x, self.across), at(x1, self.x, self.across));
        let (y0, y1) = (at(y0, self.y, self.down), at(y1, self.y, self.down));
        let s = |x: usize, y: usize| self.sums[y * (self.across + 1) + x] as i32;
        if x1 <= x0 || y1 <= y0 { 0 } else { s(x1, y1) - s(x0, y1) - s(x1, y0) + s(x0, y0) }
    }
}

impl Raster {
    pub(crate) fn new(frame: RectPtBaseline, shapes: &[Vec<Ring>]) -> Self {
        let cell_size = (frame.width.max(frame.height) / 2000.0).max(CELL);
        let (across, down) = ((frame.width / cell_size).ceil() as usize, (frame.height / cell_size).ceil() as usize);
        let mut cells = vec![SEA; across * down];
        let mut rows: Vec<Vec<f64>> = vec![Vec::new(); down];
        for (i, rings) in shapes.iter().enumerate() {
            for ring in rings {
                let cell = |p: Point| ((p.0 - frame.left) / cell_size - 0.5, (p.1 - frame.top) / cell_size - 0.5);
                let mut a = cell(ring[ring.len() - 1]);
                for b in ring.iter().map(|p| cell(*p)) {
                    let (low, high) = if a.1 < b.1 { (a, b) } else { (b, a) };
                    for y in low.1.ceil().max(0.0) as usize..(high.1.ceil().max(0.0) as usize).min(down) {
                        rows[y].push(low.0 + (y as f64 - low.1) * (high.0 - low.0) / (high.1 - low.1));
                    }
                    a = b;
                }
            }
            for (y, row) in rows.iter_mut().enumerate().filter(|(_, r)| !r.is_empty()) {
                row.sort_by(f64::total_cmp);
                for pair in row.chunks_exact(2) {
                    let (from, to) = (pair[0].ceil().max(0.0) as usize, (pair[1].ceil().max(0.0) as usize).min(across));
                    if from < to {
                        cells[y * across + from..y * across + to].fill(i as u16 + 1);
                    }
                }
                row.clear();
            }
        }
        let land = Sum::new(&cells, across, (0, 0, across, down), |c| c != SEA);
        Raster { origin: (frame.left, frame.top), cell: cell_size, across, down, cells, land }
    }

    #[cfg(test)]
    pub(crate) fn cell_size(&self) -> f64 {
        self.cell
    }

    fn cells_of(&self, b: Box4) -> [i32; 4] {
        [
            ((b[0] - self.origin.0) / self.cell).floor() as i32,
            ((b[1] - self.origin.1) / self.cell).floor() as i32,
            ((b[2] - self.origin.0) / self.cell).ceil() as i32,
            ((b[3] - self.origin.1) / self.cell).ceil() as i32,
        ]
    }

    /// Whether no shape reaches into the box.
    pub(crate) fn is_free(&self, b: Box4) -> bool {
        let [x0, y0, x1, y1] = self.cells_of(b);
        self.land.count(x0, y0, x1, y1) == 0
    }

    /// Whether the box lies in one single shape of these.
    fn is_in_one(&self, b: Box4, of: &[bool]) -> bool {
        let Some(shape) = self.at(((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0)).filter(|s| of[*s]) else { return false };
        let [x0, y0, x1, y1] = self.cells_of(b).map(|v| v.max(0) as usize);
        (y0..y1.min(self.down)).all(|y| self.cells[y * self.across + x0..y * self.across + x1.min(self.across)].iter().all(|c| *c == shape as u16 + 1))
    }

    /// The number of the shape at a point.
    pub(crate) fn at(&self, p: Point) -> Option<usize> {
        let (x, y) = ((p.0 - self.origin.0) / self.cell, (p.1 - self.origin.1) / self.cell);
        if x < 0.0 || y < 0.0 || x >= self.across as f64 || y >= self.down as f64 {
            return None;
        }
        (self.cells[y as usize * self.across + x as usize] as usize).checked_sub(1)
    }

    /// One shape alone, with its bounds.
    fn only(&self, shape: usize, bounds: Box4) -> Own<'_> {
        let [x0, y0, x1, y1] = self.cells_of(bounds);
        let (x0, y0) = (x0.clamp(0, self.across as i32) as usize, y0.clamp(0, self.down as i32) as usize);
        let (x1, y1) = (x1.clamp(0, self.across as i32) as usize, y1.clamp(0, self.down as i32) as usize);
        let window = (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
        Own { sum: Sum::new(&self.cells, self.across, window, |c| c == shape as u16 + 1), raster: self }
    }
}

struct Own<'a> {
    sum: Sum,
    raster: &'a Raster,
}

impl Own<'_> {
    /// Whether the box lies in the shape, but for a corner: no letter reaches into it.
    fn holds(&self, (x, y): Point, w: f64, h: f64) -> bool {
        let [x0, y0, x1, y1] = self.raster.cells_of([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]);
        let all = (x1 - x0) * (y1 - y0);
        all - self.sum.count(x0, y0, x1, y1) <= all / 200
    }

    fn bounds(&self) -> Box4 {
        let at = |v: usize, from: f64| from + v as f64 * self.raster.cell;
        let (o, s) = (self.raster.origin, &self.sum);
        [at(s.x, o.0), at(s.y, o.1), at(s.x + s.across, o.0), at(s.y + s.down, o.1)]
    }

    /// The middle of the best place for a box of w × h: much room around it, not far from the middle of the shape.
    fn place(&self, w: f64, h: f64, heart: Point, across: f64) -> Option<Point> {
        let b = self.bounds();
        let step = (w.min(h) / 6.0).max(self.raster.cell);
        let mut best: Option<(f64, Point)> = None;
        let (nx, ny) = (((b[2] - b[0] - w) / step).floor(), ((b[3] - b[1] - h) / step).floor());
        if nx < 0.0 || ny < 0.0 {
            return None;
        }
        for p in (0..=ny as usize).flat_map(|j| (0..=nx as usize).map(move |i| (b[0] + w / 2.0 + i as f64 * step, b[1] + h / 2.0 + j as f64 * step))) {
            let away = (p.0 - heart.0).hypot(p.1 - heart.1) / across * 0.35;
            if best.is_some_and(|(s, _)| 1.9 - away <= s) || !self.holds(p, w, h) {
                continue;
            }
            let room = [1.15, 1.3, 1.5, 1.7, 1.9].into_iter().take_while(|k| self.holds(p, w * k, h * k)).last().unwrap_or(1.0);
            if best.is_none_or(|(s, _)| room - away > s) {
                best = Some((room - away, p));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Points well inside the shape, where the line of a label may start. The first one has the most room around it.
    fn feet(&self, heart: Point) -> Vec<Point> {
        let b = self.bounds();
        let step = ((b[2] - b[0]).max(b[3] - b[1]) / 13.0).max(1.0);
        let grid = || {
            let (nx, ny) = (((b[2] - b[0]) / step) as usize, ((b[3] - b[1]) / step) as usize);
            (0..=ny).flat_map(move |j| (0..=nx).map(move |i| (b[0] + (i as f64 + 0.5) * step, b[1] + (j as f64 + 0.5) * step)))
        };
        let room = |p: Point| (1..40).map(f64::from).take_while(|m| self.holds(p, 2.0 * m, 2.0 * m)).last().unwrap_or(0.0);
        let widest = grid().map(|p| (room(p), p)).filter(|w| w.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = vec![widest.map_or(heart, |w| w.1)];
        for m in [4.5, 3.0, 2.0] {
            if out.len() < 4 {
                out.extend(grid().filter(|p| self.holds(*p, 2.0 * m, 2.0 * m)));
            }
        }
        out
    }
}

/// One way to write a label: its lines, and how large they are drawn.
#[derive(Debug, Clone)]
pub(crate) struct Fit {
    pub size: f64,
    pub lines: Vec<String>,
    /// So many of the letters are the name; the number after it is written lighter.
    pub strong: usize,
    pub w: f64,
    pub h: f64,
}

impl Fit {
    /// The name on its lines, and the number under it or, with `in_one`, after it.
    pub(crate) fn new(size: f64, name: &[&str], number: &str, in_one: bool) -> Self {
        let mut lines: Vec<String> = name.iter().map(|l| l.to_string()).collect();
        let mut wide: Vec<f64> = name.iter().map(|l| width(l, size) * 1.06).collect();
        let strong = lines.join("\r").encode_utf16().count();
        match (number.is_empty(), in_one) {
            (true, _) => {}
            (_, true) => {
                let last = lines.len() - 1;
                wide[last] += width(" ", size) + width(number, size);
                lines[last] = format!("{} {number}", lines[last]);
            }
            _ => {
                wide.push(width(number, size));
                lines.push(number.into());
            }
        }
        let h = size * (1.2 * lines.len() as f64 - 0.4);
        Fit { size, strong, w: wide.into_iter().fold(0.0, f64::max) + 2.0, h, lines }
    }
}

/// Of a sans serif font, close enough to place a label.
pub(crate) fn width(text: &str, size: f64) -> f64 {
    let one = |c: char| match c {
        '0'..='9' => 0.556,
        'm' | 'w' | 'M' | 'W' | '%' => 0.88,
        c if c.is_uppercase() => 0.68,
        ' ' | '.' | ',' | 'i' | 'l' | 'I' | '|' | '\'' | 'j' => 0.28,
        't' | 'f' | 'r' | '-' | '(' | ')' => 0.36,
        _ => 0.545,
    };
    text.chars().map(one).sum::<f64>() * size
}

pub(crate) struct Item<'a> {
    /// The number of its shape in the raster.
    pub shape: usize,
    pub rings: &'a [Ring],
    /// In the order they are tried.
    pub inside: Vec<Fit>,
    pub beside: Vec<Fit>,
    /// The middle and the radius of a circle: there a label stands exactly in the middle.
    pub round: Option<(Point, f64)>,
}

#[derive(Debug, Clone)]
pub(crate) struct Label {
    pub fit: Fit,
    /// The middle of its words.
    pub at: Point,
    /// Where its line begins and ends, for one that stands beside.
    pub line: Option<(Point, Point)>,
}

impl Label {
    fn bounds(&self) -> Box4 {
        let (w, h) = (self.fit.w / 2.0, self.fit.h / 2.0);
        [self.at.0 - w, self.at.1 - h, self.at.0 + w, self.at.1 + h]
    }
}

pub(crate) fn is_crossed(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| ((q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)) > 0.0;
    side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
}

/// How near two lines come to each other. Where they only just miss, they look crossed.
pub(crate) fn between((a, b): (Point, Point), (c, d): (Point, Point)) -> f64 {
    if is_crossed(a, b, c, d) {
        return 0.0;
    }
    let far = |p: Point, q: Point, r: Point| {
        let (x, y) = (r.0 - q.0, r.1 - q.1);
        let t = (((p.0 - q.0) * x + (p.1 - q.1) * y) / (x * x + y * y).max(1e-9)).clamp(0.0, 1.0);
        (p.0 - q.0 - t * x).hypot(p.1 - q.1 - t * y)
    };
    far(a, c, d).min(far(b, c, d)).min(far(c, a, b)).min(far(d, a, b))
}

pub(crate) fn grown(b: Box4, by: f64) -> Box4 {
    [b[0] - by, b[1] - by, b[2] + by, b[3] + by]
}

pub(crate) fn runs_through((p, q): (Point, Point), b: Box4) -> bool {
    let is_in = |p: Point| p.0 > b[0] && p.0 < b[2] && p.1 > b[1] && p.1 < b[3];
    is_in(p) || is_in(q) || is_crossed(p, q, (b[0], b[1]), (b[2], b[3])) || is_crossed(p, q, (b[0], b[3]), (b[2], b[1]))
}

pub(crate) fn overlap(a: Box4, b: Box4, gap: f64) -> bool {
    a[0] < b[2] + gap && b[0] < a[2] + gap && a[1] < b[3] + gap && b[1] < a[3] + gap
}

/// Between a label and what stands next to it.
const GAP: f64 = 3.0;
/// From a line to a word or to another line.
const CLEAR: f64 = 3.0;
/// So many tries without a gain, and the labels beside their areas stay as they are.
const TRIES: usize = 4;
/// Two lines that end nearer to each other look like one.
const ENDS: f64 = 10.0;

struct Spot {
    score: f64,
    label: Label,
}

/// Puts every label in its place; none for those without room. `taken` is what else stands on the map. A label beside its
/// area stands on the sea or, if that is far, on one of the `gray` shapes.
pub(crate) fn place(items: &[Item], raster: &Raster, gray: &[bool], frame: Box4, taken: &[Box4], reach: f64) -> Vec<Option<Label>> {
    let bounds = |rings: &[Ring]| {
        rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b: Box4, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
    };
    let own: Vec<Own> = items.iter().map(|i| raster.only(i.shape, bounds(i.rings))).collect();
    let mut boxes = taken.to_vec();
    let mut out: Vec<Option<Label>> = Vec::new();
    for (item, own) in items.iter().zip(&own) {
        let label = match item.round {
            Some((at, r)) => {
                let fits = |f: &&Fit| (f.w / 2.0).hypot(f.h / 2.0 - f.size * 0.1) < r - 0.8;
                item.inside.iter().find(fits).map(|f| Label { fit: f.clone(), at, line: None })
            }
            None => {
                let (heart, across) = (centroid(&item.rings[..1]), area_of(&item.rings[..1]).sqrt().max(1.0));
                // Well clear of the border in a smaller size, before one that comes near it.
                [2.5, 0.5].into_iter().flat_map(|clear| item.inside.iter().map(move |f| (clear, f))).find_map(|(clear, f)| {
                    let l = Label { fit: f.clone(), at: own.place(f.w + 2.0 * clear, f.h + 2.0 * clear, heart, across)?, line: None };
                    (!boxes.iter().any(|t| overlap(*t, l.bounds(), 2.0))).then_some(l)
                })
            }
        };
        let label = label.filter(|l| !taken.iter().any(|t| overlap(*t, l.bounds(), 0.0)));
        boxes.extend(label.as_ref().map(Label::bounds));
        out.push(label);
    }
    let options = |i: usize| -> Vec<Spot> {
        let (item, own) = (&items[i], &own[i]);
        let feet = own.feet(centroid(&item.rings[..1]));
        let around = bounds(item.rings);
        let mut spots = Vec::new();
        for (tried, fit) in item.beside.iter().enumerate() {
            let (w, h) = (fit.w / 2.0, fit.h / 2.0);
            let steps = |from: f64, to: f64| (0..=((to - from + 2.0 * reach) / 3.0) as i32).map(move |i| from - reach + f64::from(i) * 3.0);
            for at in steps(around[1], around[3]).flat_map(|y| steps(around[0], around[2]).map(move |x| (x, y))) {
                let b = [at.0 - w, at.1 - h, at.0 + w, at.1 + h];
                let is_out = b[0] < frame[0] || b[1] < frame[1] || b[2] > frame[2] || b[3] > frame[3];
                if is_out || boxes.iter().any(|t| overlap(*t, b, GAP)) {
                    continue;
                }
                let wider = [b[0] - 1.0, b[1] - 1.5, b[2] + 1.0, b[3] + 1.5];
                let on_gray = if raster.is_free(wider) { 0.0 } else { 60.0 };
                if on_gray > 0.0 && !raster.is_in_one(wider, gray) {
                    continue;
                }
                let end = |f: Point| (f.0.clamp(b[0] - 1.0, b[2] + 1.0), f.1.clamp(b[1] - 0.5, b[3] + 0.5));
                let far = |f: Point| (end(f).0 - f.0).hypot(end(f).1 - f.1);
                let first = feet[0];
                let foot = feet.iter().skip(1).copied().min_by(|p, q| far(*p).total_cmp(&far(*q))).filter(|p| far(*p) < far(first) - 2.0).unwrap_or(first);
                let long = far(foot);
                if long > reach {
                    continue;
                }
                // A line over another country is the last resort, and letters stand beside a line, not above its end.
                let to = end(foot);
                let parts = (long / 1.5).ceil();
                let on_way = (1..parts as usize).map(|k| k as f64 / parts).map(|t| (foot.0 + (to.0 - foot.0) * t, foot.1 + (to.1 - foot.1) * t));
                let foreign = on_way.filter(|p| raster.at(*p).is_some_and(|s| s != item.shape)).count() as f64;
                // A long one over other areas leads the eye astray: better no label.
                if foreign * 1.5 > reach * 0.8 {
                    continue;
                }
                let above = if to.0 > b[0] && to.0 < b[2] { 4.0 } else { 0.0 };
                let score = long + on_gray + foreign * 7.0 + above + (at.1 - foot.1).abs() * 0.15 + tried as f64 * 30.0;
                spots.push(Spot { score, label: Label { fit: fit.clone(), at, line: Some((foot, to)) } });
            }
        }
        spots.sort_by(|a, b| a.score.total_cmp(&b.score));
        // Where the nearest hundreds are taken, the rest is too far.
        spots.truncate(1000);
        spots
    };
    let options: Vec<(usize, Vec<Spot>)> = (0..items.len()).filter(|i| out[*i].is_none() && !items[*i].beside.is_empty()).map(|i| (i, options(i))).collect();
    let mut rest: Vec<&(usize, Vec<Spot>)> = options.iter().collect();
    // The ones with the worst first place choose first.
    rest.sort_by(|a, b| b.1.first().map_or(1e9, |s| s.score).total_cmp(&a.1.first().map_or(1e9, |s| s.score)));
    // Whoever found no place chooses first the next time, or else whoever got the worst one for its measure. The try with
    // the most labels counts, then the one with the shortest lines.
    let mut best: Option<(usize, f64, Vec<(usize, &Label)>)> = None;
    let mut in_vain = 0;
    while in_vain < TRIES {
        let (mut boxes, mut lines) = (boxes.clone(), Vec::<(Point, Point)>::new());
        let (mut placed, mut score, mut failed) = (Vec::new(), 0.0, Vec::new());
        let mut worst = (1.0, None);
        for (i, spots) in &rest {
            let hit = spots.iter().find(|s| {
                let (b, (from, to)) = (s.label.bounds(), s.label.line.expect("a line"));
                !boxes.iter().any(|t| overlap(*t, b, GAP) || runs_through((from, to), grown(*t, CLEAR)))
                    && !lines.iter().any(|l| runs_through(*l, grown(b, CLEAR)) || between(*l, (from, to)) < CLEAR || (l.1 .0 - to.0).hypot(l.1 .1 - to.1) < ENDS)
            });
            let Some(s) = hit else {
                failed.push(*i);
                continue;
            };
            boxes.push(s.label.bounds());
            lines.extend(s.label.line);
            placed.push((*i, &s.label));
            score += s.score;
            let lost = s.score - spots[0].score;
            if lost > worst.0 {
                worst = (lost, Some(*i));
            }
        }
        if best.as_ref().is_none_or(|b| (failed.len(), score) < (b.0, b.1)) {
            best = Some((failed.len(), score, placed));
            in_vain = 0;
        } else {
            in_vain += 1;
        }
        if failed.is_empty() {
            let Some(i) = worst.1 else { break };
            failed.push(i);
        }
        rest.sort_by_key(|r| !failed.contains(&r.0));
    }
    for (i, label) in best.into_iter().flat_map(|b| b.2) {
        out[i] = Some(label.clone());
    }
    out
}
