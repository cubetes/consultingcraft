//! The hands of our own themes: styles with what a file from outside cannot have, because it takes code that knows the
//! figure.

use super::super::common::Paint;
use super::super::draw::{hues, line_to};
use super::super::Family;
use super::words::Word;
use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;

/// A heading has light in its free end only from this width on, this far behind its words.
const LEAST_FREE: f64 = 24.0;
const BEHIND_WORDS: f64 = 10.0;

/// A wider middle is quiet ground.
const WIDE_MIDDLE: f64 = 170.0;

/// Handles of a quarter circle, for a radius of 1.
const ROUND: f64 = 0.5523;

/// A style that belongs to one of our themes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hand {
    pub make: Make,
    /// For the end of a heading that its words leave free. It starts in the color of the heading.
    end: Option<Rule>,
    /// The filled steps of a meter, from its first step to its last.
    steps: Option<Rule>,
    /// What stands above all parts: a result, an objective, the middle of a hub. `None`: there is only `make`.
    lead: Option<Rule>,
    /// The middle of a hub where it is not as `lead`.
    heart: Option<Rule>,
    sign: Option<Sign>,
    /// The number in a heading.
    number: Option<Word>,
    /// The second group, where Plain has another color of the theme.
    second: Option<Word>,
}

/// The one shape that is added to a part.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sign {
    of: Kind,
    look: Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Dots,
    Arcs,
    Threads,
}

/// Where the words of all headings of a figure leave room.
struct Free {
    width: f64,
    /// By heading: whether the room is to the left of its words.
    heads: BTreeMap<usize, bool>,
}

/// A place in the plan, and a shape that goes right above it.
type Added = (usize, Spot);

