//! An icon from outside (M22) as one closed path for PowerPoint. The reader is strict: lines and fills in one color,
//! and anything it does not know refuses the whole file.

use std::collections::BTreeMap;

type Point = (f64, f64);
/// Two handles and the end of a step, as the icons of our diagrams have them. A straight step and the start have all
/// three the same.
pub type Step = [Point; 3];
/// A closed outline: where it starts, and steps that end there again.
type Loop = (Point, Vec<Step>);

pub const MOST_BYTES: usize = 64 * 1024;
const MOST_STEPS: usize = 2_000;
const MOST_ELEMENTS: usize = 64;
const DAMAGED: &str = "damaged";
const TOO_MANY: &str = "too many points";

/// One outline as the file has it.
struct Sub {
    start: Point,
    steps: Vec<Step>,
    closed: bool,
}

/// One painted element.
struct Part {
    subs: Vec<Sub>,
    fill: bool,
    /// Holes by the even-odd rule, not by which way the outlines run.
    evenodd: bool,
    /// Half the width of its line.
    line: Option<f64>,
}

#[derive(Clone)]
struct Paint {
    fill: Option<String>,
    stroke: Option<String>,
    width: f64,
    evenodd: bool,
}

/// One closed path, from -1 to 1 across the longer side of the icon's box, the first step being the start. The error
/// says what was wrong.
pub fn read(svg: &str) -> Result<Vec<Step>, &'static str> {
    if svg.len() > MOST_BYTES {
        return Err("too large");
    }
    let ([x, y, w, h], parts) = parse(svg)?;
    let loops = match parts.as_slice() {
        [] => return Err("nothing to draw"),
        // One filled element is taken as it is, edge for edge. Holes are told by what lies in what.
        // lean: outlines of one element that cross each other become holes there; trace those too if a set has them.
        [one] if one.line.is_none() => oriented(&one.subs, w.max(h)),
        _ => traced(&parts, [x, y, w, h])?,
    };
    if loops.is_empty() {
        return Err("nothing to draw");
    }
    if loops.len() > MOST_ELEMENTS || loops.iter().map(|l| l.1.len()).sum::<usize>() > MOST_STEPS + MOST_STEPS / 2 {
        return Err(TOO_MANY);
    }
    let (start, steps) = joined(loops);
    let half = w.max(h) / 2.0;
    let unit = |p: Point| ((p.0 - x - w / 2.0) / half, (p.1 - y - h / 2.0) / half);
    let mut out = vec![[unit(start); 3]];
    out.extend(steps.into_iter().map(|[a, b, end]| {
        let (mut a, b, end) = (unit(a), unit(b), unit(end));
        // Who draws it takes a first handle on the end for a straight line.
        if a == end && b != end {
            a = (end.0 + (b.0 - end.0) * 0.01, end.1 + (b.1 - end.1) * 0.01);
        }
        [a, b, end]
    }));
    // A tiny arc or box can give no number, or a huge one. Kept as "null", that would spoil every icon beside it.
    if !out.iter().flatten().all(|p| p.0.abs() <= 1e3 && p.1.abs() <= 1e3) {
        return Err(DAMAGED);
    }
    Ok(out)
}

// The file.

/// What an element may say besides how it is painted. `None` is an element we do not know.
fn says(element: &str) -> Option<&'static [&'static str]> {
    Some(match element {
        "svg" => &["xmlns", "xmlns:xlink", "viewBox", "width", "height", "version", "x", "y", "role", "aria-hidden", "focusable", "xml:space"],
        "g" | "title" | "desc" => &[],
        "path" => &["d"],
        "circle" => &["cx", "cy", "r"],
        "ellipse" => &["cx", "cy", "rx", "ry"],
        "rect" => &["x", "y", "width", "height", "rx", "ry"],
        "line" => &["x1", "y1", "x2", "y2"],
        "polyline" | "polygon" => &["points"],
        _ => return None,
    })
}

/// Of these only `fill-rule` changes what is filled, and none how wide a line is. We draw every end and corner round.
const PAINT: &[&str] = &["fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "fill-rule", "clip-rule", "id", "class"];

/// Name, attributes, whether it ends itself, and what follows.
type Tag<'a> = (&'a str, Vec<(&'a str, &'a str)>, bool, &'a str);

/// What stands after a `<`.
fn tag(text: &str) -> Result<Tag<'_>, &'static str> {
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_');
    let end = text.find(|c| !is_name(c)).filter(|&end| end > 0).ok_or(DAMAGED)?;
    let (name, mut rest) = text.split_at(end);
    let mut attributes: Vec<(&str, &str)> = Vec::new();
    loop {
        let next = rest.trim_start();
        if let Some(after) = next.strip_prefix("/>") {
            return Ok((name, attributes, true, after));
        }
        if let Some(after) = next.strip_prefix('>') {
            return Ok((name, attributes, false, after));
        }
        // An attribute stands apart from what is before it.
        if next.len() == rest.len() {
            return Err(DAMAGED);
        }
        let end = next.find(|c| !is_name(c)).filter(|&end| end > 0).ok_or(DAMAGED)?;
        let (key, after) = next.split_at(end);
        let after = after.trim_start().strip_prefix('=').ok_or(DAMAGED)?.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\'')).ok_or(DAMAGED)?;
        let (value, after) = after[1..].split_once(quote).ok_or(DAMAGED)?;
        // No entities: that is how a small file becomes a huge one.
        if value.contains(['<', '&']) || attributes.iter().any(|a| a.0 == key) {
            return Err(DAMAGED);
        }
        attributes.push((key, value));
        rest = after;
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|n| n.is_finite() && n.abs() <= 1e5)
}

/// One color, written one way. `None` paints nothing.
fn color(value: &str) -> Result<Option<String>, &'static str> {
    let value = value.to_ascii_lowercase();
    Ok(Some(match value.as_str() {
        "none" | "transparent" => return Ok(None),
        "currentcolor" => value,
        "black" => "#000000".into(),
        "white" => "#ffffff".into(),
        _ => match value.strip_prefix('#').filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit())) {
            Some(hex) if hex.len() == 6 => value,
            Some(hex) if hex.len() == 3 => format!("#{}", hex.chars().flat_map(|c| [c, c]).collect::<String>()),
            _ => return Err("a color we do not know"),
        },
    }))
}

