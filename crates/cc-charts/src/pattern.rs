//! The drawing of a theme on its title slide and on the slides that open a chapter or a part of one.
//!
//! All numbers are for a slide of 960 x 540 pt. A drawing is made for the slide of a chapter, and the others show it in
//! another size, place and color. The names of the patterns are older than the drawings; themes of users hold them.

use crate::palette::{contrast_ratio, relative_luminance};
use crate::style::{mix, Pattern, Style};
use std::array::from_fn;

pub type Point = (f64, f64);

/// The slide a drawing is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    Title,
    Chapter,
    SubChapter,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rectangle,
    Oval,
    /// A rectangle whose top two corners are as round as it is wide.
    RoundTop,
    /// The two handles and the end of every step. All three are the same for the start and for a straight step.
    Path { steps: Vec<[Point; 3]>, is_closed: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// From 0 to 1, as the transparency.
    pub at: f64,
    pub rgb: u32,
    pub transparency: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Plain(u32),
    /// Runs in the direction `angle`, clockwise from "to the right", over the whole frame of the piece.
    /// The first stop is at 0 and the last one at 1.
    Gradient { angle: f64, stops: Vec<Stop> },
    Line { rgb: u32, weight_pt: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub shape: Shape,
    /// Left, top, width and height.
    pub at: [f64; 4],
    pub paint: Paint,
}

/// The color behind the drawing.
pub fn ground(style: &Style, page: Page) -> u32 {
    match page {
        Page::SubChapter if style.ground == style.section[0] => style.card,
        Page::SubChapter => style.ground,
        _ => style.section[0],
    }
}

/// The pieces from back to front, on a slide of this width that is 540 pt high.
pub fn drawing(style: &Style, page: Page, width: f64) -> Vec<Piece> {
    let given = &style.pattern_colors;
    // A theme of the user's own may name fewer colors than the drawing has.
    let p: [u32; 3] = from_fn(|i| given.get(i % given.len().max(1)).copied().unwrap_or(style.section[1]));
    let pieces = match style.pattern {
        Pattern::Dots => ridge(style, p, page),
        Pattern::Bars => columns(style, p, page),
        Pattern::Arcs => growth_rings(style, p, page),
        Pattern::Circle => pleats(style, p, page),
        Pattern::Halves => doorways(style, p, page),
        Pattern::Rings => woven_lines(style, p, page),
    };
    let (k, dx, dy) = place(style.pattern, page);
    let pieces = pieces.into_iter().map(|piece| moved(piece, [k, k], [dx, dy])).collect();
    let is_as_designed = width >= 960.0 && (style.pattern != Pattern::Arcs || page != Page::Chapter || can_read_on_rings(style, p));
    let pieces = if is_as_designed { shifted(pieces, width) } else { clear_of_texts(pieces, style.pattern, page, width) };
    pieces.into_iter().filter_map(|piece| on_slide(piece, width)).collect()
}

/// How much larger than on the slide of a chapter, and how far to the right and down.
fn place(pattern: Pattern, page: Page) -> (f64, f64, f64) {
    match (page, pattern) {
        // Dots and bars have numbers of their own on the title slide.
        (Page::Chapter, _) | (Page::Title, Pattern::Dots | Pattern::Bars) => (1.0, 0.0, 0.0),
        (Page::Title, Pattern::Rings) => (1.75, -560.0, -110.0),
        (Page::Title, Pattern::Circle) => (1.5, -308.75, -270.0),
        (Page::Title, Pattern::Halves) => (1.4, -281.46, -240.22),
        (Page::Title, Pattern::Arcs) => (1.5, -440.0, -200.0),
        (Page::SubChapter, Pattern::Rings) => (0.72, 296.0, 164.0),
        (Page::SubChapter, Pattern::Circle) => (1.0, 186.0, 0.0),
        (Page::SubChapter, Pattern::Halves) => (0.56, 396.32, 218.56),
        (Page::SubChapter, Pattern::Dots) => (0.62, 380.0, 204.0),
        (Page::SubChapter, Pattern::Bars) => (0.5, 458.0, 270.0),
        (Page::SubChapter, Pattern::Arcs) => (0.52, 460.8, 259.2),
    }
}

/// How far the texts reach to the right, and down to which height.
fn texts(page: Page) -> &'static [(f64, f64)] {
    match page {
        Page::Title => &[(588.0, 346.0), (504.0, 396.0)],
        _ => &[(524.0, 540.0)],
    }
}

/// Sixty-four fine lines, one band that turns.
fn woven_lines(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    // The middle point lies between its two handles, or the band gets a kink.
    const FIRST: [Point; 7] = [(526.0, 566.0), (562.0, 330.0), (640.0, 302.0), (740.0, 300.0), (840.0, 298.0), (900.0, 160.0), (990.0, 130.0)];
    const LAST: [Point; 7] = [(906.0, 584.0), (822.0, 420.0), (700.0, 330.0), (690.0, 200.0), (680.0, 70.0), (800.0, 18.0), (990.0, -44.0)];
    let (step, thin, thick) = match page {
        Page::Title => (1, 1.25, 2.5),
        Page::Chapter => (1, 1.0, 1.75),
        Page::SubChapter => (2, 0.75, 1.5),
    };
    let line = |k: u32| {
        let u = f64::from(k) / 63.0;
        let [start, a, b, middle, c, d, end] = from_fn(|i| between(FIRST[i], LAST[i], u));
        let color = ramp(&[p[2], p[1], p[0]], u);
        let rgb = if page == Page::SubChapter && k < 63 { mix(ground(style, page), color, 55) } else { color };
        path(vec![[start; 3], [a, b, middle], [c, d, end]], false, Paint::Line { rgb, weight_pt: if k < 63 { thin } else { thick } })
    };
    (step - 1..64).step_by(step as usize).map(line).collect()
}