impl Hand {
    /// For the id of a look. A theme that somebody made has no hand of its own and gets Soft Light.
    pub fn of(look: &str) -> &'static Hand {
        static HANDS: LazyLock<BTreeMap<String, Hand>> = LazyLock::new(|| {
            let file = include_str!("../../../styles/themes_own.json");
            serde_json::from_str(file).unwrap_or_default()
        });
        static USUAL: LazyLock<Hand> = LazyLock::new(|| Hand {
            make: Make::ours()[0].1.clone(),
            end: None,
            steps: None,
            lead: None,
            heart: None,
            sign: None,
            number: None,
            second: None,
        });
        HANDS.get(look).unwrap_or(&USUAL)
    }

    /// As `Make::dress`, with the shapes that the hand adds.
    pub(in super::super) fn dress(
        &self,
        mut plan: Vec<Spot>,
        colors: Colors,
        family: Family,
    ) -> (Vec<Spot>, BTreeSet<Role>) {
        let is_meter = family == Family::Meters;
        if self.lead.is_none() {
            return self.make.dress(plan, colors, is_meter);
        }
        let names = Names::new(colors);
        let on_them = written(&plan);
        self.color_second(&mut plan, colors, &names);
        // The gap of a hand comes on top of the one in Plain. An edge in the color of the slide is a gap already.
        for part in plan.iter_mut().filter(|s| s.joint.is_some()) {
            let edge = part.line.filter(|line| line.rgb == colors.ground);
            part.joint = Some(edge.map_or(0.0, |line| line.weight_pt));
        }
        // Beside a highlighted part the ways in and out are set back as far as all others.
        let has_marked = plan.iter().any(|s| s.state == State::Marked);
        if has_marked {
            for way in plan.iter_mut().filter(|s| s.role == Role::Flow) {
                way.fill = Some(mix(way.own, colors.ground, 80));
            }
        }
        let free = free_ends(&plan, &on_them);
        // Under its words a heading with light at its end has one color.
        let still = self
            .end
            .as_ref()
            .and_then(|rule| match rule.fill.as_ref()? {
                Fill::Run(run) if free.is_some() => Some(Rule {
                    fill: Some(Fill::Flat(run.stops.first()?.1.clone())),
                    line: None,
                }),
                _ => None,
            });
        let words: Vec<[Point; 4]> = plan.iter().filter_map(word_box).collect();
        let is_dot = |s: &&Spot| s.role == Role::Mark && s.name.ends_with(" dot");
        // On a very small figure they lie on names.
        let has_free_dots = plan.iter().filter(is_dot).all(|s| is_free(s, &words, 0.0));
        let rules: Vec<Option<&Rule>> = plan
            .iter()
            .map(|spot| match (&still, spot.role, spot.state) {
                (Some(still), Role::Heading, State::Usual | State::Marked) => Some(still),
                (_, Role::Mark, _) if !has_free_dots => None,
                _ => self.rule(spot, &plan, colors, is_meter),
            })
            .collect();
        // The teeth of a cog are round enough.
        let corner = if family == Family::Cogs {
            0.0
        } else {
            self.make.corner
        };
        let make = Make {
            corner,
            ..self.make.clone()
        };
        let (mut out, plain) =
            make.dress_by(&rules, &plan, on_them.clone(), colors, is_meter, true);

        if !plain.contains(&Role::Heading) {
            self.color_numbers(&mut out, &on_them, &names, colors.ground);
            if let (Some(rule), Some(free)) = (&self.end, &free) {
                for (&i, &is_left) in &free.heads {
                    light_end(
                        &mut out[i],
                        rule,
                        free.width,
                        is_left,
                        &names,
                        colors.ground,
                    );
                }
            }
        }
        if let Some(rule) = self.steps.as_ref().filter(|_| !plain.contains(&Role::Part)) {
            let hue = hues(colors.style, colors.ground)[0];
            for steps in meters(&plan) {
                light_along(&mut out, &steps, 1.0, rule, &names, colors.ground, |s| {
                    s.state != State::Empty && s.own == hue
                });
            }
        }
        let levels: Vec<usize> = (0..plan.len())
            .filter(|&i| plan[i].role == Role::Layer)
            .collect();
        let has_words = levels.iter().any(|&i| !on_them[i].is_empty());
        let rule = self.make.rule(Role::Layer, State::Usual);
        let over_all =
            |r: &&Rule| matches!(&r.fill, Some(Fill::Run(run)) if run.over == Over::Figure);
        if let Some(rule) = rule.filter(over_all) {
            if !(plain.contains(&Role::Layer) || has_marked || has_words) {
                // Half the way, so that an edge stays to the next level.
                light_along(&mut out, &levels, 0.5, rule, &names, colors.ground, |_| {
                    true
                });
            }
        }
        let mut added: Vec<Added> = self.light_road(&mut out, &names).into_iter().collect();
        if let Some(sign) = &self.sign {
            added.extend(sign.on(&plan, free, self.make.gap, &names, colors));
        }
        added.sort_by_key(|(at, _)| *at);
        for (at, mut spot) in added.into_iter().rev() {
            if out.iter().any(|s| s.name == spot.name) {
                spot.name = format!("{} dots", out[at].name);
            }
            out.insert(at + 1, spot);
        }
        (out, plain)
    }

    /// The rule for a shape in its figure.
    fn rule(&self, spot: &Spot, plan: &[Spot], colors: Colors, is_meter: bool) -> Option<&Rule> {
        let of_make = |role, state| self.make.rule(role, state);
        let has_marked = plan.iter().any(|s| s.state == State::Marked);
        let has_rule_for_marked = self.make.roles.contains_key(&Case::Marked);
        match (spot.role, spot.state) {
            // One that warns keeps the color of its warning.
            (Role::Part, State::Usual) if is_meter => {
                let is_first = spot.own == hues(colors.style, colors.ground)[0];
                self.steps.as_ref().filter(|_| is_first)
            }
            (Role::Body, _) if spot.row.is_none() => self.lead.as_ref(),
            (Role::Flow, _) if has_marked => of_make(Role::Part, State::Back),
            (Role::Core, _) if spot.joint.is_some() => self.lead.as_ref(),
            // Beside a highlighted part a middle is quiet.
            (Role::Core, _) if spot.own == colors.ground => {
                let is_wide = frame_of(&spot.outline).width >= WIDE_MIDDLE;
                let is_quiet = has_marked || is_wide;
                of_make(if is_quiet { Role::Tile } else { Role::Core }, State::Usual)
            }
            (Role::Core, _) if has_marked => of_make(Role::Part, State::Usual),
            (Role::Core, _) => self.heart.as_ref().or(self.lead.as_ref()),
            // The line and the dot of the highlighted part stay the strong ones.
            (Role::Line | Role::Mark, _) if has_marked => None,
            // Only the dot at the end of a line: the square of a key shows the color of its group.
            (Role::Mark, state) if state == State::Back || !spot.name.ends_with(" dot") => None,
            (Role::Heading | Role::Ring, State::Marked) if !has_rule_for_marked => {
                of_make(spot.role, State::Usual)
            }
            (role, state) => of_make(role, state),
        }
    }

    /// Another color for the second group: its parts, its lines and names, and all their tints.
    fn color_second(&self, plan: &mut [Spot], colors: Colors, names: &Names) {
        let hues = hues(colors.style, colors.ground);
        let (Some(word), Some(&was)) = (&self.second, hues.get(1)) else {
            return;
        };
        let was = Paint::new(colors).deep(was);
        let is = names.color(word, was, was);
        let turned = |rgb: u32| {
            let share = (0..96).find(|&share| mix(was, colors.ground, share) == rgb);
            share.map_or(rgb, |share| mix(is, colors.ground, share))
        };
        // The circles of the overlaps are no groups, and their fields are mixed from all of them.
        for spot in plan.iter_mut().filter(|s| s.role != Role::Area) {
            spot.own = turned(spot.own);
            spot.fill = spot.fill.map(turned);
            spot.line = spot.line.map(|line| Line {
                rgb: turned(line.rgb),
                ..line
            });
            for p in spot.text.iter_mut().flat_map(|t| &mut t.paragraphs) {
                let is = turned(p.rgb);
                if is != p.rgb {
                    p.rgb = readable_on(is, colors.ground);
                }
            }
        }
    }

    /// The numbers in headings, if all of them read in the color the hand has for them.
    fn color_numbers(
        &self,
        out: &mut [Spot],
        on_them: &[Vec<Written>],
        names: &Names,
        ground: u32,
    ) {
        let Some(word) = &self.number else { return };
        let mut numbers = Vec::new();
        for (i, head) in out.iter().enumerate() {
            if head.role != Role::Heading || head.state == State::Back {
                continue;
            }
            let rgb = names.color(word, head.fill.unwrap_or(ground), head.own);
            for w in on_them[i]
                .iter()
                .filter(|w| out[w.of].name.ends_with(" number"))
            {
                let reads = |p: Point| contrast_ratio(rgb, seen_at(head, p, ground)) >= READS;
                numbers.push((w.of, rgb, places(w.room).into_iter().all(reads)));
            }
        }
        if numbers.iter().all(|(.., reads)| *reads) {
            for (n, rgb, _) in numbers {
                let text = out[n].text.iter_mut().flat_map(|t| &mut t.paragraphs);
                text.for_each(|p| p.rgb = rgb);
            }
        }
    }

    /// A line has one color, so the light of a straight route is a thin shape on it. What stands on the line has the
    /// color of its place.
    fn light_road(&self, out: &mut [Spot], names: &Names) -> Option<Added> {
        let rule = self.make.roles.get(&Case::Road)?;
        let mut roads = (0..out.len()).filter(|&i| out[i].role == Role::Road);
        let (at, None) = (roads.next()?, roads.next()) else {
            return None;
        };
        let (road, frame) = (&out[at], frame_of(&out[at].outline));
        let weight = road.line?.weight_pt;
        let along = Frame {
            x: frame.x - weight / 2.0,
            y: frame.y - weight / 2.0,
            width: frame.width + weight,
            height: frame.height + weight,
        };
        let outline = Outline::Rounded {
            frame: along,
            radius: weight / 2.0,
        };
        let light = lit(road, outline, rule, names, false);
        let own = road.own;
        for mark in out
            .iter_mut()
            .filter(|s| s.role == Role::Mark && s.own == own)
        {
            mark.fill = Some(seen_at(&light, middle(frame_of(&mark.outline)), own));
        }
        Some((at, light))
    }
}