/// The box of the icon and what is painted in it.
fn parse(svg: &str) -> Result<([f64; 4], Vec<Part>), &'static str> {
    let mut rest = svg.trim_start_matches('\u{feff}');
    if let Some(after) = rest.strip_prefix("<?xml ") {
        rest = after.split_once("?>").ok_or(DAMAGED)?.1;
    }
    let mut open: Vec<(&str, Paint)> = Vec::new();
    let (mut view, mut ink, mut parts, mut steps, mut done) = (None, None::<String>, Vec::new(), 0, false);
    while let Some(at) = rest.find('<') {
        let is_words = open.last().is_some_and(|o| matches!(o.0, "title" | "desc"));
        if !is_words && !rest[..at].trim().is_empty() {
            return Err("text");
        }
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix("!--") {
            rest = after.split_once("-->").ok_or(DAMAGED)?.1;
            continue;
        }
        if rest.starts_with(['!', '?']) {
            return Err("more than an icon");
        }
        if let Some(after) = rest.strip_prefix('/') {
            let (name, after) = after.split_once('>').ok_or(DAMAGED)?;
            if open.pop().map(|o| o.0) != Some(name.trim_end()) {
                return Err(DAMAGED);
            }
            done = open.is_empty();
            rest = after;
            continue;
        }
        let (name, attributes, is_empty, after) = tag(rest)?;
        rest = after;
        let own = says(name).ok_or("something that is not a line or a fill")?;
        let parent = open.last().map(|o| o.0);
        let is_placed = match parent {
            None => name == "svg" && !done,
            Some("title" | "desc") => false,
            Some(parent) => name != "svg" && (matches!(parent, "svg" | "g") || matches!(name, "title" | "desc")),
        };
        if !is_placed || attributes.iter().any(|a| !own.contains(&a.0) && !PAINT.contains(&a.0)) {
            return Err("something that is not a line or a fill");
        }
        let said = |key: &str| attributes.iter().find(|a| a.0 == key).map(|a| a.1);
        let mut paint = open.last().map_or(Paint { fill: Some("#000000".into()), stroke: None, width: 1.0, evenodd: false }, |o| o.1.clone());
        if let Some(value) = said("fill") {
            paint.fill = color(value)?;
        }
        if let Some(value) = said("stroke") {
            paint.stroke = color(value)?;
        }
        if let Some(value) = said("stroke-width") {
            paint.width = number(value).filter(|w| *w >= 0.0).ok_or(DAMAGED)?;
        }
        if let Some(value) = said("fill-rule") {
            paint.evenodd = value == "evenodd";
        }
        if name == "svg" {
            let all: Vec<f64> = said("viewBox").unwrap_or("").split([' ', ',']).filter(|p| !p.is_empty()).map(number).collect::<Option<_>>().ok_or(DAMAGED)?;
            view = <[f64; 4]>::try_from(all).ok().filter(|v| v[2] > 0.0 && v[3] > 0.0);
            view.ok_or("no box")?;
        }
        let n = |key: &str| said(key).map_or(Some(0.0), number).ok_or(DAMAGED);
        // Every shape is written as a path, so there is one reader.
        let data = match name {
            "path" => Some(said("d").unwrap_or("").to_string()),
            "circle" | "ellipse" => {
                let (rx, ry) = if name == "circle" { (n("r")?, n("r")?) } else { (n("rx")?, n("ry")?) };
                let (left, y) = (n("cx")? - rx, n("cy")?);
                (rx > 0.0 && ry > 0.0).then(|| format!("M{left} {y}a{rx} {ry} 0 1 0 {d} 0a{rx} {ry} 0 1 0 -{d} 0z", d = 2.0 * rx))
            }
            "rect" => {
                let (x, y, w, h) = (n("x")?, n("y")?, n("width")?, n("height")?);
                let rx = said("rx").or(said("ry")).map_or(Some(0.0), number).ok_or(DAMAGED)?.clamp(0.0, (w / 2.0).max(0.0));
                let ry = said("ry").or(said("rx")).map_or(Some(0.0), number).ok_or(DAMAGED)?.clamp(0.0, (h / 2.0).max(0.0));
                let (right, bottom) = (x + w, y + h);
                (w > 0.0 && h > 0.0).then(|| {
                    format!(
                        "M{} {y}H{}A{rx} {ry} 0 0 1 {right} {}V{}A{rx} {ry} 0 0 1 {} {bottom}H{}A{rx} {ry} 0 0 1 {x} {}V{}A{rx} {ry} 0 0 1 {} {y}z",
                        x + rx, right - rx, y + ry, bottom - ry, right - rx, x + rx, bottom - ry, y + ry, x + rx
                    )
                })
            }
            "line" => Some(format!("M{} {}L{} {}", n("x1")?, n("y1")?, n("x2")?, n("y2")?)),
            "polyline" | "polygon" => {
                let points = said("points").unwrap_or("").trim();
                if !points.bytes().all(|b| b.is_ascii_digit() || b".-+eE, \t\r\n".contains(&b)) {
                    return Err(DAMAGED);
                }
                (!points.is_empty()).then(|| format!("M{points}{}", if name == "polygon" { "z" } else { "" }))
            }
            _ => None,
        };
        if let Some(data) = data {
            // A single line has no inside.
            let fill = paint.fill.clone().filter(|_| name != "line");
            let line = paint.stroke.clone().filter(|_| paint.width > 0.0);
            for used in [&fill, &line].into_iter().flatten() {
                if ink.get_or_insert_with(|| used.clone()) != used {
                    return Err("more than one color");
                }
            }
            if fill.is_some() || line.is_some() {
                let subs = path(&data)?;
                steps += subs.iter().map(|s| s.steps.len()).sum::<usize>();
                parts.push(Part { subs, fill: fill.is_some(), evenodd: paint.evenodd, line: line.map(|_| paint.width / 2.0) });
                if steps > MOST_STEPS || parts.len() > MOST_ELEMENTS {
                    return Err(TOO_MANY);
                }
            }
        }
        if !is_empty {
            open.push((name, paint));
        } else if open.is_empty() {
            done = true;
        }
    }
    if !done || !rest.trim().is_empty() {
        return Err(DAMAGED);
    }
    Ok((view.ok_or("no box")?, parts))
}

