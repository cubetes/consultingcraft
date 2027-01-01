use crate::geometry::Rect;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortSide {
    North,
    South,
    East,
    West,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorStyle {
    Straight,
    Orthogonal,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutedConnector {
    pub style: ConnectorStyle,
    pub start_port: PortSide,
    pub end_port: PortSide,
    pub waypoints: Vec<Point>,
    pub total_length: f64,
    pub bends: usize,
}

fn port_point(rect: &Rect, side: PortSide) -> Point {
    match side {
        PortSide::North => Point { x: rect.center_x(), y: rect.top },
        PortSide::South => Point { x: rect.center_x(), y: rect.bottom() },
        PortSide::East => Point { x: rect.right(), y: rect.center_y() },
        PortSide::West => Point { x: rect.left, y: rect.center_y() },
    }
}

fn port_offset(p: Point, side: PortSide, dist: f64) -> Point {
    match side {
        PortSide::North => Point { x: p.x, y: p.y - dist },
        PortSide::South => Point { x: p.x, y: p.y + dist },
        PortSide::East => Point { x: p.x + dist, y: p.y },
        PortSide::West => Point { x: p.x - dist, y: p.y },
    }
}

fn choose_ports(source: &Rect, target: &Rect) -> (PortSide, PortSide) {
    let dx = target.center_x() - source.center_x();
    let dy = target.center_y() - source.center_y();
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            (PortSide::East, PortSide::West)
        } else {
            (PortSide::West, PortSide::East)
        }
    } else if dy >= 0.0 {
        (PortSide::South, PortSide::North)
    } else {
        (PortSide::North, PortSide::South)
    }
}

fn segment_hits_rect(a: Point, b: Point, r: &Rect) -> bool {
    let eps = 0.01;
    let min_x = a.x.min(b.x);
    let max_x = a.x.max(b.x);
    let min_y = a.y.min(b.y);
    let max_y = a.y.max(b.y);

    if (a.x - b.x).abs() < eps {
        // Vertical segment
        a.x > r.left + eps && a.x < r.right() - eps && max_y > r.top + eps && min_y < r.bottom() - eps
    } else if (a.y - b.y).abs() < eps {
        // Horizontal segment
        a.y > r.top + eps && a.y < r.bottom() - eps && max_x > r.left + eps && min_x < r.right() - eps
    } else {
        // Bounding-box conservative check for straight diagonals
        max_x > r.left + eps && min_x < r.right() - eps && max_y > r.top + eps && min_y < r.bottom() - eps
    }
}