/// Folded paper that opens to the right. One fold catches the light.
fn pleats(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    const SLANT: f64 = 96.0;
    let ([red, text, _], dark) = (style.section, shadow(style));
    // The seventh color is a shade of the ground in our theme, but can be anything in one of the user's own.
    let deep = Some(style.series[6]).filter(|rgb| relative_luminance(*rgb) < relative_luminance(red)).unwrap_or(mix(red, dark, 38));
    let paper = |pct: u32| mix(ground(style, Page::SubChapter), style.ink, pct);
    let mut x = 566.0;
    let folds = (0..12).map(|i| {
        let is_lit = i % 2 == 0;
        let w = 13.0 * 1.19_f64.powi(i) * if is_lit { 1.0 } else { 0.7 };
        let left = x;
        x += w;
        let colors = match (page, i) {
            (Page::SubChapter, 6) => vec![mix(red, deep, 50), p[1], red],
            (Page::SubChapter, _) if is_lit => vec![paper(13), paper(1), paper(5)],
            (Page::SubChapter, _) => vec![paper(30), paper(13)],
            (_, 8) => vec![mix(text, deep, 22), text, text],
            _ if is_lit => vec![mix(red, deep, 50), p[1], red],
            _ => vec![dark, deep],
        };
        let at = if !is_lit { [0.0, 1.0, 1.0] } else if i == 8 { [0.0, 0.3, 1.0] } else { [0.0, 0.28, 1.0] };
        // The colors run from edge to edge of the fold, which is less than its frame.
        let stops: Vec<Stop> = at.into_iter().zip(colors).map(|(at, rgb)| stop((SLANT + w * at) / (w + 2.0 * SLANT), rgb, 0.0)).collect();
        let corners = [(left + SLANT, 0.0), (left + SLANT + w, 0.0), (left + w, 540.0), (left, 540.0)];
        shaded(straight(corners), frame(&corners), (SLANT / 540.0).atan().to_degrees(), &stops)
    });
    folds.skip(if page == Page::Title { 2 } else { 0 }).collect()
}

/// Doorways, one behind the other. Steps lead to the light.
fn doorways(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    const FAR: Point = (806.0, 322.0);
    let ([red, text, _], paper, dark) = (style.section, ground(style, page), shadow(style));
    // Left and right side, floor, height and the depth of the wall.
    let door = |i: i32| {
        let d = 1.36_f64.powi(i);
        let (middle, half) = (750.0 + 56.0 * (1.0 - 1.0 / d), 178.0 / d);
        (middle - half, middle + half, FAR.1 + 252.0 / d, 546.0 / d, 14.0 / d)
    };
    let down = |shape, at, from: Stop, to: Stop| shaded(shape, at, 90.0, &[from, to]);
    let mut pieces = Vec::new();
    for i in 0..7 {
        // On the title slide we stand in the first room: of that there is only the floor, as wide as the slide.
        let is_room = page == Page::Title && i == 0;
        let (left, right, floor, h, depth) = if is_room { (-9999.0, 9999.0, 557.3, 0.0, 0.0) } else { door(i) };
        let t = f64::from(i) / 6.0;
        let is_pale = page == Page::SubChapter;
        let wall = if is_pale { mix(paper, p[0], (8.0 + 44.0 * t).round() as u32) } else { ramp(&[red, p[2], p[1], p[0]], t) };
        let tone = |rgb: u32, from: u32, to: u32| (stop(0.0, mix(wall, rgb, from), 0.0), stop(1.0, mix(wall, rgb, to), 0.0));
        let (inner, lower) = (left + depth, h - 0.8 * depth);
        if !is_room {
            let (from, to) = if is_pale { tone(p[1], 34, 20) } else { tone(p[0], 55, 22) };
            pieces.push(down(Shape::RoundTop, [left, floor - h, right - left, h], from, to));
            let behind = match (i, is_pale) {
                (6, true) => vec![stop(0.0, mix(red, p[2], 60), 0.0), stop(1.0, red, 0.0)],
                (6, false) => vec![stop(0.0, p[0], 0.0), stop(1.0, text, 0.0)],
                (_, true) => vec![stop(0.0, mix(wall, 0xFFFFFF, 20), 0.0), stop(1.0, wall, 0.0)],
                (_, false) => vec![stop(0.0, mix(wall, red, 30), 0.0), stop(0.55, wall, 0.0), stop(1.0, mix(wall, p[0], 14), 0.0)],
            };
            pieces.push(shaded(Shape::RoundTop, [inner, floor - lower, right - inner, lower], 90.0, &behind));
        }
        if i == 6 {
            break;
        }
        let (next_left, next_right, next_floor, ..) = door(i + 1);
        let (from, to) = if is_pale { tone(red, 16, 24) } else { tone(dark, 30, if is_room { 62 } else { 55 }) };
        pieces.push(down(Shape::Rectangle, [inner, next_floor, right - inner, floor - next_floor], from, to));
        let nearer = |x: f64| FAR.0 + (x - FAR.0) * (floor - FAR.1) / (next_floor - FAR.1);
        let corners = [(next_left, next_floor), (next_right, next_floor), (nearer(next_right).min(right), floor), (nearer(next_left).max(inner), floor)];
        let (from, to) = if is_pale { (stop(0.0, paper, 0.2), stop(1.0, paper, 0.7)) } else { (stop(0.0, p[0], 0.38), stop(1.0, p[0], if is_room { 0.82 } else { 0.88 })) };
        pieces.push(down(straight(corners), frame(&corners), from, to));
    }
    pieces
}