/// The numbers and letters of a path.
struct Scan<'a>(&'a [u8]);

impl Scan<'_> {
    fn next(&mut self) -> Option<u8> {
        while let [first, rest @ ..] = self.0 {
            if !first.is_ascii_whitespace() && *first != b',' {
                return Some(*first);
            }
            self.0 = rest;
        }
        None
    }

    fn take(&mut self, count: usize) {
        self.0 = &self.0[count..];
    }

    fn number(&mut self) -> Result<f64, &'static str> {
        self.next().ok_or(DAMAGED)?;
        let text = self.0;
        let mut end = usize::from(matches!(text[0], b'+' | b'-'));
        let digits = |end: &mut usize| {
            while text.get(*end).is_some_and(u8::is_ascii_digit) {
                *end += 1;
            }
        };
        digits(&mut end);
        if text.get(end) == Some(&b'.') {
            end += 1;
            digits(&mut end);
        }
        if matches!(text.get(end), Some(b'e' | b'E')) {
            let mut after = end + 1;
            after += usize::from(matches!(text.get(after), Some(b'+' | b'-')));
            if text.get(after).is_some_and(u8::is_ascii_digit) {
                end = after;
                digits(&mut end);
            }
        }
        let found = std::str::from_utf8(&text[..end]).ok().and_then(number).ok_or(DAMAGED)?;
        self.take(end);
        Ok(found)
    }

    /// The two flags of an arc can stand without a space.
    fn flag(&mut self) -> Result<bool, &'static str> {
        let flag = match self.next() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(DAMAGED),
        };
        self.take(1);
        Ok(flag)
    }

    fn point(&mut self, from: Point) -> Result<Point, &'static str> {
        Ok((from.0 + self.number()?, from.1 + self.number()?))
    }
}

/// The outlines of a path.
fn path(data: &str) -> Result<Vec<Sub>, &'static str> {
    let mut scan = Scan(data.as_bytes());
    let mut out: Vec<Sub> = Vec::new();
    let (mut at, mut start, mut command) = ((0.0, 0.0), (0.0, 0.0), 0u8);
    // Of the last curve, for the ones that mirror it.
    let mut handle: Option<(u8, Point)> = None;
    while let Some(next) = scan.next() {
        if next.is_ascii_alphabetic() {
            command = next;
            scan.take(1);
        } else {
            command = match command {
                0 | b'z' | b'Z' => return Err(DAMAGED),
                // What follows a move are lines.
                b'M' => b'L',
                b'm' => b'l',
                same => same,
            };
        }
        let kind = command.to_ascii_lowercase();
        let base = if command.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        if kind == b'm' {
            start = scan.point(base)?;
            at = start;
            out.push(Sub { start, steps: Vec::new(), closed: false });
            handle = None;
            continue;
        }
        let sub = out.last_mut().ok_or(DAMAGED)?;
        if kind == b'z' {
            sub.closed = true;
            at = start;
            handle = None;
            continue;
        }
        // What follows a closed outline without a move begins at its start.
        if sub.closed {
            out.push(Sub { start, steps: Vec::new(), closed: false });
        }
        let steps = &mut out.last_mut().ok_or(DAMAGED)?.steps;
        let mirrored = |kinds: &[u8]| handle.filter(|h| kinds.contains(&h.0)).map_or(at, |(_, h)| (2.0 * at.0 - h.0, 2.0 * at.1 - h.1));
        let third = |a: Point, b: Point| (a.0 + 2.0 / 3.0 * (b.0 - a.0), a.1 + 2.0 / 3.0 * (b.1 - a.1));
        let mut last = None;
        match kind {
            b'l' => at = scan.point(base)?,
            b'h' => at = (base.0 + scan.number()?, at.1),
            b'v' => at = (at.0, base.1 + scan.number()?),
            b'c' | b's' => {
                let first = if kind == b'c' { scan.point(base)? } else { mirrored(b"cs") };
                let (second, end) = (scan.point(base)?, scan.point(base)?);
                steps.push([first, second, end]);
                (at, last) = (end, Some((kind, second)));
            }
            b'q' | b't' => {
                let pull = if kind == b'q' { scan.point(base)? } else { mirrored(b"qt") };
                let end = scan.point(base)?;
                steps.push([third(at, pull), third(end, pull), end]);
                (at, last) = (end, Some((kind, pull)));
            }
            b'a' => {
                let (rx, ry, turn) = (scan.number()?, scan.number()?, scan.number()?);
                let (large, sweep) = (scan.flag()?, scan.flag()?);
                let end = scan.point(base)?;
                steps.extend(arc(at, (rx.abs(), ry.abs()), turn, large, sweep, end));
                at = end;
            }
            _ => return Err(DAMAGED),
        }
        if matches!(kind, b'l' | b'h' | b'v') {
            steps.push([at; 3]);
        }
        handle = last;
    }
    Ok(out)
}