/// A shape above its carrier, with a fill or a line as the rule says. The carrier shines through where it is clear.
fn lit(carrier: &Spot, outline: Outline, look: &Rule, names: &Names, is_mirrored: bool) -> Spot {
    // A step stands for its whole meter.
    let of = carrier.name.split(" step").next().unwrap_or_default();
    let mut spot = Spot {
        name: format!("{of} light"),
        row: carrier.row,
        role: Role::Mark,
        own: carrier.own,
        state: State::Usual,
        outline,
        fill: Some(carrier.own),
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    };
    let light = Light::new(look, &spot, names, &[]);
    spot.fill = light.as_ref().map(|l| l.stops[l.stops.len() - 1].rgb);
    if let Some(Light { angle, stops, .. }) = light.filter(|l| l.stops.len() > 1) {
        let angle = if is_mirrored { 180.0 - angle } else { angle };
        spot.gradient = Some(Gradient {
            angle: angle.rem_euclid(360.0),
            stops: piece(&stops, 0.0, 1.0),
        });
    }
    spot.line = look.line.as_ref().map(|Edge(word, weight_pt, clear)| Line {
        rgb: names.color(word, carrier.own, carrier.own),
        weight_pt: *weight_pt,
        is_dashed: false,
        ends: Default::default(),
        clear: clear / 100.0,
    });
    spot
}

