//! A picture of a figure, for looking at it without PowerPoint.

use super::draw::{frame_of, lines_of, polygon};
use super::{End, Frame, Gradient, Outline, Point, Side, Spot};
use std::fmt::Write;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn path(outline: &Outline) -> String {
    let mut d = String::new();
    let Outline::Path { steps, is_closed } = outline else {
        return d;
    };
    for (i, [a, b, end]) in steps.iter().enumerate() {
        let _ = match i {
            0 => write!(d, "M{:.2} {:.2}", end.0, end.1),
            _ if a == end && b == end => write!(d, "L{:.2} {:.2}", end.0, end.1),
            _ => write!(
                d,
                "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                a.0, a.1, b.0, b.1, end.0, end.1
            ),
        };
    }
    if *is_closed {
        d.push('Z');
    }
    d
}

/// An arrow head or a dot at `at`, on a line that comes from `from`.
fn end_mark(end: End, at: Point, from: Point, rgb: u32, weight: f64) -> String {
    match end {
        End::Plain => String::new(),
        End::Dot => format!(
            "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"#{rgb:06X}\"/>",
            at.0,
            at.1,
            1.5 * weight
        ),
        End::Arrow => {
            let angle = (at.1 - from.1).atan2(at.0 - from.0);
            let long = 4.0 + 2.0 * weight;
            let corner = |by: f64| {
                (
                    at.0 - long * (angle + by).cos(),
                    at.1 - long * (angle + by).sin(),
                )
            };
            let (a, b) = (corner(0.45), corner(-0.45));
            format!(
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"#{rgb:06X}\"/>",
                at.0, at.1, a.0, a.1, b.0, b.1
            )
        }
    }
}

/// A gradient across a frame, as PowerPoint lays one that does not bend with the shape.
fn run(n: usize, gradient: &Gradient, f: Frame) -> String {
    let (sin, cos) = gradient.angle.to_radians().sin_cos();
    let half = (f.width * cos.abs() + f.height * sin.abs()) / 2.0;
    let (x, y) = (f.x + f.width / 2.0, f.y + f.height / 2.0);
    let mut out = format!(
        "<linearGradient id=\"run{n}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\">",
        x - half * cos, y - half * sin, x + half * cos, y + half * sin
    );
    for stop in &gradient.stops {
        let _ = write!(
            out,
            "<stop offset=\"{:.4}\" stop-color=\"#{:06X}\" stop-opacity=\"{:.3}\"/>",
            stop.at,
            stop.rgb,
            1.0 - stop.transparency
        );
    }
    out + "</linearGradient>\n"
}

/// On a slide of 960 x 540 pt.
pub fn svg(spots: &[Spot], ground: u32, font: &str) -> String {
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"960\" height=\"540\" viewBox=\"0 0 960 540\">\n<rect width=\"960\" height=\"540\" fill=\"#{ground:06X}\"/>\n"
    );
    for (n, spot) in spots.iter().enumerate() {
        let frame = frame_of(&spot.outline);
        let middle = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
        let _ = writeln!(
            out,
            "<g transform=\"rotate({:.2} {:.2} {:.2})\">",
            spot.turn, middle.0, middle.1
        );
        let fill = match &spot.gradient {
            Some(gradient) => {
                out += &run(n, gradient, frame);
                format!("url(#run{n})")
            }
            None => spot.fill.map_or("none".into(), |rgb| format!("#{rgb:06X}")),
        };
        let stroke = spot.line.map_or(String::new(), |l| {
            let dash = if l.is_dashed {
                " stroke-dasharray=\"4 3\""
            } else {
                ""
            };
            let clear = if l.clear > 0.0 {
                format!(" stroke-opacity=\"{:.3}\"", 1.0 - l.clear)
            } else {
                String::new()
            };
            format!(
                " stroke=\"#{:06X}\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\"{dash}{clear}",
                l.rgb, l.weight_pt
            )
        });
        let _ = match &spot.outline {
            Outline::Rounded { .. } if spot.fill.is_none() && spot.line.is_none() => Ok(()),
            Outline::Rounded { frame: f, radius } => writeln!(
                out,
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{radius:.2}\" fill=\"{fill}\"{stroke}/>",
                f.x, f.y, f.width, f.height
            ),
            Outline::Oval(_) => writeln!(
                out,
                "<ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{fill}\"{stroke}/>",
                middle.0, middle.1, frame.width / 2.0, frame.height / 2.0
            ),
            Outline::Path { .. } => writeln!(out, "<path d=\"{}\" fill=\"{fill}\"{stroke}/>", path(&spot.outline)),
        };
        if let Some(line) = spot.line {
            let points = polygon(&spot.outline);
            if let [first, second, .., before, last] = points[..] {
                out += &end_mark(line.ends[0], first, second, line.rgb, line.weight_pt);
                out += &end_mark(line.ends[1], last, before, line.rgb, line.weight_pt);
            } else if let [first, last] = points[..] {
                out += &end_mark(line.ends[0], first, last, line.rgb, line.weight_pt);
                out += &end_mark(line.ends[1], last, first, line.rgb, line.weight_pt);
            }
        }
        if let Some(text) = &spot.text {
            let room = text.room;
            let (x, anchor) = match text.side {
                Side::Left => (room.x, "start"),
                Side::Middle => (room.x + room.width / 2.0, "middle"),
                Side::Right => (room.x + room.width, "end"),
            };
            for (y, line, p) in lines_of(text) {
                let weight = if p.is_strong { 700 } else { 400 };
                let _ = writeln!(
                    out,
                    "<text x=\"{x:.2}\" y=\"{:.2}\" font-family=\"{}, Helvetica Neue, sans-serif\" font-size=\"{}\" font-weight=\"{weight}\" \
                     fill=\"#{:06X}\" text-anchor=\"{anchor}\">{}</text>",
                    y + p.size_pt * 0.95,
                    escape(font),
                    p.size_pt,
                    p.rgb,
                    escape(&line)
                );
            }
        }
        out += "</g>\n";
    }
    out + "</svg>\n"
}