/// An arc of SVG as curves of a quarter at most.
fn arc(from: Point, (rx, ry): (f64, f64), turn: f64, large: bool, clockwise: bool, to: Point) -> Vec<Step> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    if from == to {
        return Vec::new();
    }
    if rx == 0.0 || ry == 0.0 {
        return vec![[to; 3]];
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (u, v) = (cos * dx + sin * dy, cos * dy - sin * dx);
    let grow = (u * u / (rx * rx) + v * v / (ry * ry)).sqrt().max(1.0);
    let (rx, ry) = (rx * grow, ry * grow);
    let rest = ((rx * rx * ry * ry - rx * rx * v * v - ry * ry * u * u) / (rx * rx * v * v + ry * ry * u * u)).max(0.0);
    let f = if large == clockwise { -rest.sqrt() } else { rest.sqrt() };
    let (cu, cv) = (f * rx * v / ry, -f * ry * u / rx);
    let center = (cos * cu - sin * cv + (from.0 + to.0) / 2.0, sin * cu + cos * cv + (from.1 + to.1) / 2.0);
    let begin = ((v - cv) / ry).atan2((u - cu) / rx);
    let mut sweep = ((-v - cv) / ry).atan2((-u - cu) / rx) - begin;
    if clockwise && sweep < 0.0 {
        sweep += TAU;
    }
    if !clockwise && sweep > 0.0 {
        sweep -= TAU;
    }
    let count = (sweep.abs() / FRAC_PI_2 - 1e-3).ceil().max(1.0);
    let k = 4.0 / 3.0 * (sweep / count / 4.0).tan();
    let at = |a: f64, b: f64| (center.0 + cos * rx * a - sin * ry * b, center.1 + sin * rx * a + cos * ry * b);
    (0..count as usize)
        .map(|i| {
            let (a, b) = (begin + sweep * i as f64 / count, begin + sweep * (i + 1) as f64 / count);
            let end = if i + 1 == count as usize { to } else { at(b.cos(), b.sin()) };
            [at(a.cos() - k * a.sin(), a.sin() + k * a.cos()), at(b.cos() + k * b.sin(), b.sin() - k * b.cos()), end]
        })
        .collect()
}

// Geometry.

fn far(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The outline as points, a curve cut into pieces no longer than `piece` or so.
fn flat(start: Point, steps: &[Step], piece: f64) -> Vec<Point> {
    let mut at = start;
    let mut out = vec![at];
    for &[a, b, end] in steps {
        if a == end && b == end {
            out.push(end);
        } else {
            let count = ((far(at, a) + far(a, b) + far(b, end)) / piece).ceil().clamp(1.0, 48.0) as usize;
            out.extend((1..=count).map(|i| {
                let t = i as f64 / count as f64;
                let u = 1.0 - t;
                let mix = |p: f64, q: f64, r: f64, s: f64| u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s;
                (mix(at.0, a.0, b.0, end.0), mix(at.1, a.1, b.1, end.1))
            }));
        }
        at = end;
    }
    out
}

fn signed_area(points: &[Point]) -> f64 {
    (0..points.len()).map(|i| points[i].0 * points[(i + 1) % points.len()].1 - points[(i + 1) % points.len()].0 * points[i].1).sum::<f64>() / 2.0
}

fn is_in(point: Point, points: &[Point]) -> bool {
    (0..points.len()).fold(false, |is, i| {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        is != ((a.1 > point.1) != (b.1 > point.1) && point.0 < a.0 + (point.1 - a.1) / (b.1 - a.1) * (b.0 - a.0))
    })
}

/// The same outline walked the other way.
fn turned((start, steps): Loop) -> Loop {
    let back = (0..steps.len())
        .rev()
        .map(|i| {
            let [a, b, end] = steps[i];
            let to = if i == 0 { start } else { steps[i - 1][2] };
            if a == end && b == end {
                [to; 3]
            } else {
                [b, a, to]
            }
        })
        .collect();
    (start, back)
}

/// The outlines of one filled element, closed, holes running the other way round.
fn oriented(subs: &[Sub], size: f64) -> Vec<Loop> {
    let tiny = size * 1e-6;
    let loops: Vec<Loop> = subs
        .iter()
        .filter_map(|sub| {
            let (mut at, mut steps) = (sub.start, Vec::new());
            for &step in &sub.steps {
                if step.iter().any(|&p| far(p, at) > tiny) {
                    steps.push(step);
                    at = step[2];
                }
            }
            match steps.last_mut() {
                Some(last) if far(at, sub.start) <= tiny => {
                    *last = if last[0] == last[2] { [sub.start; 3] } else { [last[0], last[1], sub.start] };
                }
                _ => steps.push([sub.start; 3]),
            }
            (steps.len() >= 2).then_some((sub.start, steps))
        })
        .collect();
    let flats: Vec<Vec<Point>> = loops.iter().map(|l| flat(l.0, &l.1, size / 100.0)).collect();
    let areas: Vec<f64> = flats.iter().map(|f| signed_area(f)).collect();
    loops
        .into_iter()
        .enumerate()
        .filter(|&(i, _)| areas[i].abs() > size * size * 1e-6)
        .map(|(i, one)| {
            let depth = (0..flats.len()).filter(|&j| j != i && areas[j].abs() > areas[i].abs() && is_in(flats[i][0], &flats[j])).count();
            if (areas[i] > 0.0) == (depth % 2 == 0) {
                one
            } else {
                turned(one)
            }
        })
        .collect()
}

/// All outlines as one closed path: a line leads to the next and back, and has no width.
fn joined(mut loops: Vec<Loop>) -> Loop {
    let (start, mut one) = loops.remove(0);
    while !loops.is_empty() {
        let stops: Vec<Point> = std::iter::once(start).chain(one.iter().map(|s| s[2])).collect();
        let mut best = (f64::MAX, 0, 0, 0);
        for (which, other) in loops.iter().enumerate() {
            for (to, step) in other.1.iter().enumerate() {
                for (from, &stop) in stops.iter().enumerate() {
                    let (dx, dy) = (stop.0 - step[2].0, stop.1 - step[2].1);
                    let gap = dx * dx + dy * dy;
                    if gap < best.0 {
                        best = (gap, which, to, from);
                    }
                }
            }
        }
        let (_, which, to, from) = best;
        let other = loops.remove(which).1;
        let (there, here) = (other[to][2], stops[from]);
        let round = std::iter::once([there; 3]).chain(other[to + 1..].iter().chain(&other[..=to]).copied()).chain([[here; 3]]);
        one.splice(from..from, round);
    }
    (start, one)
}

// Lines as shapes. What is inside is found on a fine grid: within half a width of a line, or in a filled part. The
// edge of that is then followed, and drawn again with few points. This way round ends, corners, crossing lines and
// dots all come out right, with no case of their own.

const CELLS: f64 = 384.0;
/// Cells looked at for one icon. A drawn icon needs a few hundred thousand.
const MOST_WORK: usize = 12_000_000;

struct Grid {
    origin: Point,
    cell: f64,
    nx: usize,
    ny: usize,
    work: usize,
}

impl Grid {
    fn at(&self, x: usize, y: usize) -> Point {
        (self.origin.0 + x as f64 * self.cell, self.origin.1 + y as f64 * self.cell)
    }

    /// Lowers `field` near the line from `a` to `b` to the distance from it, less `radius`.
    fn near(&mut self, field: &mut [f64], a: Point, b: Point, radius: f64) -> Result<(), &'static str> {
        // In short pieces, so that a long slanted line does not make us look at the whole box.
        let count = (far(a, b) / (16.0 * self.cell)).ceil().max(1.0);
        let reach = radius + 2.0 * self.cell;
        for i in 0..count as usize {
            let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let (p, q) = (at(i as f64 / count), at((i + 1) as f64 / count));
            let index = |v: f64, origin: f64, most: usize| (((v - origin) / self.cell).max(0.0) as usize).min(most - 1);
            let x = index(p.0.min(q.0) - reach, self.origin.0, self.nx)..=index(p.0.max(q.0) + reach, self.origin.0, self.nx);
            let y = index(p.1.min(q.1) - reach, self.origin.1, self.ny)..=index(p.1.max(q.1) + reach, self.origin.1, self.ny);
            self.work += x.clone().count() * y.clone().count();
            if self.work > MOST_WORK {
                return Err(TOO_MANY);
            }
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let long = dx * dx + dy * dy;
            for y in y {
                for x in x.clone() {
                    let c = self.at(x, y);
                    let t = if long > 0.0 { (((c.0 - p.0) * dx + (c.1 - p.1) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                    let value = far(c, (p.0 + dx * t, p.1 + dy * t)) - radius;
                    let found = &mut field[y * self.nx + x];
                    *found = found.min(value);
                }
            }
        }
        Ok(())
    }

    /// Which cells lie in these outlines, by the rule that counts which way they run, or by the even-odd one.
    fn inside(&self, outlines: &[Vec<Point>], evenodd: bool) -> Vec<bool> {
        let mut crossings: Vec<Vec<(f64, i32)>> = vec![Vec::new(); self.ny];
        for points in outlines {
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                if a.1 == b.1 {
                    continue;
                }
                let first = ((a.1.min(b.1) - self.origin.1) / self.cell).ceil().max(0.0) as usize;
                for (y, row) in crossings.iter_mut().enumerate().skip(first) {
                    let height = self.at(0, y).1;
                    if height < a.1.min(b.1) {
                        continue;
                    }
                    if height >= a.1.max(b.1) {
                        break;
                    }
                    row.push((a.0 + (height - a.1) / (b.1 - a.1) * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }));
                }
            }
        }
        let mut out = vec![false; self.nx * self.ny];
        for (y, row) in crossings.iter_mut().enumerate() {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut winding, mut next) = (0, 0);
            for x in 0..self.nx {
                while next < row.len() && row[next].0 <= self.at(x, y).0 {
                    winding += row[next].1;
                    next += 1;
                }
                out[y * self.nx + x] = if evenodd { winding % 2 != 0 } else { winding != 0 };
            }
        }
        out
    }
}