/// The light goes from one shape of a row to the next, also around a ring. Each takes a `share` of its own piece.
fn light_along(
    out: &mut [Spot],
    row: &[usize],
    share: f64,
    rule: &Rule,
    names: &Names,
    ground: u32,
    is_lit: impl Fn(&Spot) -> bool,
) {
    let (n, last) = (row.len() as f64, row.len().max(1) - 1);
    let at: Vec<Point> = row.iter().map(|&i| center(&out[i])).collect();
    for (k, &i) in row.iter().enumerate() {
        if !is_lit(&out[i]) {
            continue;
        }
        let Some(light) = Light::new(rule, &out[i], names, &[]) else {
            return;
        };
        let (a, b) = (at[k.max(1) - 1], at[(k + 1).min(last)]);
        let angle = match a == b {
            true => light.angle,
            false => (b.1 - a.1).atan2(b.0 - a.0).to_degrees(),
        };
        let stops = piece(&light.stops, k as f64 / n, (k as f64 + share) / n);
        paint(&mut out[i], angle, stops, ground);
        out[i].fill = Some(seen_at(&out[i], at[k], ground));
    }
}

/// Beside the words of every heading that is not set back, as wide as the narrowest of them has it. One without room,
/// and there is none.
fn free_ends(plan: &[Spot], on_them: &[Vec<Written>]) -> Option<Free> {
    let mut heads = BTreeMap::new();
    let mut width = f64::MAX;
    for (i, head) in plan.iter().enumerate() {
        if head.role != Role::Heading || head.state == State::Back {
            continue;
        }
        let its: Vec<&Spot> = on_them[i].iter().map(|w| &plan[w.of]).collect();
        let name = its.iter().find(|s| s.name.ends_with(" name"))?;
        let is_left = match name.text.as_ref()?.side {
            Side::Left => false,
            Side::Right => true,
            Side::Middle => return None,
        };
        let boxes: Vec<[Point; 4]> = its.iter().filter_map(|s| word_box(s)).collect();
        let f = frame_of(&head.outline);
        let beside = |[a, _, c, _]: &[Point; 4]| {
            if is_left {
                a.0 - f.x
            } else {
                f.x + f.width - c.0
            }
        };
        let free = boxes.iter().map(beside).fold(f64::MAX, f64::min) - BEHIND_WORDS;
        width = width.min(free).min(f.width / 2.0);
        heads.insert(i, is_left);
    }
    (width >= LEAST_FREE && !heads.is_empty()).then_some(Free { width, heads })
}

