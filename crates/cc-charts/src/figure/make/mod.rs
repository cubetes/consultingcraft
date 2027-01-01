//! A diagram style: what it changes between the plan of a figure and its drawing.

mod file;
mod hand;
mod shape;
#[cfg(test)]
mod tests;
mod words;

pub use file::Make;
pub use hand::Hand;

use super::draw::{frame_of, height_of, polygon, width_of, wrap};
use super::{Colors, Frame, Gradient, Line, Outline, Point, Role, Side, Spot, Stand, State, Text};
use crate::palette::{contrast_ratio, readable_on, relative_luminance};
use crate::pattern::Stop;
use crate::style::mix;
use file::{Case, Edge, Fill, Over, Rule};
pub(super) use shape::area;
use shape::reshaped;
use std::collections::BTreeSet;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::LazyLock;
use words::{apart, lightness, looks, tone, Names};

/// What words and icons need on what is behind them, with a little to spare for the rounding of colors.
const READS: f64 = 4.6;
const ICON_READS: f64 = 3.1;
const SPARE: f64 = 0.05;

/// PowerPoint for Mac drops the second of two stops that are less than about 0.3 % apart.
const LEAST_APART: f64 = 0.004;
/// More were never seen in PowerPoint.
const MOST_STOPS: usize = 10;

/// No edge comes closer to words than that.
const BEFORE_WORDS: f64 = 1.5;

/// How different two groups have to look in the hand of a theme, and a card or its edge from the slide. As `apart` has it.
const TOLD_APART: f64 = 25.0;
const LEAST_EDGE: f64 = 3.0;

/// Two parts are beside each other when their edges come this close.
const NEAR: f64 = 12.0;