/// The edge of everything painted, as outlines that do not cross. Holes run the other way round by themselves.
fn traced(parts: &[Part], [x, y, w, h]: [f64; 4]) -> Result<Vec<Loop>, &'static str> {
    let points = || parts.iter().flat_map(|p| &p.subs).flat_map(|s| std::iter::once(s.start).chain(s.steps.iter().flatten().copied()));
    let lo = points().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let hi = points().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    let widest = parts.iter().filter_map(|p| p.line).fold(0.0, f64::max);
    if lo.0 < x - w || lo.1 < y - h || hi.0 > x + 2.0 * w || hi.1 > y + 2.0 * h || widest > w.max(h) {
        return Err("outside its box");
    }
    let cell = ((hi.0 - lo.0).max(hi.1 - lo.1) + 2.0 * widest) / CELLS;
    if cell <= 0.0 {
        return Err("nothing to draw");
    }
    let origin = (lo.0 - widest - 3.0 * cell, lo.1 - widest - 3.0 * cell);
    let cells = |lo: f64, hi: f64| ((hi - lo + 2.0 * widest) / cell) as usize + 8;
    let mut grid = Grid { origin, cell, nx: cells(lo.0, hi.0), ny: cells(lo.1, hi.1), work: 0 };
    // Below zero is inside.
    let mut field = vec![2.0 * cell; grid.nx * grid.ny];
    for part in parts {
        let outlines: Vec<Vec<Point>> = part.subs.iter().map(|s| flat(s.start, &s.steps, 2.0 * cell)).collect();
        if let Some(radius) = part.line {
            for (sub, points) in part.subs.iter().zip(&outlines) {
                for pair in points.windows(2) {
                    grid.near(&mut field, pair[0], pair[1], radius)?;
                }
                if sub.closed {
                    grid.near(&mut field, points[points.len() - 1], points[0], radius)?;
                }
            }
        }
        if part.fill {
            let mut edge = vec![2.0 * cell; field.len()];
            for points in &outlines {
                for i in 0..points.len() {
                    grid.near(&mut edge, points[i], points[(i + 1) % points.len()], 0.0)?;
                }
            }
            for ((value, edge), is_inside) in field.iter_mut().zip(edge).zip(grid.inside(&outlines, part.evenodd)) {
                *value = value.min(if is_inside { -edge } else { edge });
            }
        }
    }
    let size = w.max(h);
    Ok(followed(&grid, &field)
        .into_iter()
        .filter(|points| signed_area(points).abs() > size * size * 1e-4)
        .filter_map(|points| {
            let few = thinned(&points, size / 1200.0);
            (few.len() >= 3).then(|| curved(&few, size / 14.0))
        })
        .collect())
}