/// Lays a run on the free end of a heading.
fn light_end(head: &mut Spot, rule: &Rule, free: f64, is_left: bool, names: &Names, ground: u32) {
    let (Some(fill), Some(light)) = (head.fill, Light::new(rule, head, names, &[])) else {
        return;
    };
    let mut stops = light.stops;
    let first = stops[0].rgb;
    // The words may have moved it.
    stops
        .iter_mut()
        .filter(|s| s.rgb == first)
        .for_each(|s| s.rgb = fill);
    let angle = if is_left {
        180.0 - light.angle
    } else {
        light.angle
    };
    let f = frame_of(&head.outline);
    let (sin, cos) = angle.to_radians().sin_cos();
    // From the middle to where it starts, at the edge where that is nearest to the words.
    let off = (f.width / 2.0 - free) * cos.abs() + f.height / 2.0 * sin.abs();
    let start = 0.5 + off / reach(f, angle) / 2.0;
    let stops = piece(&stops, -start / (1.0 - start), 1.0);
    paint(head, angle, stops, ground);
}

impl Sign {
    /// Over all parts of a kind that can carry it, or over none of them if one stands behind words.
    fn on(
        &self,
        plan: &[Spot],
        free: Option<Free>,
        gap: f64,
        names: &Names,
        colors: Colors,
    ) -> Vec<Added> {
        let has_marked = plan.iter().any(|s| s.state == State::Marked);
        let mut kinds: BTreeMap<Role, Vec<Added>> = BTreeMap::new();
        let mut add = |at: usize, outline: Outline, is_mirrored: bool| {
            let spot = lit(&plan[at], outline, &self.look, names, is_mirrored);
            kinds.entry(plan[at].role).or_default().push((at, spot));
        };
        for (&i, &is_left) in free.iter().flat_map(|f| &f.heads) {
            let width = free.as_ref().map_or(0.0, |f| f.width);
            let outline = self.on_heading(&plan[i], plan, width, is_left);
            if let Some(outline) = outline {
                add(i, outline, is_left);
            }
        }
        let flows = plan.iter().filter(|s| s.role == Role::Flow).count();
        for (i, spot) in plan.iter().enumerate() {
            match (spot.role, &spot.outline) {
                (Role::Flow, Outline::Path { steps, .. }) if !has_marked => {
                    if let Some(outline) = self.on_flow(steps, flows, gap) {
                        add(i, outline, false);
                    }
                }
                (Role::Core, Outline::Oval(f)) if !has_marked && self.of == Kind::Dots => {
                    // On the edge of a pale one, inside a full one.
                    let inside = if spot.own == colors.ground { 0.0 } else { 6.0 };
                    let (center, radius) = (middle(*f), f.width / 2.0 - inside);
                    let n = (radius * TAU / 11.5) as usize;
                    let at = |k: usize| {
                        let (sin, cos) = (TAU * k as f64 / n as f64).sin_cos();
                        (center.0 + radius * sin, center.1 - radius * cos)
                    };
                    add(
                        i,
                        dots(&growing((0..n).map(at), (radius * 0.045).min(2.9))),
                        false,
                    );
                }
                (Role::Road, _) if self.of == Kind::Dots => {
                    let stops: Vec<Frame> = plan
                        .iter()
                        .filter(|s| s.role == Role::Mark)
                        .map(|s| frame_of(&s.outline))
                        .collect();
                    let is_free = |(p, _): &(Point, f64)| {
                        stops
                            .iter()
                            .all(|f| distance(*p, middle(*f)) >= f.width / 2.0 + 5.0)
                    };
                    let mut row = along(&polygon(&spot.outline), 1.75, 9.5, 6.0, 90);
                    row.retain(is_free);
                    add(i, dots(&row), false);
                }
                _ => {}
            }
        }
        if self.of == Kind::Dots {
            for (at, row) in on_steps(plan, hues(colors.style, colors.ground)[0]) {
                add(at, dots(&row), false);
            }
        }
        let words: Vec<[Point; 4]> = plan.iter().filter_map(word_box).collect();
        kinds.retain(|_, added| added.iter().all(|(_, s)| is_free(s, &words, BEFORE_WORDS)));
        kinds.into_values().flatten().collect()
    }