impl Make {
    /// Those of ours that are files, in the order of the menu.
    pub fn ours() -> &'static [(&'static str, Make)] {
        static OURS: LazyLock<Vec<(&str, Make)>> = LazyLock::new(|| {
            let files = [
                (
                    "soft_light",
                    include_str!("../../../styles/soft_light.json"),
                ),
                (
                    "colored_glass",
                    include_str!("../../../styles/colored_glass.json"),
                ),
            ];
            let read = |(id, file)| {
                let mut make = Make::parsed(file).ok()?;
                make.is_chosen = id == "colored_glass";
                Some((id, make))
            };
            files.into_iter().filter_map(read).collect()
        });
        &OURS
    }

    /// The plan in this style, and the roles that stayed as in Plain, because the style would have blurred what they
    /// say. With `in_rows` every row is a figure of its own, as each meter is.
    pub(super) fn dress(
        &self,
        plan: Vec<Spot>,
        colors: Colors,
        in_rows: bool,
    ) -> (Vec<Spot>, BTreeSet<Role>) {
        let (mut out, plain) = self.dress_by(
            &self.rules(&plan),
            &plan,
            written(&plan),
            colors,
            in_rows,
            self.is_chosen,
        );
        // Where the panes of a stream reach into its arrow, they are in front. Else nobody would see it.
        let arrow = |s: &Spot| s.role == Role::Core && s.joint.is_some();
        let first = out.iter().position(|s| s.role == Role::Flow);
        if let (Some(flow), Some(arrow)) = (first, out.iter().position(arrow)) {
            if self.gap < 0.0 && flow < arrow {
                out[flow..=arrow].rotate_right(1);
            }
        }
        (out, plain)
    }

    /// With the rule of each shape. By hand, words can turn light or dark, and a run goes over the empty steps too.
    fn dress_by(
        &self,
        rules: &[Option<&Rule>],
        plan: &[Spot],
        mut words: Vec<Vec<Written>>,
        colors: Colors,
        in_rows: bool,
        by_hand: bool,
    ) -> (Vec<Spot>, BTreeSet<Role>) {
        let ground = colors.ground;
        let names = Names::new(colors);
        let body = |i: usize| plan[i].row.filter(|_| in_rows);
        let mut out = plan.to_vec();
        for (spot, outline) in out.iter_mut().zip(self.outlines(plan, rules, body)) {
            spot.outline = outline;
        }

        let same_rule = |i: usize, j: usize| matches!((rules[i], rules[j]), (Some(a), Some(b)) if std::ptr::eq(a, b));
        let same_color = |i: usize, j: usize| {
            same_rule(i, j) && (plan[i].fill, plan[i].own) == (plan[j].fill, plan[j].own)
        };
        let alike = |i: usize| (0..plan.len()).filter(move |&j| same_color(i, j));
        // All shapes with one rule stand in one light.
        let lay = |lights: &[Option<Light>], out: &mut [Spot]| {
            let edges: Vec<Vec<Point>> = out.iter().map(|s| polygon(&s.outline)).collect();
            let frames: Vec<Frame> = out.iter().map(|s| frame_of(&s.outline)).collect();
            for (i, light) in lights.iter().enumerate() {
                let Some(light) = light else { continue };
                let is_open = |j: usize| by_hand && in_rows && plan[j].state == State::Empty;
                let with_it = |&j: &usize| match light.over {
                    Over::Part => i == j,
                    _ => body(i) == body(j) && (same_rule(i, j) || is_open(j)),
                };
                let group = (0..plan.len()).filter(with_it).flat_map(|j| &edges[j]);
                let of_figure = |&j: &usize| body(i) == body(j) && lights[j].is_some();
                let center = middle(union((0..plan.len()).filter(of_figure).map(|j| frames[j])));
                let (angle, stops) = light.laid(frames[i], group, center, by_hand);
                paint(&mut out[i], angle, stops, ground);
            }
        };
        let light = |i: usize, words: &[&Written]| Light::new(rules[i]?, &plan[i], &names, words);
        // By hand only what does not read where it stands keeps the colors back.
        let mut is_poor = vec![!by_hand; plan.len()];
        if by_hand {
            let lights: Vec<Option<Light>> = (0..plan.len()).map(|i| light(i, &[])).collect();
            lay(&lights, &mut out);
            for i in (0..plan.len()).filter(|&i| alike(i).next() == Some(i)) {
                let shapes: Vec<usize> = alike(i).collect();
                let mut fills = Vec::new();
                for &j in &shapes {
                    let under = words[j].iter().flat_map(|w| places(w.room));
                    fills.extend(under.map(|p| seen_at(&out[j], p, ground)));
                }
                // Dark words would not read where panes of glass lap. A way in or out has its words at the free end.
                let may_turn = self.gap >= 0.0 || plan[i].role == Role::Flow;
                let two = may_turn.then(|| names.dark_and_light());
                let still_poor = turn(&mut words, &shapes, &fills, two);
                shapes.iter().for_each(|&j| is_poor[j] = still_poor);
            }
        }
        let lit = |i: usize| {
            let on_it = alike(i).filter(|_| is_poor[i]).flat_map(|j| &words[j]);
            light(i, &on_it.collect::<Vec<_>>())
        };
        let lights: Vec<Option<Light>> = (0..plan.len()).map(lit).collect();
        lay(&lights, &mut out);
        for (i, spot) in out
            .iter_mut()
            .enumerate()
            .filter(|(i, _)| lights[*i].is_some())
        {
            let at = words[i]
                .first()
                .map_or(middle(frame_of(&spot.outline)), |w| w.at);
            spot.fill = Some(seen_at(spot, at, ground));
        }
        for (spot, rule) in out.iter_mut().zip(rules) {
            if let Some(Edge(word, weight, clear)) = rule.and_then(|r| r.line.as_ref()) {
                let was = spot.line;
                // A mark without an edge is one with the line it ends, or small already.
                if was.is_none() && spot.role == Role::Mark {
                    continue;
                }
                let line = was.unwrap_or(Line {
                    rgb: 0,
                    weight_pt: *weight,
                    is_dashed: false,
                    ends: Default::default(),
                    clear: 0.0,
                });
                let now = spot.fill.unwrap_or(line.rgb);
                let line = Line {
                    rgb: names.color(word, now, spot.own),
                    weight_pt: if spot.role == Role::Road {
                        line.weight_pt
                    } else {
                        *weight
                    },
                    clear: clear / 100.0,
                    ..line
                };
                spot.line = Some(line).filter(|l| l.weight_pt > 0.0);
            }
        }

        let pairs = told_apart(plan);
        let mut plain = BTreeSet::new();
        loop {
            let blurred = blurred(plan, &out, &words, &pairs, colors, by_hand);
            if blurred.is_subset(&plain) {
                for w in words.iter().flatten().filter(|w| w.rgb != w.was) {
                    w.color(&mut out[w.of]);
                }
                return (out, plain);
            }
            for (i, was) in plan.iter().enumerate() {
                if blurred.contains(&was.role) {
                    let spot = &mut out[i];
                    (spot.fill, spot.gradient, spot.line) = (was.fill, None, was.line);
                    for w in &mut words[i] {
                        (w.rgb, w.on) = (w.was, was.fill.unwrap_or(ground));
                    }
                }
            }
            plain.extend(blurred);
        }
    }

    /// The rule for each shape.
    fn rules(&self, plan: &[Spot]) -> Vec<Option<&Rule>> {
        let usual = plan.iter().filter(|s| {
            s.state == State::Usual
                && matches!(
                    s.role,
                    Role::Part | Role::Heading | Role::Ring | Role::Layer
                )
        });
        let tones: BTreeSet<(u32, Option<u32>)> = usual.map(|s| (s.own, s.fill)).collect();
        let is_meter = |s: &Spot| s.role == Role::Part && s.state == State::Empty;
        // Their colors say something, so the light on them must not say more.
        let has_meaning = tones.len() > 1 || plan.iter().any(is_meter);
        plan.iter()
            .map(|s| match s.role {
                Role::Part | Role::Heading if has_meaning => self.rule(Role::Ring, s.state),
                role => self.rule(role, s.state),
            })
            .collect()
    }

    /// Gaps and corners. What makes up one body keeps its frame.
    fn outlines(
        &self,
        plan: &[Spot],
        rules: &[Option<&Rule>],
        body: impl Fn(usize) -> Option<usize>,
    ) -> Vec<Outline> {
        let wanted = |spot: &Spot| spot.joint.map_or(0.0, |joint| (joint - self.gap) / 2.0);
        let boxes: Vec<[Point; 4]> = plan.iter().filter_map(word_box).collect();
        let ways: Vec<f64> = (0..plan.len())
            .map(|i| match rules[i] {
                Some(_) => free_way(&plan[i], &boxes, wanted(&plan[i])),
                None => 0.0,
            })
            .collect();
        let joined = |i: &usize| rules[*i].is_some() && plan[*i].joint.is_some();
        let joined: Vec<usize> = (0..plan.len()).filter(joined).collect();
        // What stands beside a part in Plain, by part.
        let beside = |&i: &usize| {
            let words = boxes.iter().filter(|b| is_beside(&plan[i].outline, b));
            (i, words.collect::<Vec<_>>())
        };
        let beside: Vec<_> = joined.iter().map(beside).collect();
        let mut share = 1.0;
        loop {
            let out = self.outlines_at(plan, rules, &body, &joined, &ways, share);
            let is_free = |(i, words): &(usize, Vec<&[Point; 4]>)| {
                words.iter().all(|b| is_beside(&out[*i], b))
            };
            // To fit the figure into its room again moves its parts, and so a lap can come over a name.
            if self.gap >= 0.0 || share <= 0.0 || beside.iter().all(is_free) {
                return out;
            }
            share -= 0.25;
        }
    }

    /// With a `share` of the way that each part can go.
    fn outlines_at(
        &self,
        plan: &[Spot],
        rules: &[Option<&Rule>],
        body: &impl Fn(usize) -> Option<usize>,
        joined: &[usize],
        ways: &[f64],
        share: f64,
    ) -> Vec<Outline> {
        let mut out: Vec<Outline> = plan.iter().map(|s| s.outline.clone()).collect();
        for (i, spot) in plan.iter().enumerate().filter(|(i, _)| rules[*i].is_some()) {
            let (outline, sharp) = self.beside_its_other(plan, spot);
            // Parts of one kind move alike, so that a ring stays round.
            let is_like = |&j: &usize| {
                rules[j].is_some()
                    && plan[j].joint.is_some()
                    && (body(i), spot.role) == (body(j), plan[j].role)
            };
            let like = (0..plan.len()).filter(is_like).map(|j| ways[j]);
            let by = like
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap_or(0.0);
            // A small square would become a circle, and a fold hangs on its ribbon.
            let is_small = matches!(spot.role, Role::Mark | Role::Fold);
            let corner = if is_small { 0.0 } else { self.corner };
            out[i] = reshaped(&outline, by * share, corner, &sharp);
        }
        for which in joined.iter().map(|&i| body(i)).collect::<BTreeSet<_>>() {
            let members = || joined.iter().copied().filter(|&i| body(i) == which);
            let was = around(members().map(|i| &plan[i]));
            let is = union(members().map(|i| frame_of(&out[i])));
            for i in members() {
                out[i] = fitted(&out[i], is, was);
            }
        }
        for (outline, spot) in out.iter_mut().zip(plan) {
            if let (Outline::Rounded { frame, radius }, Some(text)) = (outline, &spot.text) {
                let own = match spot.outline {
                    Outline::Rounded { radius, .. } => radius,
                    _ => 0.0,
                };
                *radius = radius.min(free_radius(*frame, text.room)).max(own);
            }
        }
        out
    }

    /// The outline of a heading or of its text, and the corners that stay sharp because the two touch there. With a
    /// gap below 0 they reach into each other instead.
    fn beside_its_other(&self, plan: &[Spot], spot: &Spot) -> (Outline, Vec<Point>) {
        let of_row = |role| {
            let is_other = |s: &&Spot| s.role == role && s.row == spot.row && s.row.is_some();
            plan.iter().find(is_other)
        };
        let other = match spot.role {
            Role::Heading => of_row(Role::Fold).or_else(|| of_row(Role::Body)),
            Role::Body => of_row(Role::Heading),
            _ => None,
        };
        let Some(other) = other else {
            return (spot.outline.clone(), Vec::new());
        };
        if self.gap >= 0.0 || other.role == Role::Fold {
            let mine = polygon(&spot.outline);
            let is_mine = |p: &Point| mine.iter().any(|q| distance(*p, *q) < 1.0);
            let sharp = polygon(&other.outline).into_iter().filter(is_mine);
            return (spot.outline.clone(), sharp.collect());
        }
        // Left, top, right, bottom.
        let sides = |f: Frame| [f.x, f.y, f.x + f.width, f.y + f.height];
        let its_frame = frame_of(&other.outline);
        let (mut mine, its) = (sides(frame_of(&spot.outline)), sides(its_frame));
        let Some(side) = (0..4).find(|&k| (mine[k] - its[(k + 2) % 4]).abs() < 0.01) else {
            return (spot.outline.clone(), Vec::new());
        };
        let way = if side < 2 { -1.0 } else { 1.0 };
        let free = plan
            .iter()
            .filter_map(|s| match &s.text {
                Some(text) => Some(taken(text)),
                None => (s.role == Role::Icon).then(|| frame_of(&s.outline)),
            })
            .filter(|f| is_in(&corners(its_frame), middle(*f)))
            .map(|f| way * (sides(f)[(side + 2) % 4] - mine[side]) - BEFORE_WORDS);
        mine[side] += way * free.fold(-0.6 * self.gap, f64::min).max(0.0);
        let [x, y, right, bottom] = mine;
        let frame = Frame {
            x,
            y,
            width: right - x,
            height: bottom - y,
        };
        (Outline::Rounded { frame, radius: 0.0 }, Vec::new())
    }
}