/// The lines where the field crosses zero, each a closed round with the inside on the same hand (marching squares).
fn followed(grid: &Grid, field: &[f64]) -> Vec<Vec<Point>> {
    let nx = grid.nx;
    // By the grid line a crossing lies on: where it is, and where the edge goes from there.
    let mut next = BTreeMap::new();
    let mut place = BTreeMap::new();
    for y in 0..grid.ny - 1 {
        for x in 0..nx - 1 {
            let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let values = corners.map(|(x, y)| field[y * nx + x]);
            let inside = values.map(|v| v < 0.0);
            // Top, right, bottom, left.
            let lines = [(y * nx + x) * 2, (y * nx + x + 1) * 2 + 1, ((y + 1) * nx + x) * 2, (y * nx + x) * 2 + 1];
            for k in 0..4 {
                let after = (k + 1) % 4;
                if inside[k] == inside[after] {
                    continue;
                }
                let t = values[k] / (values[k] - values[after]);
                let (a, b) = (grid.at(corners[k].0, corners[k].1), grid.at(corners[after].0, corners[after].1));
                place.insert(lines[k], (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
                if inside[k] {
                    continue;
                }
                let ends: Vec<usize> = (0..4).filter(|&e| inside[e] && !inside[(e + 1) % 4]).collect();
                let to = match ends[..] {
                    [only] => only,
                    // Two corners across from each other are in: the middle says whether they hang together.
                    _ if values.iter().sum::<f64>() < 0.0 => (k + 3) % 4,
                    _ => (k + 1) % 4,
                };
                next.insert(lines[k], lines[to]);
            }
        }
    }
    let mut rounds = Vec::new();
    while let Some((&first, _)) = next.first_key_value() {
        let (mut at, mut round) = (first, Vec::new());
        while let Some(to) = next.remove(&at) {
            round.push(place[&at]);
            at = to;
        }
        rounds.push(round);
    }
    rounds
}

/// The round with only the points that matter (Ramer, Douglas, Peucker).
fn thinned(points: &[Point], by: f64) -> Vec<Point> {
    let n = points.len();
    let opposite = (0..n).max_by(|&a, &b| far(points[0], points[a]).total_cmp(&far(points[0], points[b]))).unwrap_or(0);
    let mut keep = vec![false; n];
    let mut spans = vec![(0, opposite), (opposite, n)];
    while let Some((from, to)) = spans.pop() {
        keep[from] = true;
        let (a, b) = (points[from], points[to % n]);
        let long = far(a, b).max(f64::MIN_POSITIVE);
        let off = |i: usize| ((b.0 - a.0) * (points[i].1 - a.1) - (b.1 - a.1) * (points[i].0 - a.0)).abs() / long;
        if let Some(worst) = (from + 1..to).max_by(|&i, &j| off(i).total_cmp(&off(j))).filter(|&i| off(i) > by) {
            spans.extend([(from, worst), (worst, to)]);
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| points[i]).collect()
}

/// A long piece is a straight line. Short ones are curves through their points, except at a corner.
fn curved(points: &[Point], long: f64) -> Loop {
    let n = points.len();
    let p = |i: usize| points[i % n];
    let toward = |a: Point, b: Point| {
        let d = far(a, b).max(f64::MIN_POSITIVE);
        ((b.0 - a.0) / d, (b.1 - a.1) / d)
    };
    let is_long = |i: usize| far(p(i), p(i + 1)) > long;
    let is_corner = |i: usize| {
        let (a, b) = (toward(p(i + n - 1), p(i)), toward(p(i), p(i + 1)));
        a.0 * b.0 + a.1 * b.1 < 35f64.to_radians().cos()
    };
    let steps = (0..n)
        .map(|i| {
            let (from, end) = (p(i), p(i + 1));
            // The way the curve leaves and arrives. Next to a straight piece it follows it.
            let out = (!is_corner(i)).then(|| if is_long(i + n - 1) { toward(p(i + n - 1), from) } else { toward(p(i + n - 1), end) });
            let into = (!is_corner(i + 1)).then(|| if is_long(i + 1) { toward(end, p(i + 2)) } else { toward(from, p(i + 2)) });
            if is_long(i) || (out.is_none() && into.is_none()) {
                return [end; 3];
            }
            let third = far(from, end) / 3.0;
            let a = out.map_or(from, |d| (from.0 + d.0 * third, from.1 + d.1 * third));
            let b = into.map_or(end, |d| (end.0 - d.0 * third, end.1 - d.1 * third));
            [a, b, end]
        })
        .collect();
    (p(0), steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up icon in a box of 24, painted as `paint` says.
    fn icon(paint: &str, body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" {paint}>{body}</svg>"#)
    }

    const LINES: &str = r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round""#;

    fn read_ok(svg: &str) -> Vec<Step> {
        read(svg).unwrap_or_else(|why| panic!("{why}: {svg}"))
    }

    /// The path as points, curves cut into 16 pieces, back in the units of the box of 24.
    fn flat(steps: &[Step]) -> Vec<(f64, f64)> {
        let unit = |p: (f64, f64)| (p.0 * 12.0 + 12.0, p.1 * 12.0 + 12.0);
        let mut at = steps[0][2];
        let mut out = vec![unit(at)];
        for &[a, b, end] in &steps[1..] {
            for i in 1..=16 {
                let t = f64::from(i) / 16.0;
                let u = 1.0 - t;
                let mix = |p: f64, q: f64, r: f64, s: f64| u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s;
                out.push(unit(if a == end { (at.0 + (end.0 - at.0) * t, at.1 + (end.1 - at.1) * t) } else { (mix(at.0, a.0, b.0, end.0), mix(at.1, a.1, b.1, end.1)) }));
            }
            at = end;
        }
        out
    }

    /// What is inside, with holes taken off: the lines to and from a hole have no width.
    fn area(steps: &[Step]) -> f64 {
        let p = flat(steps);
        (0..p.len()).map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1).sum::<f64>().abs() / 2.0
    }

    /// Inside by both rules a program may fill by. They must agree.
    fn is_inside(steps: &[Step], point: (f64, f64)) -> bool {
        let p = flat(steps);
        let (mut crossings, mut winding) = (0, 0);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            if (a.1 > point.1) != (b.1 > point.1) && point.0 < a.0 + (point.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                crossings += 1;
                winding += if b.1 > a.1 { 1 } else { -1 };
            }
        }
        assert_eq!(crossings % 2 == 1, winding != 0, "the two rules disagree at {point:?}");
        crossings % 2 == 1
    }

    fn bounds(steps: &[Step]) -> [f64; 4] {
        flat(steps).iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
    }

    fn close(found: f64, wanted: f64, by: f64) -> bool {
        (found - wanted).abs() <= by
    }

    #[test]
    fn a_filled_shape_keeps_its_own_edges() {
        let steps = read_ok(&icon("", r#"<path fill="currentColor" d="M4 4h16v16H4z"/>"#));
        // The start and four straight sides, exactly.
        assert_eq!(steps.len(), 5, "{steps:?}");
        assert!(steps.iter().all(|[a, _, end]| a == end));
        assert_eq!(steps[0][2], steps[4][2]);
        assert_eq!(bounds(&steps), [4.0, 4.0, 20.0, 20.0]);
    }

    #[test]
    fn no_drawing_has_numbers_that_cannot_be_kept() {
        // An arc this small gives no number at all, and a box this small one beyond any: written to a file they are "null".
        for svg in [
            icon("", r#"<path d="M4 4a1e-200 1 0 0 1 16 0V20H4z"/>"#),
            r#"<svg viewBox="0 0 1e-300 1e-300"><path d="M0 0h90000v90000H0z"/></svg>"#.into(),
        ] {
            assert_eq!(read(&svg), Err(DAMAGED), "{svg}");
        }
    }

    #[test]
    fn a_hole_by_the_even_odd_rule_stays_among_other_parts() {
        let dot = r#"<path d="M10 10h4v4h-4z"/>"#;
        let frame = r#"d="M2 2h20v20H2zM6 6h12v12H6z""#;
        // Said by the element, and by what is around it.
        for body in [format!(r#"<path fill-rule="evenodd" {frame}/>{dot}"#), format!(r#"<g fill-rule="evenodd"><path {frame}/></g>{dot}"#)] {
            let steps = read_ok(&icon("", &body));
            assert!(close(area(&steps), 400.0 - 144.0 + 16.0, 3.0), "{}", area(&steps));
            assert!(!is_inside(&steps, (8.0, 12.0)) && is_inside(&steps, (12.0, 12.0)) && is_inside(&steps, (4.0, 12.0)));
        }
    }

    #[test]
    fn a_hole_stays_a_hole() {
        // Both outlines run the same way, as a careless drawing has them.
        let ring = icon("", r#"<path d="M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0zM6 12a6 6 0 1 0 12 0a6 6 0 1 0 -12 0z"/>"#);
        let steps = read_ok(&ring);
        assert!(close(area(&steps), std::f64::consts::PI * (100.0 - 36.0), 1.0), "{}", area(&steps));
        assert!(is_inside(&steps, (12.0, 4.0)) && !is_inside(&steps, (12.0, 12.0)) && !is_inside(&steps, (1.0, 1.0)));
    }

    #[test]
    fn a_line_becomes_a_shape_with_round_ends() {
        let steps = read_ok(&icon(LINES, r#"<path d="M6 12h12"/>"#));
        assert!(close(area(&steps), 12.0 * 2.0 + std::f64::consts::PI, 0.4), "{}", area(&steps));
        let b = bounds(&steps);
        assert!([5.0, 11.0, 19.0, 13.0].iter().zip(b).all(|(w, f)| close(f, *w, 0.1)), "{b:?}");
        // Its sides stay straight.
        assert!(steps.len() < 40, "{}", steps.len());
    }

    #[test]
    fn a_circle_of_lines_is_a_ring() {
        let steps = read_ok(&icon(LINES, r#"<circle cx="12" cy="12" r="9"/>"#));
        assert!(close(area(&steps), std::f64::consts::PI * (100.0 - 64.0), 1.5), "{}", area(&steps));
        assert!(is_inside(&steps, (12.0, 3.0)) && !is_inside(&steps, (12.0, 12.0)));
    }

    #[test]
    fn crossing_lines_leave_no_hole() {
        let steps = read_ok(&icon(LINES, r#"<path d="M5 12h14M12 5v14"/>"#));
        let one = 14.0 * 2.0 + std::f64::consts::PI;
        assert!(close(area(&steps), 2.0 * one - 4.0, 1.0), "{}", area(&steps));
        for point in [(12.0, 12.0), (12.3, 11.6), (6.0, 12.0), (12.0, 6.0)] {
            assert!(is_inside(&steps, point), "{point:?}");
        }
        assert!(!is_inside(&steps, (8.0, 8.0)));
    }

    #[test]
    fn a_dot_is_a_dot() {
        // How the line sets draw the dot of an exclamation mark.
        let steps = read_ok(&icon(LINES, r#"<path d="M12 16h.01"/>"#));
        assert!(close(area(&steps), std::f64::consts::PI, 0.3), "{}", area(&steps));
    }

    #[test]
    fn filled_and_drawn_parts_go_together() {
        let body = r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="12" cy="12" r="2" fill="currentColor"/><polyline points="7,17 9,17"/><line x1="7" y1="7" x2="9" y2="7"/><polygon points="15,7 17,7 16,9"/><ellipse cx="16" cy="16" rx="1.5" ry="1"/>"#;
        let steps = read_ok(&icon(LINES, body));
        assert!(is_inside(&steps, (12.0, 12.0)) && is_inside(&steps, (12.0, 3.0)) && !is_inside(&steps, (12.0, 7.0)));
        assert!(is_inside(&steps, (8.0, 7.0)) && is_inside(&steps, (8.0, 17.0)));
    }

    #[test]
    fn two_filled_parts_that_overlap_become_one() {
        let steps = read_ok(&icon("", r#"<rect x="4" y="4" width="10" height="10"/><rect x="10" y="10" width="10" height="10"/>"#));
        assert!(close(area(&steps), 184.0, 1.0), "{}", area(&steps));
        assert!(is_inside(&steps, (12.0, 12.0)));
    }

    #[test]
    fn every_way_of_writing_a_path_is_read() {
        let body = r#"<path d="M2,2 L8 2 V8 H2 Z m10 0 c1.5.5 3 1 3 3 s-1 3-3 3 q-1-1.5 0-3 t0-3 z M2 14a3,3 0 013 3l-3 0z M12 14h4v4h-4"/>"#;
        let steps = read_ok(&icon("", body));
        assert!(is_inside(&steps, (5.0, 5.0)) && is_inside(&steps, (14.0, 16.0)));
    }

    #[test]
    fn the_box_of_the_icon_is_the_measure() {
        let steps = read_ok(r#"<?xml version="1.0"?><!-- made up --><svg viewBox="0 -100 100 50"><title>Bar</title><desc>A bar.</desc><path d="M0 -100h50v50H0z"/></svg>"#);
        assert_eq!(steps[0][2], (-1.0, -0.5));
        assert!(steps.iter().any(|s| s[2] == (0.0, 0.5)));
    }

    #[test]
    fn hostile_and_damaged_files_are_refused() {
        let square = r#"<path d="M4 4h16v16H4z"/>"#;
        let bad: Vec<String> = vec![
            icon("", &format!("{square}<script>alert(1)</script>")),
            icon("", &format!("<script/>{square}")),
            icon(r#"onload="alert(1)""#, square),
            icon("", r#"<path d="M4 4h16v16H4z" onclick="x()"/>"#),
            icon("", &format!(r#"<a href="https://example.com">{square}</a>"#)),
            icon("", &format!(r#"<use href="x.svg"/>{square}"#)),
            icon("", &format!(r#"<image href="data:image/png;base64,AAAA"/>{square}"#)),
            icon("", &format!(r#"<style>path{{fill:url(x)}}</style>{square}"#)),
            icon("", r#"<path style="fill:red" d="M4 4h16v16H4z"/>"#),
            icon("", r#"<path fill="url(#a)" d="M4 4h16v16H4z"/>"#),
            icon("", &format!("<text>hi</text>{square}")),
            icon("", &format!("hello{square}")),
            icon("", &format!("<foreignObject/>{square}")),
            icon("", &format!(r#"<svg viewBox="0 0 1 1">{square}</svg>"#)),
            icon("", r#"<path transform="scale(9)" d="M4 4h16v16H4z"/>"#),
            icon("", r#"<path opacity=".2" d="M4 4h16v16H4z"/>"#),
            icon("", r#"<path fill="red" d="M4 4h6v6z"/><path fill="blue" d="M14 4h6v6z"/>"#),
            icon("", r#"<path d="M4 4h16v16H4z&#x3c;"/>"#),
            icon("", r#"<path d="M4 4h16v16H4z" d="M0 0h1v1z"/>"#),
            format!(r#"<!DOCTYPE svg [<!ENTITY a "aaaaaaaaaa">]>{}"#, icon("", square)),
            format!(r#"<?xml-stylesheet href="x.css"?>{}"#, icon("", square)),
            icon("", square) + "<svg/>",
            icon("", square) + "tail",
            // Damaged.
            String::new(),
            "not a picture".into(),
            "<svg".into(),
            icon("", square).replace("</svg>", ""),
            icon("", "<g><path d=\"M4 4h16v16H4z\"/>"),
            icon("", r#"<path d="M4 4h16v16H4z/>"#),
            icon("", r#"<path d="4 4h16"/>"#),
            icon("", r#"<path d="M4 4 X 1 2"/>"#),
            icon("", r#"<path d="M4 4 L 1"/>"#),
            icon("", r#"<path d="M1e999 4h16v16H4z"/>"#),
            icon("", r#"<path d="M4000000 4h16v16H4z"/>"#),
            icon("", r#"<circle r="NaN"/>"#),
            icon("", ""),
            icon("", r#"<path fill="none" d="M4 4h16v16H4z"/>"#),
            r#"<svg width="24" height="24"><path d="M4 4h16v16H4z"/></svg>"#.into(),
            r#"<svg viewBox="0 0 0 24"><path d="M4 4h16v16H4z"/></svg>"#.into(),
        ];
        for svg in bad {
            assert!(read(&svg).is_err(), "taken: {svg}");
        }
    }

    #[test]
    fn a_file_that_is_too_much_is_refused() {
        let long = format!("M4 4{}z", " l1 0 l-1 0".repeat(1500));
        assert_eq!(read(&icon("", &format!(r#"<path d="{long}"/>"#))), Err("too many points"));
        assert_eq!(read(&icon("", &format!("<!--{}-->", "x".repeat(MOST_BYTES)))), Err("too large"));
        // Few points, but lines all over a huge box of a drawn icon.
        let wild = format!("M0 0{}", " L24 24 L0 1".repeat(900));
        assert_eq!(read(&icon(LINES, &format!(r#"<path d="{wild}"/>"#))), Err("too many points"));
    }

    #[test]
    fn horizontal_edge_at_grid_boundary_does_not_corrupt_winding() {
        let grid = Grid {
            origin: (0.0, 0.0),
            cell: 13.0 / 384.0,
            nx: 400,
            ny: 400,
            work: 0,
        };
        let outlines = vec![vec![(1.0, 1.0), (10.0, 1.0), (10.0, 13.0), (1.0, 13.0)]];
        let filled = grid.inside(&outlines, false);
        assert!(filled[200 * grid.nx + 150]);
        assert!(!filled[384 * grid.nx + 150]);
        assert!(!filled[384 * grid.nx + 350]);
    }
}