/// A flat grid of dots that lifts into a ridge, which climbs to the upper right.
fn ridge(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    let grid = |columns: i32| (0..columns).flat_map(|i| (0..11).map(move |j| (f64::from(i), f64::from(j))));
    // How high a dot is lifted, its place, its radius and how much light it gets, in percent.
    let mut dots: Vec<[f64; 5]> = if page == Page::Title {
        let dot = |(i, j): Point| {
            let (x, y) = (44.0 + i * 45.8, 20.0 + j * 51.2);
            let u = (x - 44.0) / 916.0;
            let slope = -440.0 * 2.5 * u.powf(1.5) / 916.0;
            let c = 1.0 / slope.hypot(1.0);
            let off = (y - 512.0 + 440.0 * u.powf(2.5)) * c;
            let lift = (-(off / if off < 0.0 { 84.0 } else { 150.0 }).powi(2)).exp() * (0.2 + 0.8 * u.powf(1.3));
            let r = 2.2 + 21.0 * lift.powf(1.1);
            let is_drawn = (x >= 622.0 || y >= 420.0) && (r >= 2.35 || x >= 800.0);
            is_drawn.then(|| [lift, x - 0.34 * slope * c * off * lift, y + 0.34 * c * off * lift - 18.0 * lift, r, 100.0 * lift * (1.06 - 0.0014 * off)])
        };
        grid(21).filter_map(dot).collect()
    } else {
        let (uy, ux) = (-49.0_f64).to_radians().sin_cos();
        let dot = |(i, j): Point| {
            let (x, y) = (556.0 + i * 41.0, 26.0 + j * 50.0);
            let (dx, dy) = (x - 796.0, y - 258.0);
            let (length, off) = (dx * ux + dy * uy, dy * ux - dx * uy);
            let lift = (-(off / 122.0).powi(2)).exp() * (0.34 + 0.66 / (1.0 + (-(length + 95.0) / 95.0).exp()));
            [lift, x - 0.42 * uy * off * lift - 10.0 * lift, y + 0.42 * ux * off * lift - 26.0 * lift, 2.4 + 18.4 * lift.powf(1.1), 100.0 * lift * (1.02 - 0.0022 * off)]
        };
        grid(11).map(dot).collect()
    };
    dots.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let draw = |[_, x, y, r, light]: [f64; 5]| {
        let light = light.clamp(0.0, 100.0).round();
        let rgb = match page {
            Page::SubChapter if light < 60.0 => mix(ground(style, page), style.section[2], (24.0 + 0.4 * light).round() as u32),
            Page::SubChapter => mix(style.section[2], style.accent, (2.5 * (light - 60.0)).round() as u32),
            _ => mix(p[1], p[0], light as u32),
        };
        Piece { shape: Shape::Oval, at: round(x, y, r), paint: Paint::Plain(rgb) }
    };
    dots.into_iter().map(draw).collect()
}

/// Columns of glass. Each one lets the next shine through.
fn columns(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    let ([blue, text, _], paper) = (style.section, ground(style, page));
    // The top and the color of each one, the first width, how much it grows, and which part the next one leaves free.
    let (all, (mut x, first, more, free)) = match page {
        Page::Title => {
            let first = [(494.0, p[0]), (474.0, mix(blue, p[0], 35)), (446.0, mix(blue, p[1], 45)), (408.0, p[1]), (360.0, mix(p[1], p[2], 50))];
            let last = [(290.0, p[2]), (204.0, mix(p[2], text, 40)), (104.0, mix(p[2], text, 70)), (-70.0, text)];
            ([&first[..], &last].concat(), (236.0, 80.0, 6.0, 0.78))
        }
        _ => {
            let deep = [p[0], mix(p[1], blue, 20), p[1], p[2], mix(p[2], text, 55), text];
            let pale = from_fn(|i| if i < 5 { mix(paper, p[2], 24 + 14 * i as u32) } else { blue });
            let colors = if page == Page::SubChapter { pale } else { deep };
            ([424.0, 362.0, 290.0, 210.0, 126.0, 36.0].into_iter().zip(colors).collect(), (532.72, 62.0, 6.8, 0.76))
        }
    };
    let mut pieces = Vec::new();
    for (i, &(top, color)) in all.iter().enumerate() {
        let (w, is_last) = (first + more * i as f64, i == all.len() - 1);
        let (rim, glass) = if page == Page::SubChapter {
            let rim = vec![stop(0.0, if is_last { blue } else { p[2] }, 0.0), stop(0.4, p[2], 0.6), stop(1.0, p[2], 1.0)];
            (rim, vec![stop(0.0, color, 0.0), stop(1.0, color, 0.78)])
        } else {
            let [bright, soft, full, thin] = if i == 0 { [0.35, 0.8, 0.0, 0.12] } else { [0.1, 0.6, 0.04, 0.22] };
            let rim = vec![stop(0.0, text, bright), stop(0.28, text, soft), stop(0.7, text, 1.0), stop(1.0, text, 1.0)];
            (rim, vec![stop(0.0, color, full), stop(0.35, color, thin), stop(1.0, if is_last { p[2] } else { color }, 0.86)])
        };
        pieces.push(shaded(Shape::RoundTop, [x, top, w, 540.0 - top], 90.0, &rim));
        pieces.push(shaded(Shape::RoundTop, [x + 1.25, top + 1.25, w - 2.5, 538.75 - top], 90.0, &glass));
        x += w * free;
    }
    pieces
}