/// The colors of a rule for one shape, each as it is to be seen, before they are laid on it. All words on shapes of this
/// color read on all of them.
struct Light {
    over: Over,
    angle: f64,
    fold: f64,
    stops: Vec<Stop>,
}

impl Light {
    fn new(rule: &Rule, spot: &Spot, names: &Names, words: &[&Written]) -> Option<Light> {
        let now = spot.fill?;
        let stop = |at: f64, word, clear: f64| Stop {
            at: at / 100.0,
            rgb: words
                .iter()
                .fold(names.color(word, now, spot.own), |rgb, w| w.reads_on(rgb)),
            transparency: clear / 100.0,
        };
        Some(match rule.fill.as_ref()? {
            Fill::Flat(word) => Light {
                over: Over::Part,
                angle: 0.0,
                fold: 0.0,
                stops: vec![stop(0.0, word, 0.0)],
            },
            Fill::Run(run) => Light {
                over: run.over,
                angle: run.angle,
                fold: run.fold / 100.0,
                stops: run
                    .stops
                    .iter()
                    .map(|(at, word, clear)| stop(*at, word, *clear))
                    .collect(),
            },
        })
    }

    /// Angle and stops across the frame of one shape. `group` are the edges of all shapes in this light, `center` is
    /// the middle of the figure. By hand, the run over a part starts at its edge and not at the corner of its frame.
    fn laid<'a>(
        &self,
        frame: Frame,
        group: impl Iterator<Item = &'a Point>,
        center: Point,
        by_hand: bool,
    ) -> (f64, Vec<Stop>) {
        let at = middle(frame);
        match self.over {
            Over::Center if distance(at, center) > 1.0 => {
                let angle = (at.1 - center.1).atan2(at.0 - center.0).to_degrees();
                (angle, piece(&self.stops, 0.0, 1.0))
            }
            Over::Part if by_hand => self.across(frame, group),
            Over::Part | Over::Center => (self.angle, piece(&self.stops, 0.0, 1.0)),
            Over::Figure => self.across(frame, group),
        }
    }

    /// From the first to the last edge of a group, as much of it as lies on this frame.
    fn across<'a>(&self, frame: Frame, group: impl Iterator<Item = &'a Point>) -> (f64, Vec<Stop>) {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let along = |p: Point| p.0 * cos + p.1 * sin;
        let ends = (f64::MAX, f64::MIN);
        let (low, high) = group.fold(ends, |(low, high), p| {
            (low.min(along(*p)), high.max(along(*p)))
        });
        let half = reach(frame, self.angle);
        let of_run = |own: f64, off: f64| {
            let of_all = (along(middle(frame)) + off - low) / (high - low).max(1e-6);
            let place = (1.0 - self.fold) * of_all + self.fold * own;
            // Else the ends of a run that fits have a second stop beside them.
            (place * 1e6).round() / 1e6
        };
        (
            self.angle,
            piece(&self.stops, of_run(0.0, -half), of_run(1.0, half)),
        )
    }
}