    /// In the free end of a heading. All is drawn for a heading that points to the right, and turned over for others.
    fn on_heading(&self, head: &Spot, plan: &[Spot], free: f64, is_left: bool) -> Option<Outline> {
        let f = frame_of(&head.outline);
        let turned = |x: f64| if is_left { 2.0 * f.x + f.width - x } else { x };
        let points = polygon(&head.outline);
        let above = points
            .iter()
            .filter(|p| p.1 < f.y + 0.5)
            .map(|p| turned(p.0));
        // Where its point begins.
        let right = above.fold(f.x, f64::max);
        let (width, bottom) = (free - (f.x + f.width - right), f.y + f.height);
        let outline = match self.of {
            Kind::Dots => {
                let is_its = |s: &&Spot, end| s.row == head.row && s.name.ends_with(end);
                let beside = [" number", " name"]
                    .into_iter()
                    .find_map(|end| plan.iter().find(|s| is_its(s, end)))?;
                let y = middle(taken(beside.text.as_ref()?)).1;
                let radius = (f.height * 0.075).min(3.2);
                let step = radius * 3.6;
                let n = ((width - 12.0).min(150.0) / step) as usize;
                let last = right - 12.0 - radius;
                let row = (0..n).map(|k| (last - (n - 1 - k) as f64 * step, y));
                (n >= 3).then(|| dots(&growing(row, radius)))?
            }
            Kind::Arcs => arcs((right, bottom), (f.height * 0.86).min(width)),
            Kind::Threads => {
                let (wide, high) = (width.min(f.height * 1.35), f.height);
                let at = |x: f64, y: f64| (right - wide + wide * x, f.y + high * y);
                let line = |k: usize| {
                    let u = k as f64 / 16.0;
                    vec![
                        [at(0.6 * u, 1.0); 3],
                        [
                            at(0.34 + 0.16 * u, 0.62 - 0.05 * u),
                            at(0.62 - 0.02 * u, 0.66 - 0.36 * u),
                            at(1.0, 0.8 - 0.72 * u),
                        ],
                    ]
                };
                threads(&(0..17).map(line).collect::<Vec<_>>())
            }
        };
        let Outline::Path { steps, is_closed } = outline else {
            return None;
        };
        Some(Outline::Path {
            steps: steps
                .iter()
                .map(|step| step.map(|p| (turned(p.0), p.1)))
                .collect(),
            is_closed,
        })
    }