/// The rings of a tree, lit from the upper left.
fn growth_rings(style: &Style, p: [u32; 3], page: Page) -> Vec<Piece> {
    const RADII: [f64; 10] = [486.0, 452.0, 404.0, 380.0, 324.0, 304.0, 252.0, 234.0, 184.0, 170.0];
    let first = if page == Page::Title { 4 } else { 0 };
    let mut pieces: Vec<Piece> = (first..10)
        .map(|i| {
            let r = RADII[i];
            let stops = if page == Page::SubChapter {
                let c = mix(ground(style, page), p[1], (7.2 + 3.2 * i as f64).round() as u32);
                vec![stop(0.64, c, 0.0), stop(0.71, mix(c, p[1], 14), 0.0)]
            } else {
                let (c, light) = ring_colors(style, p, i);
                vec![stop(0.0, mix(c, style.section[0], 70), 0.0), stop(0.48, mix(c, style.section[0], 12), 0.0), stop(0.64, c, 0.0), stop(0.71, light, 0.0)]
            };
            // A little off center, like those of a tree.
            let (right, below) = (0.78 * i as f64, 2.6 * i as f64);
            let at = round(960.0 + right, 540.0 + below, r);
            // The light is measured on the quarter that can be seen.
            let reach = (r * r - below * below).sqrt() - right;
            let quarter = [960.0 - reach, 540.0 + below - r, reach + 2.0 * right, r - below];
            shaded(Shape::Oval, at, 225.0, &refit(225.0, &stops, quarter, at))
        })
        .collect();
    let core = [stop(0.0, mix(p[0], p[1], 38), 0.0), stop(0.55, p[0], 0.0), stop(0.71, mix(p[0], 0xFFFFFF, 22), 0.0)];
    pieces.push(shaded(Shape::Oval, round(960.0, 540.0, 122.0), 225.0, &core));
    pieces
}

/// A ring and the light on its edge.
fn ring_colors(style: &Style, p: [u32; 3], i: usize) -> (u32, u32) {
    let t = i as f64 / 9.0;
    let c = if i < 3 { mix(style.section[0], p[2], (40.0 + t * 240.0).round() as u32) } else { ramp(&[p[2], p[1]], (t - 0.25) / 0.75) };
    (c, mix(c, mix(p[1], p[0], 11 * i as u32), if i == 0 { 30 } else { 42 }))
}

/// The two largest rings run under the end of long texts.
fn can_read_on_rings(style: &Style, p: [u32; 3]) -> bool {
    let [_, text, quiet] = style.section;
    let reads = |text: u32, on: u32| contrast_ratio(text, on) >= 4.5;
    let [(first, light), (second, _)] = [0, 1].map(|i| ring_colors(style, p, i));
    [first, second].into_iter().all(|on| reads(text, on) && reads(quiet, on)) && reads(text, light)
}

/// The darker one of the text and the slides of the theme.
fn shadow(style: &Style) -> u32 {
    if relative_luminance(style.ink) < relative_luminance(style.ground) { style.ink } else { style.ground }
}

fn stop(at: f64, rgb: u32, transparency: f64) -> Stop {
    Stop { at, rgb, transparency }
}

fn shaded(shape: Shape, at: [f64; 4], angle: f64, stops: &[Stop]) -> Piece {
    Piece { shape, at, paint: Paint::Gradient { angle, stops: refit(angle, stops, at, at) } }
}

fn path(steps: Vec<[Point; 3]>, is_closed: bool, paint: Paint) -> Piece {
    let ends: Vec<Point> = steps.iter().map(|step| step[2]).collect();
    Piece { at: frame(&ends), shape: Shape::Path { steps, is_closed }, paint }
}

fn straight(corners: [Point; 4]) -> Shape {
    Shape::Path { steps: corners.map(|corner| [corner; 3]).into(), is_closed: true }
}

fn round(x: f64, y: f64, r: f64) -> [f64; 4] {
    [x - r, y - r, 2.0 * r, 2.0 * r]
}

fn frame(points: &[Point]) -> [f64; 4] {
    let (left, right) = points.iter().fold((f64::MAX, f64::MIN), |(low, high), p| (low.min(p.0), high.max(p.0)));
    let (top, bottom) = points.iter().fold((f64::MAX, f64::MIN), |(low, high), p| (low.min(p.1), high.max(p.1)));
    [left, top, right - left, bottom - top]
}

fn between(a: Point, b: Point, t: f64) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The color at `t` in a row of colors.
fn ramp(colors: &[u32], t: f64) -> u32 {
    let t = t * (colors.len() - 1) as f64;
    let i = (t as usize).min(colors.len() - 2);
    mix(colors[i], colors[i + 1], ((t - i as f64) * 100.0).round() as u32)
}

/// How far a point lies along a gradient that spans this frame: 0 at its first stop, 1 at its last.
fn along(angle: f64, [left, top, w, h]: [f64; 4], (x, y): Point) -> f64 {
    let (sin, cos) = angle.to_radians().sin_cos();
    0.5 + ((x - left - w / 2.0) * cos + (y - top - h / 2.0) * sin) / ((w * cos).abs() + (h * sin).abs())
}

pub fn color_at(stops: &[Stop], t: f64) -> Stop {
    if stops.is_empty() {
        return stop(t, 0, 0.0);
    }
    if stops.len() == 1 {
        return stop(t, stops[0].rgb, stops[0].transparency);
    }
    let next = stops.iter().position(|stop| stop.at >= t).unwrap_or(stops.len() - 1);
    let (a, b) = (stops[next.saturating_sub(1)], stops[next]);
    let share = if b.at > a.at { ((t - a.at) / (b.at - a.at)).min(1.0) } else { 1.0 };
    stop(t, mix(a.rgb, b.rgb, (share * 100.0).round() as u32), a.transparency + (b.transparency - a.transparency) * share)
}