/// From the middle of a frame to its last corner, along an angle: half the way of a gradient over it.
fn reach(frame: Frame, angle: f64) -> f64 {
    let (sin, cos) = angle.to_radians().sin_cos();
    (frame.width * cos.abs() + frame.height * sin.abs()) / 2.0
}

/// The color of a run at one place. `from_there` asks for what comes after a hard edge, else for what comes before it.
fn color_at(stops: &[Stop], at: f64, from_there: bool) -> Stop {
    let next = stops.partition_point(|s| s.at < at || (from_there && s.at == at));
    let (a, b) = (
        stops[next.saturating_sub(1)],
        stops[next.min(stops.len() - 1)],
    );
    let share = if b.at > a.at {
        (at - a.at) / (b.at - a.at)
    } else {
        0.0
    };
    Stop {
        at,
        rgb: mix(a.rgb, b.rgb, (share * 100.0).round() as u32),
        transparency: a.transparency + (b.transparency - a.transparency) * share,
    }
}

/// A run from one place on it to another, both of which can lie beyond its ends, as stops from 0 to 1.
fn piece(stops: &[Stop], from: f64, to: f64) -> Vec<Stop> {
    let inner = stops.iter().filter(|s| from < s.at && s.at < to);
    let inner = inner.map(|s| Stop {
        at: (s.at - from) / (to - from),
        ..*s
    });
    let mut out = vec![Stop {
        at: 0.0,
        ..color_at(stops, from, true)
    }];
    out.extend(inner);
    out.push(Stop {
        at: 1.0,
        ..color_at(stops, to, false)
    });
    let looks_same = |a: &Stop, b: &Stop| (a.rgb, a.transparency) == (b.rgb, b.transparency);
    if out.iter().all(|s| looks_same(s, &out[0])) {
        out.truncate(1);
        return out;
    }
    // lean: a run of nine or ten colors can lose one of its own next to its start; draw it in parts if one ever has to.
    while out.len() > MOST_STOPS {
        let is_twice =
            |&i: &usize| looks_same(&out[i], &out[i - 1]) || looks_same(&out[i], &out[i + 1]);
        let twice = (1..out.len() - 1).find(is_twice).unwrap_or(1);
        out.remove(twice);
    }
    for i in 1..out.len() {
        out[i].at = out[i].at.max(out[i - 1].at + LEAST_APART);
    }
    let last = out.len() - 1;
    out[last].at = 1.0;
    for i in (1..last).rev() {
        out[i].at = out[i].at.min(out[i + 1].at - LEAST_APART);
    }
    out
}