    /// Along a band that runs into a result: straight, one bend, straight, and back.
    fn on_flow(&self, steps: &[[Point; 3]], flows: usize, gap: f64) -> Option<Outline> {
        let &[a, b, bend, c, d, e, back, f] = steps else {
            return None;
        };
        let is_bent = |step: [Point; 3]| step[0] != step[2];
        if !is_bent(bend) || !is_bent(back) {
            return None;
        }
        let above = [a[2], b[2], bend[0], bend[1], bend[2], c[2]];
        let below = [f[2], back[2], back[1], back[0], e[2], d[2]];
        let high = below[0].1 - above[0].1;
        // Between the two edges: at `from` where it starts, at `to` where it ends.
        let between = |from: f64, to: f64| -> [Point; 6] {
            std::array::from_fn(|k| {
                let share = if k < 2 { from } else { to };
                let (p, q) = (above[k], below[k]);
                (p.0 + (q.0 - p.0) * share, p.1 + (q.1 - p.1) * share)
            })
        };
        let line = |[a, b, one, two, c, d]: [Point; 6]| {
            vec![[a; 3], line_to(b), [one, two, c], line_to(d)]
        };
        match self.of {
            Kind::Dots => {
                let steps = line(between(0.5, 0.5));
                let middle = polygon(&Outline::Path {
                    steps,
                    is_closed: false,
                });
                let radius = (high * 0.2).min(4.2);
                let most = (150 / flows).max(12);
                Some(dots(&along(&middle, radius, radius * 3.6, 10.0, most)))
            }
            Kind::Threads => {
                let n = ((high / 6.0) as usize + 2).clamp(3, 15);
                let edge = ((gap / 2.0 + 0.8) / high).min(0.3);
                let at = |k: usize| {
                    let u = k as f64 / (n - 1) as f64;
                    let place = |u: f64| edge + (1.0 - 2.0 * edge) * u;
                    let mut points = between(place(u), place(1.0 - (1.0 - u).powf(1.9)));
                    (points[0].0, points[5].0) = (points[0].0 + gap / 2.0, points[5].0 - gap / 2.0);
                    line(points)
                };
                Some(threads(&(0..n).map(at).collect::<Vec<_>>()))
            }
            Kind::Arcs => None,
        }
    }
}

/// Whether a shape lies beside all words, this far away.
fn is_free(spot: &Spot, words: &[[Point; 4]], space: f64) -> bool {
    let edge = polygon(&spot.outline);
    let is_off = |w: &[Point; 4]| is_beside(&spot.outline, w) && space_between(&edge, w) >= space;
    words.iter().all(is_off)
}

/// One dot in every filled step of a meter, larger from step to step, with the last step of the meter.
fn on_steps(plan: &[Spot], hue: u32) -> Vec<(usize, Vec<(Point, f64)>)> {
    let of_meter = |steps: Vec<usize>| {
        let edges = steps.iter().map(|&i| polygon(&plan[i].outline));
        let size = edges
            .map(|e| shape::area(&e).abs().sqrt())
            .fold(f64::MAX, f64::min);
        let is_full =
            |k: &usize| plan[steps[*k]].state != State::Empty && plan[steps[*k]].own == hue;
        let row: Vec<(Point, f64)> = (0..steps.len())
            .filter(is_full)
            .map(|k| {
                let share = (k + 1) as f64 / steps.len() as f64;
                (center(&plan[steps[k]]), grown(share, (size * 0.3).min(7.0)))
            })
            .collect();
        (size >= 14.0 && !row.is_empty()).then(|| (steps[steps.len() - 1], row))
    };
    meters(plan).into_iter().filter_map(of_meter).collect()
}

/// The steps of each meter.
fn meters(plan: &[Spot]) -> Vec<Vec<usize>> {
    let mut meters: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, spot) in plan
        .iter()
        .enumerate()
        .filter(|(_, s)| s.name.contains(" step "))
    {
        meters.entry(spot.row.unwrap_or(0)).or_default().push(i);
    }
    meters.into_values().collect()
}

/// The middle of all its points.
fn center(spot: &Spot) -> Point {
    let points = polygon(&spot.outline);
    let sum = points
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (sum.0 / points.len() as f64, sum.1 / points.len() as f64)
}

/// How large a dot is at a place from 0 to 1 of its row, where the last one has the radius `most`.
fn grown(place: f64, most: f64) -> f64 {
    most * (0.22 + 0.78 * place.powf(1.3))
}

fn growing(row: impl ExactSizeIterator<Item = Point>, most: f64) -> Vec<(Point, f64)> {
    let last = row.len().max(2) - 1;
    row.enumerate()
        .map(|(k, p)| (p, grown(k as f64 / last as f64, most)))
        .collect()
}