/// The stops for a gradient that looks the same, but spans another frame.
fn refit(angle: f64, stops: &[Stop], from: [f64; 4], to: [f64; 4]) -> Vec<Stop> {
    let [left, top, w, h] = to;
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = ((w * cos).abs() + (h * sin).abs()) / 2.0;
    let [first, last] = [-half, half].map(|d| along(angle, from, (left + w / 2.0 + d * cos, top + h / 2.0 + d * sin)));
    let inner = stops.iter().map(|stop| Stop { at: (stop.at - first) / (last - first), ..*stop }).filter(|stop| stop.at > 0.001 && stop.at < 0.999);
    let mut fitted = vec![Stop { at: 0.0, ..color_at(stops, first) }];
    fitted.extend(inner);
    fitted.push(Stop { at: 1.0, ..color_at(stops, last) });
    fitted
}

/// Larger or smaller by these two shares, then moved. A gradient keeps its stops, as they count along its frame.
fn moved(piece: Piece, [kx, ky]: [f64; 2], [dx, dy]: [f64; 2]) -> Piece {
    let [left, top, w, h] = piece.at;
    let shape = match piece.shape {
        Shape::Path { steps, is_closed } => Shape::Path { steps: steps.into_iter().map(|step| step.map(|(x, y)| (x * kx + dx, y * ky + dy))).collect(), is_closed },
        ready_made => ready_made,
    };
    let paint = match piece.paint {
        Paint::Gradient { angle, stops } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            Paint::Gradient { angle: (kx * sin).atan2(ky * cos).to_degrees().rem_euclid(360.0), stops }
        }
        other => other,
    };
    Piece { shape, at: [left * kx + dx, top * ky + dy, w * kx, h * ky], paint }
}

/// The drawing keeps to the right edge.
fn shifted(pieces: Vec<Piece>, width: f64) -> Vec<Piece> {
    pieces.into_iter().map(|piece| moved(piece, [1.0, 1.0], [width - 960.0, 0.0])).collect()
}

/// On a slide that is less wide the texts keep their size, so the drawing gets out of their way.
fn clear_of_texts(pieces: Vec<Piece>, pattern: Pattern, page: Page, width: f64) -> Vec<Piece> {
    let limits: Vec<Point> = texts(page).iter().map(|(right, bottom)| (right.min(width - 44.0) + 12.0, *bottom)).collect();
    if pattern == Pattern::Dots {
        // Round dots cannot be squeezed: there are fewer.
        let is_clear = |dot: &Piece| limits.iter().all(|(right, bottom)| dot.at[0] >= *right || dot.at[1] >= *bottom);
        return shifted(pieces, width).into_iter().filter(is_clear).collect();
    }
    let share = limits.iter().map(|(right, bottom)| {
        let beside = pieces.iter().flat_map(|piece| flat(&cut(outline(piece), |p| bottom - p.1)));
        (width - right) / (960.0 - beside.map(|p| p.0).fold(959.0, f64::min))
    });
    let s = share.fold(1.0, f64::min);
    // Rings stay round, in their corner.
    let (tall, down) = if pattern == Pattern::Arcs { (s, 540.0 - 540.0 * s) } else { (1.0, 0.0) };
    pieces.into_iter().map(|piece| moved(piece, [s, tall], [width - 960.0 * s, down])).collect()
}

/// The part of a piece that is on the slide: what hangs over could be seen beside it while editing.
fn on_slide(piece: Piece, width: f64) -> Option<Piece> {
    let [left, top, w, h] = piece.at;
    // PowerPoint rounds corners by the shorter side.
    let is_ready_made = piece.shape != Shape::RoundTop || h >= w;
    if is_ready_made && left >= 0.0 && top >= 0.0 && left + w <= width + 0.01 && top + h <= 540.01 {
        return Some(piece);
    }
    let sides: [fn(Point, f64) -> f64; 4] = [|p, _| p.0, |p, _| p.1, |p, width| width - p.0, |p, _| 540.0 - p.1];
    let mut steps = sides.iter().fold(outline(&piece), |steps, side| cut(steps, |p| side(p, width)));
    steps.dedup_by(|next, step| (next[2].0 - step[2].0).hypot(next[2].1 - step[2].1) < 0.01);
    if steps.len() < 2 {
        return None;
    }
    let mut left_over = path(steps, !matches!(piece.paint, Paint::Line { .. }), piece.paint);
    if let Paint::Gradient { angle, stops } = &mut left_over.paint {
        *stops = refit(*angle, stops, piece.at, left_over.at);
    }
    (left_over.at[2] > 0.5 && left_over.at[3] > 0.5).then_some(left_over)
}

/// All the way round, unless it is an open line.
fn outline(piece: &Piece) -> Vec<[Point; 3]> {
    let [left, top, w, h] = piece.at;
    let (middle, right, bottom) = (left + w / 2.0, left + w, top + h);
    // A quarter of an oval, in the corner of its frame.
    let bend = |from: Point, corner: Point, to: Point| [between(from, corner, 0.5523), between(to, corner, 0.5523), to];
    let upper = |y: f64| [bend((left, y), (left, top), (middle, top)), bend((middle, top), (right, top), (right, y))];
    let mut steps = match &piece.shape {
        Shape::Path { steps, is_closed: false } => return steps.clone(),
        Shape::Path { steps, .. } => steps.clone(),
        Shape::Rectangle => [(left, top), (right, top), (right, bottom), (left, bottom)].map(|corner| [corner; 3]).into(),
        Shape::RoundTop => {
            let y = top + w / 2.0;
            let [a, b] = upper(y);
            vec![[(left, bottom); 3], [(left, y); 3], a, b, [(right, bottom); 3]]
        }
        Shape::Oval => {
            let y = top + h / 2.0;
            let [a, b] = upper(y);
            let (c, d) = (bend((right, y), (right, bottom), (middle, bottom)), bend((middle, bottom), (left, bottom), (left, y)));
            vec![[(left, y); 3], a, b, c, d]
        }
    };
    steps.push([steps[0][2]; 3]);
    steps
}