/// Lays stops, each with the color to be seen, on a shape.
fn paint(spot: &mut Spot, angle: f64, mut stops: Vec<Stop>, ground: u32) {
    for stop in &mut stops {
        (stop.rgb, stop.transparency) = through(stop.rgb, stop.transparency, ground);
    }
    if stops.len() == 1 && stops[0].transparency == 0.0 {
        (spot.fill, spot.gradient) = (Some(stops[0].rgb), None);
    } else {
        // A hair below 0 would come out as 360.
        let angle = angle.rem_euclid(360.0) % 360.0;
        spot.gradient = Some(Gradient { angle, stops });
    }
}

/// The color that looks like `seen` when the ground shines through it, as clear as asked or as far as there is one.
fn through(seen: u32, clear: f64, ground: u32) -> (u32, f64) {
    let channels = |rgb: u32| [16, 8, 0].map(|shift| f64::from(rgb >> shift & 0xFF));
    let (s, g) = (channels(seen), channels(ground));
    let most = |i: usize| match s[i] - g[i] {
        d if d < 0.0 => s[i] / g[i],
        d if d > 0.0 => (255.0 - s[i]) / (255.0 - g[i]),
        _ => 1.0,
    };
    let clear = (0..3).map(most).fold(clear, f64::min);
    if clear >= 1.0 {
        return (seen, 1.0);
    }
    let channel = |i: usize| {
        ((s[i] - g[i] * clear) / (1.0 - clear))
            .round()
            .clamp(0.0, 255.0)
    };
    ((0..3).fold(0, |out, i| out << 8 | channel(i) as u32), clear)
}