fn dedup_collinear(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = out.last() {
            if (last.x - p.x).abs() < 0.01 && (last.y - p.y).abs() < 0.01 {
                continue;
            }
        }
        while out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let same_x = (a.x - b.x).abs() < 0.01 && (b.x - p.x).abs() < 0.01;
            let same_y = (a.y - b.y).abs() < 0.01 && (b.y - p.y).abs() < 0.01;
            if same_x || same_y {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

fn path_metrics(points: &[Point]) -> (f64, usize) {
    let mut length = 0.0;
    for w in points.windows(2) {
        length += ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt();
    }
    let bends = points.len().saturating_sub(2);
    (length, bends)
}

/// Extra length a bend is worth avoiding.
const BEND_COST: f64 = 40.0;
const SIDES: [PortSide; 4] = [PortSide::North, PortSide::West, PortSide::South, PortSide::East];

impl PortSide {
    /// The way out of the box.
    fn outward(self) -> (f64, f64) {
        match self {
            PortSide::North => (0.0, -1.0),
            PortSide::South => (0.0, 1.0),
            PortSide::East => (1.0, 0.0),
            PortSide::West => (-1.0, 0.0),
        }
    }

    fn is_sideways(self) -> bool {
        matches!(self, PortSide::East | PortSide::West)
    }
}

/// How far `to` lies ahead of someone who leaves `from` on this side.
fn ahead(from: Point, side: PortSide, to: Point) -> f64 {
    let (x, y) = side.outward();
    (to.x - from.x) * x + (to.y - from.y) * y
}

/// How many bends the elbow has that PowerPoint draws between two sides.
fn elbow_bends(start: Point, start_port: PortSide, end: Point, end_port: PortSide) -> usize {
    let is_ahead = ahead(start, start_port, end) > 0.0;
    if start_port == end_port {
        2
    } else if start_port.is_sideways() == end_port.is_sideways() {
        if is_ahead { 2 } else { 4 }
    } else if is_ahead && ahead(end, end_port, start) > 0.0 {
        1
    } else {
        3
    }
}

#[derive(Clone, Copy)]
struct HeapState {
    /// Column, row, whether it got there sideways, and the bends so far.
    at: (usize, usize, bool, usize),
    estimate: f64,
    cost: f64,
}

impl Eq for HeapState {}
impl PartialEq for HeapState {
    fn eq(&self, other: &Self) -> bool {
        self.estimate == other.estimate
    }
}
impl Ord for HeapState {
    fn cmp(&self, other: &Self) -> Ordering {
        other.estimate.total_cmp(&self.estimate)
    }
}
impl PartialOrd for HeapState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A* over the lines along the obstacles, for an elbow that PowerPoint can draw between these two sides.
fn elbow_route(source: &Rect, target: &Rect, obstacles: &[Rect], ports: (PortSide, PortSide), pad: f64) -> Option<Vec<Point>> {
    let (start, end) = (port_point(source, ports.0), port_point(target, ports.1));
    let most_bends = elbow_bends(start, ports.0, end, ports.1);
    // Closer together than the clearance, they share what there is.
    let share = if most_bends == 2 && ports.0 != ports.1 { 0.5 } else { 1.0 };
    let room = |way: f64| if way > 0.0 && ports.0 != ports.1 { pad.min(way * share) } else { pad };
    let (start_pad, end_pad) = (room(ahead(start, ports.0, end)), room(ahead(end, ports.1, start)));
    let (start_out, end_in) = (port_offset(start, ports.0, start_pad), port_offset(end, ports.1, end_pad));
    let blocks: Vec<Rect> = (obstacles.iter().map(|o| o.expanded(pad * 0.5)))
        .chain([source.expanded(start_pad * 0.5), target.expanded(end_pad * 0.5)])
        .collect();
    let is_blocked = |a: Point, b: Point| blocks.iter().any(|r| segment_hits_rect(a, b, r));
    if obstacles.iter().any(|o| segment_hits_rect(start, start_out, o) || segment_hits_rect(end, end_in, o)) {
        return None;
    }

    let middle = Point { x: (start_out.x + end_in.x) * 0.5, y: (start_out.y + end_in.y) * 0.5 };
    let lines = |ends: [f64; 3], sides: &dyn Fn(&Rect) -> [f64; 2]| {
        let mut lines: Vec<f64> = Vec::new();
        for line in ends.into_iter().chain(blocks.iter().flat_map(sides)) {
            if lines.iter().all(|l| (l - line).abs() >= 0.25) {
                lines.push(line);
            }
        }
        lines.sort_by(f64::total_cmp);
        lines
    };
    let xs = lines([start_out.x, end_in.x, middle.x], &|r| [r.left - 1.0, r.right() + 1.0]);
    let ys = lines([start_out.y, end_in.y, middle.y], &|r| [r.top - 1.0, r.bottom() + 1.0]);
    let nearest = |lines: &[f64], v: f64| (0..lines.len()).min_by(|&i, &j| (lines[i] - v).abs().total_cmp(&(lines[j] - v).abs())).unwrap_or(0);
    let goal = (nearest(&xs, end_in.x), nearest(&ys, end_in.y));
    let point = |ix: usize, iy: usize| Point { x: xs[ix], y: ys[iy] };
    let left_to_go = |p: Point| (p.x - xs[goal.0]).abs() + (p.y - ys[goal.1]).abs();
    // Of two ways alike, the one that bends in the middle.
    let bend_cost = |p: Point| BEND_COST + 0.02 * ((p.x - middle.x).abs() + (p.y - middle.y).abs());

    let first = (nearest(&xs, start_out.x), nearest(&ys, start_out.y), ports.0.is_sideways(), 0);
    let mut heap = BinaryHeap::from([HeapState { at: first, estimate: left_to_go(point(first.0, first.1)), cost: 0.0 }]);
    let mut best = HashMap::from([(first, 0.0)]);
    let mut came_from = HashMap::new();
    while let Some(HeapState { at, cost, .. }) = heap.pop() {
        let (ix, iy, sideways, bends) = at;
        if (ix, iy) == goal && sideways == ports.1.is_sideways() {
            let mut path = vec![end, end_in, point(ix, iy)];
            let mut at = at;
            while let Some(&before) = came_from.get(&at) {
                at = before;
                path.push(point(at.0, at.1));
            }
            path.extend([start_out, start]);
            path.reverse();
            return Some(dedup_collinear(path));
        }
        if best.get(&at).is_some_and(|b| b + 1e-6 < cost) {
            continue;
        }
        let here = point(ix, iy);
        let steps = [(ix.checked_sub(1), Some(iy), true), (Some(ix + 1), Some(iy), true), (Some(ix), iy.checked_sub(1), false), (Some(ix), Some(iy + 1), false)];
        let moves = steps.into_iter().filter_map(|(x, y, s)| Some((x.filter(|x| *x < xs.len())?, y.filter(|y| *y < ys.len())?, s)));
        // The last bend may be right at the goal.
        let turns = std::iter::once((ix, iy, !sideways)).filter(|_| (ix, iy) == goal);
        for (nx, ny, next_sideways) in moves.chain(turns) {
            let there = point(nx, ny);
            let is_bend = next_sideways != sideways;
            let next = (nx, ny, next_sideways, bends + usize::from(is_bend));
            if next.3 > most_bends || is_blocked(here, there) {
                continue;
            }
            let next_cost = cost + (there.x - here.x).abs() + (there.y - here.y).abs() + if is_bend { bend_cost(here) } else { 0.0 };
            if best.get(&next).is_none_or(|b| next_cost + 1e-6 < *b) {
                best.insert(next, next_cost);
                came_from.insert(next, at);
                heap.push(HeapState { at: next, estimate: next_cost + left_to_go(there), cost: next_cost });
            }
        }
    }
    None
}

/// Connects two boxes around the obstacles. The sides that face each other come first; when an elbow of PowerPoint does
/// not get through between them, it leaves or arrives on other sides.
pub fn route_connector(source: &Rect, target: &Rect, obstacles: &[Rect], style: ConnectorStyle, clearance_pt: f64) -> RoutedConnector {
    let pad = clearance_pt.max(4.0);
    let facing = choose_ports(source, target);
    let ends = |ports: (PortSide, PortSide)| (port_point(source, ports.0), port_point(target, ports.1));
    let routed = |ports: (PortSide, PortSide), waypoints: Vec<Point>| {
        let (total_length, bends) = path_metrics(&waypoints);
        RoutedConnector { style, start_port: ports.0, end_port: ports.1, waypoints, total_length, bends }
    };
    let (start, end) = ends(facing);
    if style == ConnectorStyle::Straight {
        return routed(facing, vec![start, end]);
    }
    let others: Vec<Rect> = obstacles.iter().filter(|o| o.id != source.id && o.id != target.id).cloned().collect();
    let way = |ports| elbow_route(source, target, &others, ports, pad).map(|waypoints| routed(ports, waypoints));
    let cost = |route: &RoutedConnector| route.total_length + route.bends as f64 * BEND_COST;
    let straight_on = (ahead(start, facing.0, end) > 0.0).then(|| way(facing)).flatten();
    straight_on
        .or_else(|| SIDES.iter().flat_map(|a| SIDES.map(|b| (*a, b))).filter_map(way).min_by(|a, b| cost(a).total_cmp(&cost(b))))
        // Boxed in or on top of each other: through whatever is there.
        .unwrap_or_else(|| {
            let turn = if facing.0.is_sideways() {
                let x = (start.x + end.x) * 0.5;
                [Point { x, y: start.y }, Point { x, y: end.y }]
            } else {
                let y = (start.y + end.y) * 0.5;
                [Point { x: start.x, y }, Point { x: end.x, y }]
            };
            routed(facing, dedup_collinear(vec![start, turn[0], turn[1], end]))
        })
}

/// Where PowerPoint draws an elbow connector, before it is mirrored and then turned clockwise around its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElbowFrame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl ElbowFrame {
    fn turned(&self, p: Point, degrees: f64) -> Point {
        let (x, y) = (self.left + self.width / 2.0, self.top + self.height / 2.0);
        let (sin, cos) = degrees.to_radians().sin_cos();
        Point { x: x + (p.x - x) * cos - (p.y - y) * sin, y: y + (p.x - x) * sin + (p.y - y) * cos }
    }

    /// From a point of the preset, which goes from (0, 0) to (width, height).
    fn to_slide(&self, x: f64, y: f64) -> Point {
        let x = if self.flip_h { self.width - x } else { x };
        let y = if self.flip_v { self.height - y } else { y };
        self.turned(Point { x: self.left + x, y: self.top + y }, self.rotation)
    }

    fn to_preset(&self, p: Point) -> Point {
        let p = self.turned(p, -self.rotation);
        let (x, y) = (p.x - self.left, p.y - self.top);
        Point { x: if self.flip_h { self.width - x } else { x }, y: if self.flip_v { self.height - y } else { y } }
    }
}

/// The adjust handles that make PowerPoint draw these waypoints: one for each stretch between the first and the last bend,
/// as a share of the frame.
pub fn elbow_handles(frame: &ElbowFrame, waypoints: &[Point]) -> Vec<f64> {
    if waypoints.len() < 3 || frame.width <= 0.0 || frame.height <= 0.0 {
        return Vec::new();
    }
    let bends = &waypoints[1..waypoints.len() - 2];
    let share = |(i, p): (usize, &Point)| {
        let p = frame.to_preset(*p);
        if i % 2 == 0 { p.x / frame.width } else { p.y / frame.height }
    };
    bends.iter().enumerate().map(share).collect()
}

/// The line PowerPoint draws with these handles: bentConnector2 to bentConnector5 have none to three.
pub fn elbow_path(frame: &ElbowFrame, handles: &[f64]) -> Vec<Point> {
    let (mut x, mut y) = (0.0, 0.0);
    let mut path = vec![(x, y)];
    for (i, handle) in handles.iter().enumerate() {
        if i % 2 == 0 {
            x = handle * frame.width;
        } else {
            y = handle * frame.height;
        }
        path.push((x, y));
    }
    path.push(if handles.len() % 2 == 0 { (frame.width, y) } else { (x, frame.height) });
    path.push((frame.width, frame.height));
    path.into_iter().map(|(x, y)| frame.to_slide(x, y)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(id: &str, left: f64, top: f64, width: f64, height: f64) -> Rect {
        Rect { id: id.into(), left, top, width, height }
    }

    fn route(source: &Rect, target: &Rect, obstacles: &[Rect]) -> RoutedConnector {
        route_connector(source, target, obstacles, ConnectorStyle::Orthogonal, 12.0)
    }

    fn is_same_path(a: &[Point], b: &[Point]) -> bool {
        let (a, b) = (dedup_collinear(a.to_vec()), dedup_collinear(b.to_vec()));
        a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5)
    }

    /// The frame PowerPoint would give an elbow with these ends, as if it neither turned nor mirrored it more than needed.
    fn frame(route: &RoutedConnector) -> ElbowFrame {
        let (start, end) = (route.waypoints[0], route.waypoints[route.waypoints.len() - 1]);
        let is_turned = matches!(route.start_port, PortSide::North | PortSide::South);
        let extent = |a: f64, b: f64| (b - a).abs().max(1.0);
        let (across, down) = (extent(start.x, end.x), extent(start.y, end.y));
        let (width, height) = if is_turned { (down, across) } else { (across, down) };
        let (x, y) = ((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
        // Turned by 90 degrees, the way along the frame runs down and the way across it runs to the left.
        let (flip_h, flip_v) = if is_turned { (end.y < start.y, end.x > start.x) } else { (end.x < start.x, end.y < start.y) };
        ElbowFrame { left: x - width / 2.0, top: y - height / 2.0, width, height, rotation: if is_turned { 90.0 } else { 0.0 }, flip_h, flip_v }
    }

    fn assert_is_clean(route: &RoutedConnector, boxes: &[Rect]) {
        for (i, step) in route.waypoints.windows(2).enumerate() {
            assert!((step[0].x - step[1].x).abs() < 0.01 || (step[0].y - step[1].y).abs() < 0.01, "slanted: {route:?}");
            for b in boxes {
                assert!(!segment_hits_rect(step[0], step[1], b), "step {i} runs through {}: {route:?}", b.id);
            }
        }
        let (start, end) = (route.waypoints[0], route.waypoints[route.waypoints.len() - 1]);
        assert!(route.bends <= elbow_bends(start, route.start_port, end, route.end_port), "PowerPoint cannot draw it: {route:?}");
    }

    #[test]
    fn a_free_way_is_straight_or_bends_in_the_middle() {
        let (a, b) = (rect("a", 100.0, 100.0, 100.0, 60.0), rect("b", 300.0, 100.0, 100.0, 60.0));
        assert_eq!(route(&a, &b, &[]).waypoints, [Point { x: 200.0, y: 130.0 }, Point { x: 300.0, y: 130.0 }]);
        let lower = Rect { top: 180.0, ..b.clone() };
        let bent = route(&a, &lower, &[]);
        assert_eq!((bent.bends, bent.waypoints[1].x), (2, 250.0));
        let close = Rect { left: 210.0, ..lower };
        assert_eq!(route(&a, &close, &[]).waypoints[1].x, 205.0, "also when they are closer than the clearance");
    }

    #[test]
    fn it_goes_around_what_is_in_the_way() {
        let (a, b) = (rect("a", 100.0, 200.0, 100.0, 60.0), rect("b", 500.0, 200.0, 100.0, 60.0));
        let wall = rect("wall", 300.0, 150.0, 80.0, 140.0);
        let around = route(&a, &b, std::slice::from_ref(&wall));
        assert_is_clean(&around, &[a.clone(), b.clone(), wall.clone()]);
        let nearest = around.waypoints.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!(nearest > wall.bottom() && nearest < wall.bottom() + 20.0, "below is the shorter way: {around:?}");

        let lower = Rect { top: 400.0, ..b.clone() };
        let post = rect("post", 330.0, 180.0, 40.0, 290.0);
        let shifted = route(&a, &lower, std::slice::from_ref(&post));
        assert_is_clean(&shifted, &[a, lower, post]);
        assert_eq!((shifted.start_port, shifted.end_port), (PortSide::South, PortSide::South));
    }

    #[test]
    fn a_box_dragged_across_the_slide_keeps_a_clean_connector() {
        let a = rect("a", 60.0, 220.0, 120.0, 60.0);
        let obstacles = [rect("o1", 260.0, 120.0, 100.0, 80.0), rect("o2", 420.0, 260.0, 140.0, 60.0), rect("o3", 620.0, 80.0, 60.0, 300.0)];
        for step in 0..=60 {
            let t = f64::from(step) / 60.0;
            let b = rect("b", 40.0 + t * 780.0, 20.0 + t * 440.0, 120.0, 60.0);
            let is_free = |o: &Rect| o.left > b.right() || o.right() < b.left || o.top > b.bottom() || o.bottom() < b.top;
            if !is_free(&a.expanded(14.0)) || !obstacles.iter().all(|o| is_free(&o.expanded(14.0))) {
                route(&a, &b, &obstacles); // It must not panic where the box lies on something.
                continue;
            }
            let routed = route(&a, &b, &obstacles);
            assert_is_clean(&routed, &[vec![a.clone(), b], obstacles.to_vec()].concat());
            if routed.bends > 0 {
                let frame = frame(&routed);
                let drawn = elbow_path(&frame, &elbow_handles(&frame, &routed.waypoints));
                assert!(is_same_path(&drawn, &routed.waypoints), "{drawn:?} is not {routed:?}");
            }
        }
    }

    #[test]
    fn the_handles_say_where_powerpoint_bends_the_line() {
        // bentConnector3 to bentConnector5 as the presets of DrawingML define them.
        let plain = ElbowFrame { left: 10.0, top: 20.0, width: 200.0, height: 100.0, rotation: 0.0, flip_h: false, flip_v: false };
        let at = |x: f64, y: f64| Point { x, y };
        let assert_drawn = |handles: &[f64], line: &[Point]| {
            let drawn = elbow_path(&plain, handles);
            assert!(drawn.len() == line.len() && is_same_path(&drawn, line), "{drawn:?}");
        };
        assert_drawn(&[], &[at(10.0, 20.0), at(210.0, 20.0), at(210.0, 120.0)]);
        assert_drawn(&[0.5], &[at(10.0, 20.0), at(110.0, 20.0), at(110.0, 120.0), at(210.0, 120.0)]);
        assert_drawn(&[1.1, 0.5], &[at(10.0, 20.0), at(230.0, 20.0), at(230.0, 70.0), at(210.0, 70.0), at(210.0, 120.0)]);
        let five = [at(10.0, 20.0), at(30.0, 20.0), at(30.0, 170.0), at(190.0, 170.0), at(190.0, 120.0), at(210.0, 120.0)];
        assert_drawn(&[0.1, 1.5, 0.9], &five);
        assert_eq!(elbow_handles(&plain, &five).iter().map(|h| (h * 100.0).round()).collect::<Vec<_>>(), [10.0, 150.0, 90.0]);

        // Two tops at the same height: the frame is one point high, turned and mirrored, and the handle far outside it.
        let bridge = ElbowFrame { left: 199.5, top: 0.0, width: 1.0, height: 200.0, rotation: 90.0, flip_h: true, flip_v: true };
        let drawn = elbow_path(&bridge, &[18.0]);
        assert_eq!(drawn.iter().map(|p| p.x.round()).collect::<Vec<_>>(), [100.0, 100.0, 300.0, 300.0]);
        assert!((drawn[1].y - drawn[0].y + 18.0).abs() < 1e-6, "it goes up first: {drawn:?}");
    }

    #[test]
    fn boxes_that_leave_no_way_still_get_a_line() {
        let a = rect("a", 100.0, 100.0, 100.0, 60.0);
        assert!(route(&a, &rect("b", 120.0, 110.0, 100.0, 60.0), &[]).waypoints.len() >= 2, "one on top of the other");
        let cage = [rect("n", 60.0, 60.0, 180.0, 36.0), rect("s", 60.0, 164.0, 180.0, 36.0), rect("w", 60.0, 60.0, 36.0, 140.0), rect("e", 204.0, 60.0, 36.0, 140.0)];
        assert!(route(&a, &rect("b", 500.0, 100.0, 100.0, 60.0), &cage).waypoints.len() >= 2);
    }

    #[test]
    fn elbow_handles_guards_short_waypoints_and_zero_size_frames() {
        let normal = ElbowFrame { left: 0.0, top: 0.0, width: 100.0, height: 50.0, rotation: 0.0, flip_h: false, flip_v: false };
        assert!(elbow_handles(&normal, &[]).is_empty());
        assert!(elbow_handles(&normal, &[Point { x: 0.0, y: 0.0 }, Point { x: 10.0, y: 0.0 }]).is_empty());

        let pts = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 5.0, y: 0.0 },
            Point { x: 5.0, y: 10.0 },
            Point { x: 10.0, y: 10.0 },
        ];
        let zero_w = ElbowFrame { width: 0.0, ..normal };
        let zero_h = ElbowFrame { height: 0.0, ..normal };
        assert!(elbow_handles(&zero_w, &pts).is_empty());
        assert!(elbow_handles(&zero_h, &pts).is_empty());
    }
}