/// Dots along a line, growing, `pad` away from its ends.
fn along(line: &[Point], radius: f64, step: f64, pad: f64, most: usize) -> Vec<(Point, f64)> {
    let long: f64 = line.windows(2).map(|p| distance(p[0], p[1])).sum();
    let n = (((long - 2.0 * pad) / step).max(1.0) as usize + 1).min(most);
    let at = |k: usize| {
        let mut left = pad + (long - 2.0 * pad) * k as f64 / (n - 1) as f64;
        for p in line.windows(2) {
            let far = distance(p[0], p[1]);
            if left <= far {
                let t = left / far.max(1e-9);
                return (
                    p[0].0 + (p[1].0 - p[0].0) * t,
                    p[0].1 + (p[1].1 - p[0].1) * t,
                );
            }
            left -= far;
        }
        line[line.len() - 1]
    };
    growing((0..n).map(at), radius)
}

/// A row of dots as one outline: out along one half of every dot, back along the other.
fn dots(row: &[(Point, f64)]) -> Outline {
    let (mut out, mut back) = (Vec::new(), Vec::new());
    for (i, &((x, y), r)) in row.iter().enumerate() {
        let (a, b) = (row[i.max(1) - 1].0, row[(i + 1).min(row.len() - 1)].0);
        let far = distance(a, b).max(1e-9);
        let (u, v) = ((b.0 - a.0) / far * r, (b.1 - a.1) / far * r);
        let (u, v) = if row.len() == 1 { (r, 0.0) } else { (u, v) };
        let at = |f: f64, g: f64| (x + u * f - v * g, y + v * f + u * g);
        let k = ROUND;
        out.extend([
            line_to(at(-1.0, 0.0)),
            [at(-1.0, -k), at(-k, -1.0), at(0.0, -1.0)],
            [at(k, -1.0), at(1.0, -k), at(1.0, 0.0)],
        ]);
        // Turned around at the end.
        back.extend([
            [at(-k, 1.0), at(-1.0, k), at(-1.0, 0.0)],
            [at(1.0, k), at(k, 1.0), at(0.0, 1.0)],
            line_to(at(1.0, 0.0)),
        ]);
    }
    out.extend(back.into_iter().rev());
    Outline::Path {
        steps: out,
        is_closed: true,
    }
}

/// Quarter rings up and to the left of a corner, the smallest one full, as one outline.
fn arcs(corner: Point, radius: f64) -> Outline {
    let at = |x: f64, y: f64| (corner.0 - radius * x, corner.1 - radius * y);
    let to_left = |r: f64| [at(r * ROUND, r), at(r, r * ROUND), at(r, 0.0)];
    let to_top = |r: f64| [at(r, r * ROUND), at(r * ROUND, r), at(0.0, r)];
    let core = 0.3;
    let mut steps = vec![
        line_to(corner),
        line_to(at(0.0, core)),
        to_left(core),
        line_to(corner),
    ];
    for k in [1.0, 3.0, 5.0] {
        let width = (1.0 - core) / 6.0;
        let (inner, outer) = (core + width * k, core + width * (k + 1.0));
        steps.extend([
            line_to(at(0.0, inner)),
            line_to(at(0.0, outer)),
            to_left(outer),
            line_to(at(inner, 0.0)),
            to_top(inner),
            line_to(corner),
        ]);
    }
    Outline::Path {
        steps,
        is_closed: true,
    }
}

/// Lines as one thread, along each and back on itself, so that the steps between them all lie at the far end.
fn threads(lines: &[Vec<[Point; 3]>]) -> Outline {
    let mut steps = lines[0].clone();
    for line in &lines[1..] {
        steps.push(line_to(line[line.len() - 1][2]));
        let back = line.windows(2).rev().map(|pair| match pair[1] {
            [one, two, end] if one != end => [two, one, pair[0][2]],
            _ => line_to(pair[0][2]),
        });
        steps.extend(back);
        steps.extend(&line[1..]);
    }
    Outline::Path {
        steps,
        is_closed: false,
    }
}