/// What one sees of a stop.
fn seen(stop: &Stop, ground: u32) -> u32 {
    let channel = |shift: u32| {
        let of = |rgb: u32| f64::from(rgb >> shift & 0xFF);
        let mixed = of(stop.rgb) + (of(ground) - of(stop.rgb)) * stop.transparency;
        (mixed.round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// The color one sees at a place on a shape.
fn seen_at(spot: &Spot, at: Point, ground: u32) -> u32 {
    let Some(Gradient { angle, stops }) = &spot.gradient else {
        return spot.fill.unwrap_or(ground);
    };
    let frame = frame_of(&spot.outline);
    let (sin, cos) = angle.to_radians().sin_cos();
    let center = middle(frame);
    let off = (at.0 - center.0) * cos + (at.1 - center.1) * sin;
    let place = 0.5 + off / reach(frame, *angle).max(1e-6) / 2.0;
    seen(&color_at(stops, place.clamp(0.0, 1.0), true), ground)
}

/// Places all over a room, given by its corners.
fn places([a, b, _, d]: [Point; 4]) -> Vec<Point> {
    let way = |a: f64, b: f64, d: f64, (u, v): Point| a + (b - a) * u + (d - a) * v;
    let across = [0.0, 0.25, 0.5, 0.75, 1.0].into_iter();
    let shares = across.flat_map(|u| [0.1, 0.5, 0.9].map(|v| (u, v)));
    let at = |share| (way(a.0, b.0, d.0, share), way(a.1, b.1, d.1, share));
    shares.map(at).collect()
}

/// A paragraph or an icon that stands on a shape.
#[derive(Clone)]
struct Written {
    /// Which shape of the plan it is, and its color there.
    of: usize,
    was: u32,
    rgb: u32,
    /// The contrast it needs.
    least: f64,
    at: Point,
    /// The corners around it.
    room: [Point; 4],
    /// A color on which it reads: the fill in Plain.
    on: u32,
}

impl Written {
    /// The color, or the nearest tone of it on which this reads as well as it has to: as in Plain, if that is less. So
    /// words never take a shape further from Plain than its rule does, and tones stay apart.
    fn reads_on(&self, rgb: u32) -> u32 {
        let least = self.needs();
        if contrast_ratio(self.rgb, rgb) >= least {
            return rgb;
        }
        let light = relative_luminance(self.rgb);
        let is_lighter = light > relative_luminance(self.on);
        let limit = if is_lighter {
            (light + 0.05) / least
        } else {
            (light + 0.05) * least
        };
        tone(rgb, looks((limit - 0.05).clamp(0.0, 1.0)))
    }

    fn needs(&self) -> f64 {
        self.least.min(contrast_ratio(self.rgb, self.on))
    }

    /// Gives what it is in the plan its color.
    fn color(&self, spot: &mut Spot) {
        match &mut spot.text {
            Some(text) => {
                let its = text.paragraphs.iter_mut().filter(|p| p.rgb == self.was);
                its.for_each(|p| p.rgb = self.rgb);
            }
            None => spot.fill = Some(self.rgb),
        }
    }
}

/// Words that would not read on the new colors under them turn to the dark or the light one of `two`, where that reads
/// better. Those of one color on all these shapes turn together. Gives whether some still do not read.
fn turn(
    words: &mut [Vec<Written>],
    shapes: &[usize],
    fills: &[u32],
    two: Option<[u32; 2]>,
) -> bool {
    let worst = |rgb: u32| {
        let reads = fills.iter().map(|&f| contrast_ratio(rgb, f));
        reads.fold(f64::MAX, f64::min)
    };
    let is_poor = |w: &&Written| worst(w.rgb) < w.needs();
    let on_them = shapes.iter().flat_map(|&i| &words[i]);
    let poor: BTreeSet<u32> = on_them.filter(is_poor).map(|w| w.was).collect();
    for (was, [dark, light]) in poor.into_iter().zip(two.into_iter().cycle()) {
        let (rgb, on) = if worst(dark) > worst(light) {
            (dark, 0xFFFFFF)
        } else {
            (light, 0)
        };
        if worst(rgb) <= worst(was) {
            continue;
        }
        for &i in shapes {
            let alike = words[i].iter_mut().filter(|w| w.was == was);
            alike.for_each(|w| (w.rgb, w.on) = (rgb, on));
        }
    }
    let mut on_them = shapes.iter().flat_map(|&i| &words[i]);
    on_them.any(|w| is_poor(&w))
}

fn is_shape(spot: &Spot) -> bool {
    spot.fill.is_some() && spot.role != Role::Icon
}

/// What stands on each shape. A text without a shape under it stands on the slide, which no style changes.
fn written(plan: &[Spot]) -> Vec<Vec<Written>> {
    let edges: Vec<Vec<Point>> = plan
        .iter()
        .map(|s| {
            if is_shape(s) {
                polygon(&s.outline)
            } else {
                Vec::new()
            }
        })
        .collect();
    let mut out: Vec<Vec<Written>> = plan.iter().map(|_| Vec::new()).collect();
    for (n, spot) in plan.iter().enumerate() {
        let (at, least, colors): (Point, f64, Vec<u32>) = match (&spot.text, spot.fill) {
            (Some(text), _) => {
                let colors = text.paragraphs.iter().map(|p| p.rgb).collect();
                (middle(text.room), READS, colors)
            }
            (None, Some(rgb)) if spot.role == Role::Icon => {
                (middle(frame_of(&spot.outline)), ICON_READS, vec![rgb])
            }
            _ => continue,
        };
        if let Some(under) = edges[..=n].iter().rposition(|e| is_in(e, at)) {
            let on = plan[under].fill.unwrap_or(0);
            let room = word_box(spot).unwrap_or([at; 4]);
            let written = |rgb| Written {
                room,
                of: n,
                was: rgb,
                rgb,
                least,
                at,
                on,
            };
            out[under].extend(colors.into_iter().map(written));
        }
    }
    out
}

/// Whose difference says something: highlighted or set back, full or empty, and one color beside another.
fn told_apart(plan: &[Spot]) -> Vec<(usize, usize)> {
    let mut out = neighbors(plan);
    for (a, one) in plan.iter().enumerate() {
        for (b, other) in plan.iter().enumerate().filter(|(_, o)| o.role == one.role) {
            let is_told = match one.state {
                State::Marked => other.state == State::Back,
                State::Empty => other.state != State::Empty,
                _ => false,
            };
            if is_told {
                out.push((a, b));
            }
        }
    }
    out
}

/// Shapes of different colors that touch, are close to each other or lie on each other.
fn neighbors(plan: &[Spot]) -> Vec<(usize, usize)> {
    let shapes: Vec<(usize, Frame, Vec<Point>)> = plan
        .iter()
        .enumerate()
        .filter(|(_, s)| is_shape(s) && s.role != Role::Mark)
        .map(|(i, s)| (i, frame_of(&s.outline), polygon(&s.outline)))
        .collect();
    let is_far = |a: Frame, b: Frame| {
        let beside = |a: f64, width: f64, b: f64| b - (a + width) > NEAR;
        beside(a.x, a.width, b.x)
            || beside(b.x, b.width, a.x)
            || beside(a.y, a.height, b.y)
            || beside(b.y, b.height, a.y)
    };
    let mut out = Vec::new();
    for (n, (i, one, a)) in shapes.iter().enumerate() {
        for (j, other, b) in &shapes[n + 1..] {
            if plan[*i].own == plan[*j].own || is_far(*one, *other) {
                continue;
            }
            let touches = a.iter().any(|p| b.iter().any(|q| distance(*p, *q) < NEAR));
            if touches || is_in(a, middle(*other)) {
                out.push((*i, *j));
            }
        }
    }
    out
}

/// The quiet ground of texts: that it is there is enough.
fn is_quiet(role: Role) -> bool {
    matches!(role, Role::Body | Role::Measure | Role::Tile)
}

/// The roles that say less than in Plain: too close to the ground or to each other, in another order, or not to be read
/// on. Our own hands are looked at more closely, so they may go further: words have to read where they stand, two groups
/// have to be told apart at a glance, and a quiet ground may be as light as the slide, if it has an edge.
fn blurred(
    plan: &[Spot],
    styled: &[Spot],
    words: &[Vec<Written>],
    pairs: &[(usize, usize)],
    colors: Colors,
    by_hand: bool,
) -> BTreeSet<Role> {
    let ground = colors.ground;
    // The rings around the groups have this color.
    let ink = readable_on(colors.style.ink, ground);
    let line_of = |l: &Line| mix(l.rgb, ground, (l.clear * 100.0).round() as u32);
    let color = |spot: &Spot| match (spot.fill, &spot.line) {
        (None, Some(l)) => line_of(l),
        _ => seen_at(spot, middle(frame_of(&spot.outline)), ground),
    };
    let was: Vec<u32> = plan.iter().map(color).collect();
    let is: Vec<u32> = styled.iter().map(color).collect();
    let mut out = BTreeSet::new();
    for (i, spot) in styled.iter().enumerate() {
        let (now, before) = (
            contrast_ratio(is[i], ground),
            contrast_ratio(was[i], ground),
        );
        let is_seen = by_hand && {
            let stops = spot.gradient.iter().flat_map(|g| &g.stops);
            let edges = stops
                .map(|s| seen(s, ground))
                .chain(spot.line.as_ref().map(line_of));
            let has_edge = edges.chain([is[i]]).any(|c| apart(c, ground) >= LEAST_EDGE);
            apart(is[i], ground) >= TOLD_APART || is_quiet(spot.role) && has_edge
        };
        let is_lost = now < 1.2 && now < before - 0.005 && !is_seen;
        let is_read = |w: &Written| {
            let reads = |fill: u32| contrast_ratio(w.rgb, fill) >= w.needs() - SPARE;
            match &spot.gradient {
                Some(_) if by_hand => places(w.room)
                    .into_iter()
                    .all(|p| reads(seen_at(spot, p, ground))),
                Some(g) => g.stops.iter().all(|s| reads(seen(s, ground))),
                None => reads(is[i]),
            }
        };
        if is_lost || !words[i].iter().all(is_read) {
            out.insert(spot.role);
        }
    }
    for &(a, b) in pairs {
        let before = apart(was[a], was[b]);
        let (one, other) = (&plan[a], &plan[b]);
        let states = [one.state, other.state];
        let is_told = states.contains(&State::Marked) && states.contains(&State::Back);
        // A ring and what it goes around are told apart by their place, and its heading says that a card is highlighted.
        let is_around = one.role == Role::Ring && [one.own, other.own].contains(&ink);
        let by_place = one.role != other.role || is_around || is_quiet(one.role);
        let least = match by_hand {
            true if by_place => 0.0,
            true if !is_told => (0.6 * before).min(TOLD_APART),
            _ => 0.9 * before,
        };
        if apart(is[a], is[b]) < least {
            out.extend([plan[a].role, plan[b].role]);
        }
    }
    // Levels go from dark to light or the other way.
    let is_level = |i: &usize| plan[*i].role == Role::Layer && plan[*i].state == State::Usual;
    let levels: Vec<usize> = (0..plan.len()).filter(is_level).collect();
    let step =
        |of: &[u32], pair: &[usize]| lightness(of[pair[0]]).total_cmp(&lightness(of[pair[1]]));
    if levels
        .windows(2)
        .any(|pair| step(&was, pair) != step(&is, pair))
    {
        out.insert(Role::Layer);
    }
    out
}

fn middle(f: Frame) -> Point {
    (f.x + f.width / 2.0, f.y + f.height / 2.0)
}

fn distance(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// The largest corner that leaves the words their room: PowerPoint keeps them inside the curve.
fn free_radius(frame: Frame, room: Frame) -> f64 {
    let beside = (room.x - frame.x).min(frame.x + frame.width - room.x - room.width);
    let above = (room.y - frame.y).min(frame.y + frame.height - room.y - room.height);
    beside.min(above).max(0.0) / (1.0 - FRAC_1_SQRT_2)
}

fn corners(f: Frame) -> [Point; 4] {
    let (right, bottom) = (f.x + f.width, f.y + f.height);
    [(f.x, f.y), (right, f.y), (right, bottom), (f.x, bottom)]
}

fn union(frames: impl Iterator<Item = Frame>) -> Frame {
    let joined = frames.reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Frame {
            x,
            y,
            width: (a.x + a.width).max(b.x + b.width) - x,
            height: (a.y + a.height).max(b.y + b.height) - y,
        }
    });
    joined.unwrap_or(Frame {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    })
}

fn around<'a>(spots: impl Iterator<Item = &'a Spot>) -> Frame {
    union(spots.map(|s| frame_of(&s.outline)))
}

/// The corners around the words or the icon of a shape, turned as they are.
fn word_box(spot: &Spot) -> Option<[Point; 4]> {
    let frame = match &spot.text {
        Some(text) => taken(text),
        None if spot.role == Role::Icon => frame_of(&spot.outline),
        None => return None,
    };
    let (sin, cos) = spot.turn.to_radians().sin_cos();
    let (x, y) = middle(frame_of(&spot.outline));
    Some(corners(frame).map(|p| {
        let (dx, dy) = (p.0 - x, p.1 - y);
        (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
    }))
}

/// How far the edge of a shape can move, `wanted` at most: out until it comes close to words beside it, in until it
/// touches its own.
fn free_way(spot: &Spot, boxes: &[[Point; 4]], wanted: f64) -> f64 {
    if wanted == 0.0 {
        return 0.0;
    }
    let edge = polygon(&spot.outline);
    let center = |b: &[Point; 4]| ((b[0].0 + b[2].0) / 2.0, (b[0].1 + b[2].1) / 2.0);
    let is_out = wanted > 0.0;
    let near = boxes.iter().filter(|b| is_in(&edge, center(b)) != is_out);
    let spare = if is_out { BEFORE_WORDS } else { 0.0 };
    let ways = near.map(|b| (space_between(&edge, b) - spare).max(0.0));
    wanted.signum() * ways.fold(wanted.abs(), f64::min)
}

/// Whether no corner of the words lies in the shape, and none of the shape in the words.
fn is_beside(outline: &Outline, words: &[Point; 4]) -> bool {
    let edge = polygon(outline);
    !edge.iter().any(|&p| is_in(words, p)) && !words.iter().any(|&p| is_in(&edge, p))
}

/// Between the edges of two closed lines.
fn space_between(a: &[Point], b: &[Point]) -> f64 {
    let to_edge = |p: Point, edge: &[Point]| {
        let next = edge.iter().cycle().skip(1);
        let far = edge.iter().zip(next).map(|(&from, &to)| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let along = (p.0 - from.0) * dx + (p.1 - from.1) * dy;
            let t = (along / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            distance(p, (from.0 + dx * t, from.1 + dy * t))
        });
        far.fold(f64::MAX, f64::min)
    };
    let ways = a.iter().map(|&p| to_edge(p, b));
    ways.chain(b.iter().map(|&p| to_edge(p, a)))
        .fold(f64::MAX, f64::min)
}

/// Around the words of a text, as they break in their room.
fn taken(text: &Text) -> Frame {
    let room = text.room;
    let height = height_of(&text.paragraphs, room.width).min(room.height);
    let lines = text.paragraphs.iter().flat_map(|p| {
        let lines = wrap(&p.text, p.size_pt, p.is_strong, room.width);
        lines
            .into_iter()
            .map(|line| width_of(&line, p.size_pt, p.is_strong))
    });
    let width = lines.fold(0.0, f64::max).min(room.width);
    let before = match text.side {
        Side::Left => 0.0,
        Side::Middle => 0.5,
        Side::Right => 1.0,
    };
    let above = match text.stand {
        Stand::Top => 0.0,
        Stand::Middle => 0.5,
        Stand::Bottom => 1.0,
    };
    Frame {
        x: room.x + (room.width - width) * before,
        y: room.y + (room.height - height) * above,
        width,
        height,
    }
}

/// The outline moved and stretched as the first frame has to be to become the second.
fn fitted(outline: &Outline, from: Frame, to: Frame) -> Outline {
    let (kx, ky) = (
        to.width / from.width.max(1e-6),
        to.height / from.height.max(1e-6),
    );
    let at = |p: Point| (to.x + (p.0 - from.x) * kx, to.y + (p.1 - from.y) * ky);
    let frame = |f: &Frame| {
        let (x, y) = at((f.x, f.y));
        Frame {
            x,
            y,
            width: f.width * kx,
            height: f.height * ky,
        }
    };
    match outline {
        Outline::Rounded { frame: f, radius } => Outline::Rounded {
            frame: frame(f),
            radius: *radius,
        },
        Outline::Oval(f) => Outline::Oval(frame(f)),
        Outline::Path { steps, is_closed } => Outline::Path {
            steps: steps.iter().map(|step| step.map(at)).collect(),
            is_closed: *is_closed,
        },
    }
}

/// Whether a place lies inside a closed line.
pub(super) fn is_in(edge: &[Point], at: Point) -> bool {
    let crossed = edge
        .iter()
        .zip(edge.iter().cycle().skip(1))
        .filter(|(a, b)| {
            (a.1 > at.1) != (b.1 > at.1) && at.0 < a.0 + (at.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)
        });
    crossed.count() % 2 == 1
}