/// Points along a path.
fn flat(steps: &[[Point; 3]]) -> Vec<Point> {
    let points = steps.windows(2).flat_map(|pair| (1..=24).map(|i| split(pair[0][2], pair[1], f64::from(i) / 24.0).0[2]));
    steps.iter().take(1).map(|start| start[2]).chain(points).collect()
}

/// Both parts of a step that starts at `from`.
fn split(from: Point, [a, b, end]: [Point; 3], t: f64) -> ([Point; 3], [Point; 3]) {
    if a == end {
        return ([between(from, end, t); 3], [end; 3]);
    }
    let (first, second, third) = (between(from, a, t), between(a, b, t), between(b, end, t));
    let (before, after) = (between(first, second, t), between(second, third, t));
    let at = between(before, after, t);
    ([first, before, at], [after, third, end])
}

/// What of a path lies where `side` is positive. No step of ours crosses an edge of the slide twice.
fn cut(steps: Vec<[Point; 3]>, side: impl Fn(Point) -> f64) -> Vec<[Point; 3]> {
    let is_in = |p: Point| side(p) > -1e-6;
    let mut kept: Vec<[Point; 3]> = steps.iter().take(1).filter(|start| is_in(start[2])).copied().collect();
    for pair in steps.windows(2) {
        let (from, step) = (pair[0][2], pair[1]);
        let was_in = is_in(from);
        if was_in == is_in(step[2]) {
            kept.extend(was_in.then_some(step));
            continue;
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..40 {
            let t = (low + high) / 2.0;
            if is_in(split(from, step, t).0[2]) == was_in { low = t } else { high = t }
        }
        let (before, after) = split(from, step, low);
        if was_in { kept.push(before) } else { kept.extend([[before[2]; 3], after]) }
    }
    let is_closed = steps.first().map(|step| step[2]) == steps.last().map(|step| step[2]);
    if let (true, Some(&start)) = (is_closed, kept.first()) {
        kept.push([start[2]; 3]);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Look, Rgb, Theme};

    const PATTERNS: [Pattern; 6] = [Pattern::Dots, Pattern::Bars, Pattern::Arcs, Pattern::Circle, Pattern::Halves, Pattern::Rings];
    const PAGES: [Page; 3] = [Page::Title, Page::Chapter, Page::SubChapter];
    /// Slides of 4:3, 16:10, 16:9 and 21:9, and an upright one.
    const WIDTHS: [f64; 5] = [720.0, 864.0, 960.0, 1260.0, 374.0];

    fn own(pattern: Pattern, colors: &[u32], ground: u32, ink: u32) -> Look {
        let theme: Theme = serde_json::from_str(r##"{"name":"Own","ground":"#FFFFFF","ink":"#111111","accent":"#0B7F70","series":["#0B7F70"]}"##).unwrap();
        let section = Some([ground, 0xFFFFFF, mix(ground, 0xFFFFFF, 50)].map(Rgb));
        Theme { ink: Rgb(ink), section, pattern: Some(pattern), pattern_colors: Some(colors.iter().map(|rgb| Rgb(*rgb)).collect()), ..theme }.add()
    }

    /// The six of ours, and themes of users with every pattern: one with three colors, one with a single color.
    fn looks() -> impl Iterator<Item = Look> {
        let owns = PATTERNS.into_iter().flat_map(|p| [own(p, &[0xEFA98B, 0xC4574F, 0x8E2445], 0x6E1030, 0x2B0E18), own(p, &[0x00A896], 0x1B365D, 0x10202F)]);
        Look::ALL.into_iter().chain(owns)
    }

    fn holds(points: &[Point], (x, y): Point) -> bool {
        let edges = points.iter().zip(points.iter().cycle().skip(1));
        edges.filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0)).count() % 2 == 1
    }

    #[test]
    fn every_drawing_stays_on_the_slide_and_is_small_enough_to_be_made() {
        for (look, page, width) in looks().flat_map(|l| PAGES.into_iter().flat_map(move |p| WIDTHS.map(|w| (l, p, w)))) {
            let name = format!("{} {page:?} on {width}", look.id());
            let pieces = drawing(look.style(), page, width);
            assert!((2..=113).contains(&pieces.len()), "{name}: {}", pieces.len());
            for piece in &pieces {
                let [left, top, w, h] = piece.at;
                assert!(w > 0.0 && h > 0.0, "{name}: {piece:?}");
                assert!(piece.shape != Shape::RoundTop || h >= w, "{name}: PowerPoint would make the corners of {piece:?} less round");
                for (x, y) in flat(&outline(piece)).into_iter().chain([(left, top), (left + w, top + h)]) {
                    assert!((-0.01..=width + 0.01).contains(&x) && (-0.01..=540.01).contains(&y), "{name}: {x} {y} of {piece:?}");
                }
                let Paint::Gradient { stops, .. } = &piece.paint else { continue };
                assert!((2..=8).contains(&stops.len()), "{name}: {piece:?}");
                assert_eq!((stops[0].at, stops[stops.len() - 1].at), (0.0, 1.0));
                assert!(stops.windows(2).all(|pair| pair[0].at < pair[1].at), "{name}: {piece:?}");
                assert!(stops.iter().all(|stop| (0.0..=1.0).contains(&stop.transparency)), "{name}: {piece:?}");
            }
        }
    }

    #[test]
    fn a_piece_that_hangs_over_loses_nothing_of_what_is_on_the_slide() {
        for (x, y) in [(960.0, 0.0), (960.0, 540.0), (0.0, 0.0), (0.0, 540.0), (500.0, 545.0), (970.0, 300.0)] {
            let strip = [(x - 40.0, y - 90.0), (x + 60.0, y - 90.0), (x + 20.0, y + 80.0), (x - 80.0, y + 80.0)];
            for (shape, at) in [(Shape::Oval, round(x + 5.0, y - 3.0, 60.0)), (Shape::RoundTop, [x - 50.0, y - 70.0, 90.0, 200.0]), (straight(strip), frame(&strip))] {
                let whole = Piece { shape, at, paint: Paint::Plain(0) };
                let part = on_slide(whole.clone(), 960.0).unwrap();
                let [whole_edge, edge] = [&whole, &part].map(|piece| flat(&outline(piece)));
                for spot in (0..400).map(|i| (x - 99.5 + 10.0 * f64::from(i % 20), y - 99.5 + 10.0 * f64::from(i / 20))) {
                    let is_on_slide = (0.0..960.0).contains(&spot.0) && (0.0..540.0).contains(&spot.1);
                    assert_eq!(holds(&edge, spot), is_on_slide && holds(&whole_edge, spot), "{spot:?} of {whole:?}: {part:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_but_the_rings_of_a_chapter_runs_under_the_texts() {
        for (look, page, width) in looks().flat_map(|l| PAGES.into_iter().flat_map(move |p| WIDTHS.map(|w| (l, p, w)))) {
            let style = look.style();
            let edge: Vec<Point> = drawing(style, page, width).iter().flat_map(|piece| flat(&outline(piece))).collect();
            assert!(edge.iter().any(|p| p.0 > width - 45.0), "{} {page:?} on {width} is not at the right edge", look.id());
            if style.pattern == Pattern::Arcs && page == Page::Chapter && width >= 960.0 {
                continue;
            }
            for (right, bottom) in texts(page) {
                let under = edge.iter().find(|p| p.0 < right.min(width - 44.0) && p.1 < *bottom);
                assert!(under.is_none(), "{} {page:?} on {width}: {under:?}", look.id());
            }
        }
    }

    #[test]
    fn title_and_list_can_be_read_over_the_rings_whatever_colors_somebody_picks() {
        let some = [0x000000, 0xFFFFFF, 0xCDF564, 0xEE3F47, 0x22304A, 0x808080];
        let grounds = [0x0B1017, 0x6E1030, 0x2A3CF5, 0xFFFFFF, 0xF8F3ED, 0x767676];
        let owns = grounds.into_iter().flat_map(|g| (0..216).map(move |i| own(Pattern::Arcs, &[some[i % 6], some[i / 6 % 6], some[i / 36]], g, 0x111111)));
        let mut small = 0;
        for (look, width) in [Look::FOREST].into_iter().chain(owns).flat_map(|look| [960.0, 1100.0].map(|width| (look, width))) {
            let style = look.style();
            let rings: Vec<(Vec<Point>, Piece)> = drawing(style, Page::Chapter, width).into_iter().filter(|p| p.at[0] < 524.0).map(|p| (flat(&outline(&p)), p)).collect();
            small += usize::from(width == 960.0 && rings.is_empty());
            assert!(look != Look::FOREST || width > 960.0 || rings.len() == 2, "the approved one stays as it is");
            for (top, bottom, texts) in [(133.0, 373.0, &style.section[1..2]), (426.0, 524.0, &style.section[1..])] {
                for (i, j) in (0..=20).flat_map(|i| (0..=20).map(move |j| (f64::from(i), f64::from(j)))) {
                    let at = (524.0 - 4.0 * i, top + (bottom - top) * j / 20.0);
                    let on = rings.iter().filter(|(edge, _)| holds(edge, at)).fold(style.section[0], |on, (_, ring)| match &ring.paint {
                        Paint::Gradient { angle, stops } => color_at(stops, along(*angle, ring.at, at)).rgb,
                        _ => on,
                    });
                    for text in texts {
                        let ratio = contrast_ratio(*text, on);
                        assert!(ratio >= 4.5, "{:06X?} {:06X?}: {text:06X} on {on:06X} at {at:?} has {ratio:.2}", style.section, style.pattern_colors);
                    }
                }
            }
        }
        assert!(small > 100, "only {small} were made smaller");
    }

    #[test]
    fn each_drawing_is_the_approved_one() {
        // How many pieces, and the frames of the first and the last one, all from the table of the design.
        type Frame = [f64; 4];
        let all: [(Look, [usize; 3], [Frame; 2]); 6] = [
            (Look::SLATE, [64, 64, 32], [[530.28, 144.28, 429.72, 395.71], [690.0, 0.0, 191.66, 540.0]]),
            (Look::CRIMSON, [9, 12, 9], [[566.0, 0.0, 109.0, 540.0], [908.88, 252.45, 51.12, 287.55]]),
            (Look::GARNET, [24, 26, 26], [[572.0, 28.0, 356.0, 512.0], [771.23, 277.31, 54.05, 84.52]]),
            (Look::HOUSE, [112, 113, 111], [[553.5, 23.5, 4.8, 4.8], [938.7, 32.7, 21.3, 40.6]]),
            (Look::DEEP_BLUE, [18, 12, 12], [[532.7, 424.0, 62.0, 116.0], [821.25, 37.25, 93.5, 502.75]]),
            (Look::FOREST, [7, 11, 11], [[474.0, 54.0, 486.0, 486.0], [838.0, 418.0, 122.0, 122.0]]),
        ];
        for (look, counts, frames) in all {
            assert_eq!(PAGES.map(|page| drawing(look.style(), page, 960.0).len()), counts, "{}", look.id());
            let pieces = drawing(look.style(), Page::Chapter, 960.0);
            for (piece, want) in [&pieces[0], &pieces[pieces.len() - 1]].into_iter().zip(frames) {
                assert!(piece.at.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.11), "{}: {:?} instead of {want:?}", look.id(), piece.at);
            }
        }
        let fold = &drawing(Look::CRIMSON.style(), Page::Chapter, 960.0)[8];
        let Paint::Gradient { angle, stops } = &fold.paint else { panic!("{fold:?}") };
        assert!((angle - 10.08).abs() < 0.01, "at a right angle to the folds");
        assert_eq!(stops.iter().map(|s| (s.at * 1e4).round()).collect::<Vec<_>>(), [0.0, 3930.0, 4572.0, 6070.0, 10000.0]);
        let columns = drawing(Look::DEEP_BLUE.style(), Page::Chapter, 960.0);
        assert!(columns.iter().all(|p| p.shape == Shape::RoundTop), "nothing to cut");
        assert_eq!([Look::HOUSE, Look::SLATE].map(|look| ground(look.style(), Page::SubChapter)), [0xF6F8FB, 0x141C27]);
        assert_eq!(ground(Look::HOUSE.style(), Page::Title), 0x12263F);
    }

    #[test]
    fn a_fold_in_the_shade_is_darker_than_the_ground() {
        for look in looks().filter(|look| look.style().pattern == Pattern::Circle) {
            let style = look.style();
            for fold in drawing(style, Page::Chapter, 960.0).iter().skip(1).step_by(2) {
                let Paint::Gradient { stops, .. } = &fold.paint else { panic!("{fold:?}") };
                assert!(stops.iter().all(|s| relative_luminance(s.rgb) < relative_luminance(style.section[0])), "{}: {stops:06X?}", look.id());
            }
        }
    }

    #[test]
    fn a_theme_that_names_no_drawing_of_ours_is_refused() {
        let read = |pattern: &str| serde_json::from_str::<Theme>(&include_str!("../themes/house.json").replace("\"dots\"", pattern));
        assert!(read("\"waves\"").is_err());
        assert_eq!(read("\"rings\"").unwrap().pattern, Some(Pattern::Rings));
    }

    /// `cargo test -p cc-charts built_drawings -- --ignored`, to look at them beside the approved pictures.
    #[test]
    #[ignore = "writes pictures"]
    fn built_drawings() {
        let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../../artifacts/milestones/M15/section-designs/built");
        std::fs::create_dir_all(to).unwrap();
        for (look, page, width) in looks().flat_map(|l| PAGES.into_iter().flat_map(move |p| WIDTHS.map(|w| (l, p, w)))) {
            let (mut defs, mut body) = (String::new(), format!(r##"<rect width="{width}" height="540" fill="#{:06X}"/>"##, ground(look.style(), page)));
            for (i, piece) in drawing(look.style(), page, width).iter().enumerate() {
                let steps = outline(piece);
                let start = steps[0][2];
                let mut d = format!("M{:.3} {:.3}", start.0, start.1);
                steps[1..].iter().for_each(|[a, b, c]| d += &format!("C{:.3} {:.3} {:.3} {:.3} {:.3} {:.3}", a.0, a.1, b.0, b.1, c.0, c.1));
                body += &match &piece.paint {
                    Paint::Plain(rgb) => format!(r##"<path d="{d}Z" fill="#{rgb:06X}"/>"##),
                    Paint::Line { rgb, weight_pt } => format!(r##"<path d="{d}" fill="none" stroke="#{rgb:06X}" stroke-width="{weight_pt}"/>"##),
                    Paint::Gradient { angle, stops } => {
                        let [left, top, w, h] = piece.at;
                        let (sin, cos) = angle.to_radians().sin_cos();
                        let half = ((w * cos).abs() + (h * sin).abs()) / 2.0;
                        let (x, y, dx, dy) = (left + w / 2.0, top + h / 2.0, half * cos, half * sin);
                        defs += &format!(r##"<linearGradient id="g{i}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}">"##, x - dx, y - dy, x + dx, y + dy);
                        stops.iter().for_each(|s| defs += &format!(r##"<stop offset="{}" stop-color="#{:06X}" stop-opacity="{}"/>"##, s.at, s.rgb, 1.0 - s.transparency));
                        defs += "</linearGradient>";
                        format!(r##"<path d="{d}Z" fill="url(#g{i})"/>"##)
                    }
                };
            }
            let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 540"><defs>{defs}</defs>{body}</svg>"##);
            std::fs::write(format!("{to}/{}-{page:?}-{width}.svg", look.id()), svg).unwrap();
        }
    }

    #[test]
    fn color_at_handles_empty_and_single_stop() {
        let empty = color_at(&[], 0.5);
        assert_eq!((empty.at, empty.rgb, empty.transparency), (0.5, 0, 0.0));
        let one = color_at(&[stop(0.2, 0x123456, 0.25)], 0.7);
        assert_eq!((one.at, one.rgb, one.transparency), (0.7, 0x123456, 0.25));
    }
}
