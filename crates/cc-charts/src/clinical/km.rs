//! Kaplan-Meier curves with the numbers at risk under them and the landmarks written large beside them.
//!
//! The sheet: the first row names the time axis and the arms, the control last. Then the time and the share
//! alive of each arm. Below a row "Number at risk", time and counts; below "Censored", the times of censored
//! patients under their arms, the first column left empty. Rows "Landmarks", "Median", "HR", "Lower 95%",
//! "Upper 95%" and "p" say what the study reported.

use super::{count, exact, level, number, p_value, word, Pen, CENTER, DASHED, FS, LEFT, RIGHT};
use crate::palette::{contrast_ratio, readable_on};
use crate::sequence::{fit_text, text_width, CompiledSequenceChart, SequenceChartKind, SequenceChartModel, SequenceData};
use cc_ooxml::persistence::RectPtBaseline;

pub(crate) const STARTER: &[&[&str]] = &[
    &["Months since randomization", "Drug X", "Control"],
    &["0", "100", "100"], &["1", "94", "92"], &["2", "88", "87"], &["3", "83", "80"],
    &["4", "79", "75"], &["5", "75", "71"], &["6", "72", "66"], &["7", "70", "60"],
    &["8", "66", "56"], &["9", "63", "51"], &["10", "61", "45"], &["11", "59", "42"],
    &["12", "56", "39"], &["13", "54", "34"], &["14", "51", "32"], &["15", "50", "29"],
    &["16", "48", "25"], &["17", "46", "24"], &["18", "45", "23"], &["19", "44", "21"],
    &["20", "42", "19"], &["21", "40", "17"], &["22", "38", "16"], &["23", "36", "16"],
    &["24", "32", "14"], &["25", "29", "14"], &["26", "27", "14"], &["27", "25", "14"],
    &["28", "24", "13"], &["29", "22", "11"], &["30", "20", "9"], &["31", "19", "8"],
    &["32", "19", "6"], &["33", "18", "6"], &["34", "18", "6"], &["35", "18", "6"],
    &["36", "15", "6"],
    &["Number at risk"],
    &["0", "312", "308"],
    &["6", "208", "197"],
    &["12", "157", "110"],
    &["18", "113", "53"],
    &["24", "55", "23"],
    &["30", "22", "6"],
    &["36", "4", "1"],
    &["Censored"],
    &["", "0.7", "1.9"],
    &["", "3.8", "6.7"],
    &["", "12.5", "12.5"],
    &["", "17.4", "16.6"],
    &["", "19.0", "18.0"],
    &["", "21.0", "20.6"],
    &["", "23.2", "23.4"],
    &["", "27.5", "28.9"],
    &["", "31.6", "32.8"],
    &["Landmarks", "12", "24"],
    &["Median", "15.0", "9.1"],
    &["HR", "0.62"],
    &["Lower 95%", "0.52"],
    &["Upper 95%", "0.75"],
    &["p", "< 0.001 (log-rank)"],
];

struct Arm {
    name: String,
    /// Time and share alive, from 0 to 1.
    points: Vec<(f64, f64)>,
    censored: Vec<f64>,
    at_risk: Vec<(f64, f64)>,
    median: String,
    /// The first time at which its share is higher than the one before.
    rise: Option<f64>,
}

impl Arm {
    /// Where its curve ends.
    fn end(&self) -> f64 {
        self.points.iter().map(|p| p.0).chain(self.censored.iter().copied()).fold(0.0, f64::max)
    }

    /// The share alive at a time, which a step function holds until its next step.
    fn at(&self, time: f64) -> f64 {
        self.points.iter().take_while(|p| p.0 <= time + 1e-9).last().map_or(1.0, |p| p.1)
    }
}

struct Study {
    arms: Vec<Arm>,
    landmarks: Vec<f64>,
    /// Hazard ratio, lower and upper end.
    ratio: [Option<f64>; 3],
    /// How sure the interval is, as in "95%".
    level: String,
    p: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Curve,
    AtRisk,
    Censored,
}

fn read(model: &SequenceChartModel, data: &SequenceData) -> Study {
    let header = data.typed.first();
    let columns: Vec<usize> = (1..header.map_or(0, Vec::len)).filter(|&c| !word(header.and_then(|h| h.get(c))).is_empty()).collect();
    let mut study = Study {
        arms: columns.iter().map(|&c| Arm { name: word(header.and_then(|h| h.get(c))), points: Vec::new(), censored: Vec::new(), at_risk: Vec::new(), median: String::new(), rise: None }).collect(),
        landmarks: Vec::new(),
        ratio: [None; 3],
        level: "95%".into(),
        p: String::new(),
    };
    let mut part = Part::Curve;
    for row in data.typed.iter().skip(1) {
        let key = word(row.first()).to_lowercase();
        let first = columns.first().and_then(|&c| row.get(c));
        if let Some(stated) = level(&key) {
            study.level = stated;
        }
        match key.as_str() {
            k if k.contains("at risk") => part = Part::AtRisk,
            k if k.starts_with("censor") => {
                part = Part::Censored;
                for (arm, &c) in study.arms.iter_mut().zip(&columns) {
                    arm.censored.extend(number(row.get(c)).filter(|t| *t >= 0.0));
                }
            }
            k if k.starts_with("landmark") => study.landmarks = (1..row.len()).filter_map(|c| number(row.get(c))).filter(|t| *t > 0.0).collect(),
            // "Median follow-up" is something else.
            k if k.starts_with("median") && !k.contains("follow") => {
                for (arm, &c) in study.arms.iter_mut().zip(&columns).filter(|(arm, _)| arm.median.is_empty()) {
                    arm.median = row.get(c).and_then(|t| exact(t)).map_or_else(|| word(row.get(c)), |v| {
                        let text = format!("{v:.1}");
                        if model.decimal_comma { text.replace('.', ",") } else { text }
                    });
                }
            }
            // The ends come first: "HR lower 95%" is one of them.
            k if k.contains("lower") => study.ratio[1] = number(first),
            k if k.contains("upper") => study.ratio[2] = number(first),
            k if k == "hr" || k.starts_with("hr ") || k.starts_with("hazard") => study.ratio[0] = number(first),
            k if k == "p" || k.starts_with("p ") || k.starts_with("p-") => study.p = p_value(model, first),
            k => {
                let time = number(row.first()).filter(|t| *t >= 0.0);
                for (arm, &c) in study.arms.iter_mut().zip(&columns) {
                    let cell = if part == Part::AtRisk { count(row.get(c)) } else { number(row.get(c)) };
                    let Some(value) = cell.filter(|v| *v >= 0.0) else { continue };
                    match (part, time) {
                        (Part::Censored, _) if k.is_empty() => arm.censored.push(value),
                        (Part::Curve, Some(time)) => arm.points.push((time, value)),
                        (Part::AtRisk, Some(time)) => arm.at_risk.push((time, value)),
                        _ => {}
                    }
                }
            }
        }
    }
    // Shares come as percents or as fractions of one.
    let as_fractions = study.arms.iter().flat_map(|a| &a.points).all(|p| p.1 <= 1.0);
    for arm in &mut study.arms {
        arm.points.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Before shares above 100 are drawn flat.
        arm.rise = arm.points.windows(2).find(|w| w[1].1 > w[0].1).map(|w| w[1].0);
        for p in &mut arm.points {
            p.1 = if as_fractions { p.1 } else { p.1 / 100.0 }.min(1.0);
        }
    }
    study
}

/// What to tell whoever types the numbers when a curve goes up again, which a share alive cannot do: one line for
/// each arm, with the first such time. The curve is still drawn as typed.
pub fn rises(model: &SequenceChartModel, data: &SequenceData) -> Vec<String> {
    if model.kind != SequenceChartKind::KaplanMeier {
        return Vec::new();
    }
    let unit = time_word(&word(data.typed.first().and_then(|row| row.first())));
    let say = |arm: &Arm| Some(format!("Survival rises: {} at {unit} {}", fit_text(&arm.name, 150.0, FS), plain(arm.rise?, model.decimal_comma)));
    read(model, data).arms.iter().filter_map(say).collect()
}

/// How far two colors are from each other.
fn apart(a: u32, b: u32) -> u32 {
    [16, 8, 0].iter().map(|shift| ((a >> shift & 0xFF) as i32 - (b >> shift & 0xFF) as i32).pow(2) as u32).sum()
}

/// The drug in the accent of the theme, the control quiet, and each arm in between in the color furthest from those.
fn colors(model: &SequenceChartModel, arms: usize) -> Vec<u32> {
    let style = model.style();
    let control = style.soft;
    let mut picked = vec![style.accent];
    while picked.len() + 1 < arms {
        // A line that can be seen on the slide comes first.
        let next = |seen: bool| {
            let free = style.series.iter().copied().filter(|c| !picked.contains(c) && *c != control);
            let fits = free.filter(|&c| !seen || contrast_ratio(c, model.ground()) >= 3.0);
            fits.max_by_key(|&c| picked.iter().chain([&control]).map(|&other| apart(c, other)).min())
        };
        let Some(color) = next(true).or_else(|| next(false)) else { break };
        picked.push(color);
    }
    if arms > 1 {
        picked.truncate(arms - 1);
        picked.push(control);
    }
    (0..arms).map(|i| model.part_colors.get(&i).copied().unwrap_or(picked[i % picked.len()])).collect()
}

/// The third arm is dashed as well, so that four can be told apart in black and white.
fn dash(arm: usize) -> Option<i32> {
    (arm == 2).then_some(DASHED)
}

fn time_word(axis: &str) -> &'static str {
    let axis = axis.to_lowercase();
    let unit = |w: &str| ["month", "week", "year", "day", "hour"].into_iter().find(|u| w.strip_suffix('s').unwrap_or(w) == *u);
    axis.split(|c: char| !c.is_alphabetic()).find_map(unit).unwrap_or("month")
}

fn plain(v: f64, decimal_comma: bool) -> String {
    let text = v.to_string();
    if decimal_comma { text.replace('.', ",") } else { text }
}

/// Large digits and the percent sign are wider than small text, in em.
const BIG_EM: f64 = 0.64;

/// The landmarks and what else the study reported, in a column at the right of the curves.
#[allow(clippy::too_many_arguments)]
fn side_column(pen: &mut Pen, study: &Study, unit: &str, colors: &[u32], left: f64, width: f64, top: f64, bottom: f64) {
    let model = pen.model;
    let (style, decimals) = (model.style(), model.decimals);
    let arms = &study.arms;
    let factor = 10f64.powi(decimals.into());
    // Differences are taken between the shares as they are shown, so that the card adds up.
    let shown = |arm: &Arm, time: f64| (time <= arm.end() + 1e-9).then(|| (arm.at(time) * 100.0 * factor + 1e-6).round() / factor);
    // A blank median keeps its place, so that no arm gets another's.
    let has_median = arms.iter().any(|a| !a.median.is_empty());
    let medians: Vec<&str> = arms.iter().filter(|_| has_median).map(|a| if a.median.is_empty() { "–" } else { &a.median }).collect();
    let ratio = match study.ratio {
        [Some(v), Some(lo), Some(hi)] => Some(format!("HR {} ({} CI {}–{})", pen.number(v, 2), study.level, pen.number(lo, 2), pen.number(hi, 2))),
        [Some(v), ..] => Some(format!("HR {}", pen.number(v, 2))),
        _ => None,
    };
    // With three or more arms a list of numbers would not say whose each one is, so every arm has its own row.
    let many = arms.len() > 2;
    let median_h = if many { 16.0 + 11.0 * arms.len() as f64 } else { 26.0 };
    let ratio_h = if many { 22.0 } else { 11.0 };
    let stats_h = if medians.is_empty() { 0.0 } else { median_h } + if ratio.is_some() { ratio_h } else { 0.0 } + if study.p.is_empty() { 0.0 } else { 11.0 };
    let card_h = |roomy: bool| if many { 24.0 + 11.0 * arms.len() as f64 } else if roomy { 86.0 } else { 48.0 };
    let roomy = study.landmarks.len() as f64 * (card_h(true) + 6.0) + stats_h <= bottom - top;
    let h = card_h(roomy);
    // Charts from before the themes have an accent that is too light for a card.
    let accent = readable_on(style.accent, style.card);

    let mut y = top;
    for (k, &time) in study.landmarks.iter().enumerate() {
        // lean: a chart too low for every landmark leaves the later ones out; scale the cards if that matters.
        if y + h + stats_h > bottom + 0.1 {
            break;
        }
        pen.rect(&format!("card_{k}"), "chart_clin_box", left, y, width, h, style.card);
        let title = format!("At {} {unit}{}", plain(time, model.decimal_comma), if time == 1.0 { "" } else { "s" });
        let inner = left + 10.0;
        let end = left + width - 10.0;
        pen.text(&format!("card_{k}_title"), "chart_clin_head", inner, y + 11.0, &title, style.soft, FS, true, LEFT);
        let percent = |pen: &Pen, arm: &Arm| shown(arm, time).map_or_else(|| "–".to_string(), |v| format!("{}%", pen.number(v, decimals)));
        let difference = |pen: &Pen, arm: &Arm| {
            let (a, c) = (shown(arm, time)?, shown(arms.last()?, time)?);
            let text = pen.number((a - c).abs(), decimals);
            let sign = if a > c { "+" } else if a < c { "−" } else { "" };
            Some(format!("{sign}{text}"))
        };
        if many {
            let against = format!("vs {}, pp", arms.last().map_or("", |a| a.name.as_str()));
            let room = width - 20.0 - text_width(&title, FS) - 8.0;
            let against = if text_width(&against, FS) <= room { against } else { "pp".into() };
            pen.text(&format!("card_{k}_against"), "chart_clin_head", end, y + 11.0, &against, style.soft, FS, false, RIGHT);
            for (i, arm) in arms.iter().enumerate() {
                let cy = y + 23.0 + 11.0 * i as f64;
                pen.line(&format!("card_{k}_key_{i}"), "chart_clin_key", (inner, cy), (inner + 9.0, cy), colors[i], 2.25, dash(i));
                let name = fit_text(&arm.name, width - 20.0 - 14.0 - 48.0, FS);
                pen.text(&format!("card_{k}_name_{i}"), "chart_clin_text", inner + 13.0, cy, &name, style.ink, FS, false, LEFT);
                let value = percent(pen, arm);
                pen.text(&format!("card_{k}_value_{i}"), "chart_clin_text", end - 22.0, cy, &value, style.ink, FS, false, RIGHT);
                if let Some(text) = difference(pen, arm).filter(|_| i + 1 < arms.len()) {
                    pen.text(&format!("card_{k}_pp_{i}"), "chart_clin_text", end, cy, &text, accent, FS, true, RIGHT);
                }
            }
        } else {
            let values: Vec<String> = arms.iter().map(|a| percent(pen, a)).collect();
            let letters: usize = values.iter().map(|v| v.chars().count()).sum();
            let (number_y, delta_y) = if roomy { (37.0, 73.0) } else { (27.0, 41.0) };
            // Large, but never wider than the card.
            let big = if roomy { 27.0 } else { 14.0 };
            let big = f64::min(big, (width - 40.0) / (letters.max(1) as f64 * BIG_EM));
            let big_width = |value: &str| value.chars().count() as f64 * big * BIG_EM;
            let mut x = inner;
            for (i, value) in values.iter().enumerate() {
                if i > 0 {
                    pen.text(&format!("card_{k}_vs"), "chart_clin_text", x, y + number_y + 2.0, "vs", style.soft, FS, false, LEFT);
                    x += text_width("vs", FS) + 5.0;
                }
                let rgb = readable_on(colors[i], style.card);
                pen.text(&format!("card_{k}_value_{i}"), "chart_total_label", x, y + number_y, value, rgb, big, true, LEFT);
                if roomy {
                    let room = if i + 1 < values.len() { big_width(value) + text_width("vs", FS) + 7.0 } else { end - x };
                    let name = fit_text(&arms[i].name, room, FS);
                    pen.text(&format!("card_{k}_name_{i}"), "chart_clin_text", x, y + 57.0, &name, rgb, FS, true, LEFT);
                }
                x += big_width(value) + 5.0;
            }
            if let Some(text) = arms.first().filter(|_| arms.len() == 2).and_then(|a| difference(pen, a)) {
                pen.text(&format!("card_{k}_pp"), "chart_clin_text", inner, y + delta_y, &format!("{text} percentage points"), accent, FS * 1.1, true, LEFT);
            }
        }
        y += h + 6.0;
    }

    let fit = width - 20.0;
    let inner = left + 10.0;
    if !medians.is_empty() && many {
        pen.text("median_head", "chart_clin_head", inner, y + 7.0, &format!("Median, {unit}s"), style.soft, FS, true, LEFT);
        let widest = medians.iter().map(|m| text_width(m, FS)).fold(0.0, f64::max);
        for (i, (arm, median)) in arms.iter().zip(&medians).enumerate() {
            let cy = y + 19.0 + 11.0 * i as f64;
            pen.line(&format!("median_key_{i}"), "chart_clin_key", (inner, cy), (inner + 9.0, cy), colors[i], 2.25, dash(i));
            let name = fit_text(&arm.name, fit - 13.0 - widest - 8.0, FS);
            pen.text(&format!("median_name_{i}"), "chart_clin_text", inner + 13.0, cy, &name, style.ink, FS, false, LEFT);
            pen.text(&format!("median_{i}"), "chart_clin_text", inner + fit, cy, median, style.ink, FS, true, RIGHT);
        }
        y += median_h;
    } else if !medians.is_empty() {
        let value = if medians.iter().all(|m| *m == medians[0]) && medians[0].starts_with("not") { medians[0].to_string() } else { medians.join(" vs ") };
        pen.text("median_head", "chart_clin_head", inner, y + 7.0, &format!("Median, {unit}s"), style.soft, FS, true, LEFT);
        let size = f64::min(FS * 1.5, fit / (value.chars().count().max(1) as f64 * 0.52)).max(FS);
        pen.text("median", "chart_total_label", inner, y + 19.0, &fit_text(&value, fit, size), style.ink, size, true, LEFT);
        y += 26.0;
    }
    if let Some(ratio) = ratio {
        pen.text("ratio", "chart_clin_text", inner, y + 6.0, &fit_text(&ratio, fit, FS), style.ink, FS, true, LEFT);
        if let (true, Some(drug), Some(control)) = (many, arms.first(), arms.last()) {
            // The sheet gives one ratio, that of the first arm against the control.
            pen.line("ratio_key", "chart_clin_key", (inner, y + 17.0), (inner + 9.0, y + 17.0), colors[0], 2.25, dash(0));
            let control = fit_text(&control.name, (fit - 13.0) * 0.55, FS);
            let drug = fit_text(&drug.name, fit - 13.0 - text_width(&control, FS) - text_width(" vs ", FS), FS);
            pen.text("ratio_arms", "chart_clin_text", inner + 13.0, y + 17.0, &format!("{drug} vs {control}"), style.soft, FS, false, LEFT);
        }
        y += ratio_h;
    }
    if !study.p.is_empty() {
        pen.text("p", "chart_clin_text", inner, y + 6.0, &fit_text(&p_line(&study.p), fit, FS), style.soft, FS, false, LEFT);
    }
}

/// "< 0.001" reads "p < 0.001", "0.04" reads "p = 0.04".
fn p_line(p: &str) -> String {
    match p.chars().next() {
        Some('p' | 'P') => p.to_string(),
        Some('<' | '>' | '=') => format!("p {p}"),
        _ => format!("p = {p}"),
    }
}

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    let mut pen = Pen::new(model);
    let (b, style, ground) = (model.bounds_pt, model.style(), model.ground());
    let study = read(model, data);
    let arms = &study.arms;
    let colors = colors(model, arms.len());
    let axis_name = Some(word(data.typed.first().and_then(|r| r.first()))).filter(|w| !w.is_empty()).unwrap_or_else(|| "Months".into());
    let unit = time_word(&axis_name);

    // Time: the ticks are where the numbers at risk were counted, so that they line up.
    let mut ticks: Vec<f64> = arms.iter().flat_map(|a| a.at_risk.iter().map(|r| r.0)).collect();
    ticks.sort_by(f64::total_cmp);
    ticks.dedup();
    let data_end = arms.iter().map(Arm::end).fold(0.0, f64::max);
    if ticks.len() < 2 {
        let step = match () {
            _ if data_end <= 18.0 => 3.0,
            _ if data_end <= 48.0 => 6.0,
            _ => (data_end / 96.0).ceil() * 12.0,
        };
        ticks = (0..=(data_end / step) as u32).map(|i| f64::from(i) * step).collect();
    }
    let end = ticks.last().copied().unwrap_or(0.0).max(data_end).max(1.0);

    let (left, right) = (b.left + 8.0, b.left + b.width - 8.0);
    let (top, bottom) = (b.top + 30.0, b.top + b.height - 2.0);
    let side = if b.width >= 300.0 { (b.width * 0.3).clamp(132.0, 228.0) } else { 0.0 };
    let counts = arms.iter().flat_map(|a| a.at_risk.iter().map(|r| pen.number(r.1, 0)));
    let widest = counts.chain(ticks.iter().map(|t| plain(*t, model.decimal_comma))).map(|t| text_width(&t, FS)).fold(0.0, f64::max);
    let has_counts = arms.iter().any(|a| !a.at_risk.is_empty());
    let name_w = if has_counts { arms.iter().map(|a| text_width(&a.name, FS)).fold(0.0, f64::max).min(b.width * 0.27) } else { 0.0 };
    let x0 = (left + 22.0).max(if has_counts { left + 12.0 + name_w + 5.0 + widest / 2.0 } else { 0.0 });
    let x1 = right - side - if side > 0.0 { 16.0 } else { 6.0 };
    let rows = if has_counts { arms.len() } else { 0 };
    let (y0, y1) = (top + 4.0, bottom - if rows > 0 { 36.0 + 10.0 * rows as f64 } else { 26.0 });
    let y1 = y1.max(y0 + 20.0);
    let x = |t: f64| x0 + (x1 - x0) * t / end;
    let y = |share: f64| y1 - (y1 - y0) * share;

    pen.line("y_axis", "chart_clin_axis", (x0, y0 - 2.0), (x0, y1), style.axis, 1.0, None);
    pen.line("x_axis", "chart_clin_axis", (x0, y1), (x1, y1), style.axis, 1.0, None);
    let step = if y1 - y0 < 60.0 { 50 } else { 25 };
    for share in (0..=100u32).step_by(step) {
        let at = y(f64::from(share) / 100.0);
        pen.line(&format!("y_tick_{share}"), "chart_clin_axis", (x0 - 3.0, at), (x0, at), style.axis, 1.0, None);
        pen.text(&format!("y_text_{share}"), "chart_clin_ytick", x0 - 5.0, at, &share.to_string(), style.soft, FS, false, RIGHT);
    }
    // Where ticks stand closer than their numbers are wide, only every second, third … is written.
    let closest = ticks.windows(2).map(|t| x(t[1]) - x(t[0])).fold(f64::INFINITY, f64::min);
    let every = ((widest + 4.0) / closest).ceil().max(1.0) as usize;
    let written: Vec<f64> = ticks.iter().copied().step_by(every).collect();
    for (i, &time) in written.iter().enumerate() {
        pen.line(&format!("x_tick_{i}"), "chart_clin_axis", (x(time), y1), (x(time), y1 + 3.0), style.axis, 1.0, None);
        pen.text(&format!("x_text_{i}"), "chart_clin_tick", x(time), y1 + 9.0, &plain(time, model.decimal_comma), style.soft, FS, false, CENTER);
    }
    pen.text("x_name", "chart_clin_head", (x0 + x1) / 2.0, y1 + 20.0, &fit_text(&axis_name, x1 - x0, FS), style.soft, FS, false, CENTER);

    for (k, &time) in study.landmarks.iter().enumerate() {
        let highest = arms.iter().filter(|a| time <= a.end() + 1e-9).map(|a| a.at(time)).fold(f64::NEG_INFINITY, f64::max);
        if time <= end && highest.is_finite() {
            pen.line(&format!("landmark_{k}"), "chart_clin_guide", (x(time), y1), (x(time), y(highest)), style.soft, 0.75, Some(DASHED));
        }
    }
    // The drug's curve lies on top of the others.
    for (i, arm) in arms.iter().enumerate().rev() {
        let mut points = vec![(x(0.0), y(1.0))];
        let mut share = 1.0;
        for &(time, next) in &arm.points {
            points.extend([(x(time), y(share)), (x(time), y(next))]);
            share = next;
        }
        points.push((x(arm.end()), y(share)));
        points.dedup();
        if points.len() < 2 {
            continue;
        }
        let weight = if i == 0 { 2.25 } else { 1.75 };
        pen.curve(&format!("curve_{i}"), "chart_clin_curve", points, colors[i], weight, dash(i)).series_idx = Some(i);
        // Ticks closer than a line is wide would only make a bar.
        let mut taken = std::collections::BTreeSet::new();
        for (k, &time) in arm.censored.iter().enumerate() {
            let (at_x, at_y) = (x(time), y(arm.at(time)));
            if time <= end && taken.insert((at_x / 1.5).round() as i64) {
                pen.line(&format!("censor_{i}_{k}"), "chart_clin_censor", (at_x, at_y - 2.6), (at_x, at_y + 2.6), colors[i], 0.75, None);
                pen.under.last_mut().expect("just pushed").series_idx = Some(i);
            }
        }
    }
    for (k, &time) in study.landmarks.iter().enumerate() {
        for (i, arm) in arms.iter().enumerate().filter(|(_, a)| time <= end && time <= a.end() + 1e-9) {
            pen.dot(&format!("dot_{k}_{i}"), "chart_clin_dot", (x(time), y(arm.at(time))), 2.6, colors[i], ground);
            pen.under.last_mut().expect("just pushed").series_idx = Some(i);
        }
    }

    if has_counts {
        pen.text("risk_head", "chart_clin_head", left, y1 + 32.0, "Number at risk", style.ink, FS, true, LEFT);
        for (i, arm) in arms.iter().enumerate() {
            let cy = y1 + 42.0 + 10.0 * i as f64;
            pen.line(&format!("key_{i}"), "chart_clin_key", (left, cy), (left + 9.0, cy), colors[i], 2.25, dash(i));
            pen.text(&format!("name_{i}"), "chart_clin_text", left + 12.0, cy, &fit_text(&arm.name, name_w, FS), style.ink, FS, false, LEFT);
            for (k, &time) in written.iter().enumerate() {
                if let Some(&(_, count)) = arm.at_risk.iter().find(|r| r.0 == time) {
                    let text = pen.number(count, 0);
                    pen.text(&format!("risk_{i}_{k}"), "chart_clin_risk", x(time), cy, &text, style.ink, FS, false, CENTER);
                }
            }
        }
    }

    if side > 0.0 {
        side_column(&mut pen, &study, unit, &colors, right - side, side, top, bottom);
    }
    pen.done(RectPtBaseline { left: x0, top: y0, width: x1 - x0, height: y1 - y0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clinical::tests::*;
    use crate::sequence::{extract_series_from_datasheet, CompiledShape};
    use crate::style::Look;

    const SMALL: &[&[&str]] = &[
        &["Months", "A", "B"],
        &["0", "100", "100"], &["6", "50", "40"], &["12", "25", "20"],
        &["Number at risk"],
        &["0", "100", "100"], &["6", "40", "30"], &["12", "10", "8"],
        &["Censored"],
        &["", "3", "9"],
    ];

    fn starter() -> SequenceChartModel {
        model(SequenceChartKind::KaplanMeier, Look::HOUSE)
    }

    fn curves(c: &CompiledSequenceChart) -> Vec<&CompiledShape> {
        let mut all = of_role(c, "chart_clin_curve");
        all.sort_by_key(|s| s.series_idx);
        all
    }

    fn tick(c: &CompiledSequenceChart, t: &str) -> f64 {
        mid_x(of_role(c, "chart_clin_tick").into_iter().find(|s| s.text.as_deref() == Some(t)).unwrap_or_else(|| panic!("no tick {t}")))
    }

    /// Four arms with the names studies give them.
    fn four_arms() -> Vec<Vec<String>> {
        let names = ["Drug X 200 mg once daily + chemotherapy", "Drug X 100 mg once daily + chemotherapy", "Drug X 50 mg once daily + chemotherapy", "Placebo + chemotherapy"];
        let mut rows = vec![std::iter::once("Months since randomization").chain(names).map(String::from).collect::<Vec<_>>()];
        let line = |first: &str, values: [String; 4]| std::iter::once(first.to_string()).chain(values).collect::<Vec<_>>();
        for m in 0..=36 {
            rows.push(line(&m.to_string(), [2, 3, 4, 5].map(|fall| (100 - (m * fall * 100 / 190)).to_string())));
        }
        rows.push(vec!["Number at risk".into()]);
        for m in (0..=36).step_by(6) {
            rows.push(line(&m.to_string(), [156, 154, 155, 153].map(|n| (n - m * 4).to_string())));
        }
        for (name, value) in [("Landmarks", ["12", "24", "", ""]), ("Median", ["14.8", "12.6", "10.4", "8.4"]), ("HR", ["0.62", "", "", ""]), ("Lower 95%", ["0.48", "", "", ""]), ("Upper 95%", ["0.81", "", "", ""]), ("p", ["< 0.001 (log-rank)", "", "", ""])] {
            rows.push(line(name, value.map(String::from)));
        }
        rows
    }

    fn drawn_owned(m: &SequenceChartModel, rows: &[Vec<String>]) -> CompiledSequenceChart {
        let owned: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
        let rows: Vec<&[&str]> = owned.iter().map(Vec::as_slice).collect();
        drawn(m, &rows)
    }

    /// SMALL with other rows in place of, or after, its own.
    fn with(change: &[&[&str]]) -> CompiledSequenceChart {
        let mut rows: Vec<&[&str]> = SMALL.to_vec();
        for new in change {
            match rows.iter().position(|r| r[0] == new[0] && !new[0].is_empty()) {
                Some(i) => rows[i] = new,
                None => rows.push(new),
            }
        }
        drawn(&starter(), &rows)
    }

    #[test]
    fn a_median_stays_with_its_arm_and_follow_up_is_not_a_median() {
        text(&with(&[&["Median", "15.0", "9.1"], &["Median follow-up", "27.3", "26.9"]]), "15.0 vs 9.1");
        text(&with(&[&["Median follow-up", "27.3", "26.9"], &["Median", "15.0", "9.1"]]), "15.0 vs 9.1");
        text(&with(&[&["Median", "", "9.1"]]), "– vs 9.1");
        text(&with(&[&["Median", "15.0 (12.1-18.3)", "NR"]]), "15.0 (12.1-18.3) vs NR");
    }

    #[test]
    fn the_unit_of_time_is_the_one_the_first_row_states() {
        for (axis, title) in [("Months since first day of treatment", "At 12 months"), ("Months since randomization (3-year follow-up)", "At 12 months"), ("Time (weeks)", "At 12 weeks"), ("Hours since dosing", "At 12 hours")] {
            let header = [axis, "A", "B"];
            let mut rows = SMALL.to_vec();
            rows[0] = &header;
            rows.push(&["Landmarks", "12"]);
            text(&drawn(&starter(), &rows), title);
        }
    }

    #[test]
    fn a_share_with_a_footnote_mark_or_an_interval_still_counts() {
        for cell in ["25*", "25 †", "25 (18-33)", "25% [18, 33]"] {
            let c = with(&[&["12", cell, "20"], &["Landmarks", "12"]]);
            text(&c, "25%");
            text(&c, "+5 percentage points");
        }
    }

    #[test]
    fn a_share_ending_in_a_half_rounds_up() {
        let c = with(&[&["12", "56.5", "39"], &["Landmarks", "12"]]);
        text(&c, "57%");
        text(&c, "+18 percentage points");
    }

    #[test]
    fn decimals_typed_with_a_comma_after_a_zero_stay_decimals() {
        let c = with(&[&["HR", "0,625"], &["Lower 95%", "0,500"], &["Upper 95%", "0,750"], &["p", "0,001"]]);
        text(&c, "HR 0.63 (95% CI 0.50–0.75)");
        text(&c, "p = 0.001");
    }

    #[test]
    fn the_interval_is_named_at_the_level_the_sheet_states() {
        text(&with(&[&["HR", "0.62"], &["Lower 99%", "0.48"], &["Upper 99%", "0.80"]]), "HR 0.62 (99% CI 0.48–0.80)");
        text(&with(&[&["HR", "0.62"], &["Lower", "0.48"], &["Upper", "0.80"]]), "HR 0.62 (95% CI 0.48–0.80)");
    }

    #[test]
    fn censoring_times_on_the_heading_row_count_too() {
        let c = with(&[&["Censored", "4", "8"]]);
        assert_eq!(of_role(&c, "chart_clin_censor").len(), 4);
    }

    #[test]
    fn thousands_at_risk_typed_with_a_point_stay_thousands() {
        let rows: &[&[&str]] = &[&["Months", "A", "B"], &["0", "100", "100"], &["12", "25", "20"], &["Number at risk"], &["0", "1.234", "900"]];
        text(&drawn(&starter(), rows), "1,234");
    }

    #[test]
    fn an_end_of_the_interval_is_not_taken_for_the_ratio() {
        text(&with(&[&["HR", "0.62"], &["HR lower 95%", "0.52"], &["HR upper 95%", "0.75"]]), "HR 0.62 (95% CI 0.52–0.75)");
    }

    #[test]
    fn a_curve_steps_down_from_everybody_alive() {
        let c = drawn(&starter(), SMALL);
        let plot = c.plot_rect_pt;
        assert_eq!(curves(&c).len(), 2);
        for curve in curves(&c) {
            let points = &curve.points;
            assert!((points[0].0 - plot.left).abs() < 0.1 && (points[0].1 - plot.top).abs() < 0.1, "starts at 100%");
            for pair in points.windows(2) {
                let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                assert!((x0 - x1).abs() < 0.01 || (y0 - y1).abs() < 0.01, "only steps");
                assert!(x1 >= x0 - 0.01 && y1 >= y0 - 0.01, "never back, never up");
            }
        }
        // A ends at 25%.
        assert!((curves(&c)[0].points.last().unwrap().1 - (plot.top + 0.75 * plot.height)).abs() < 0.1);
    }

    #[test]
    fn a_censored_patient_is_a_tick_on_the_curve() {
        let c = drawn(&starter(), SMALL);
        let plot = c.plot_rect_pt;
        let mut marks = of_role(&c, "chart_clin_censor");
        marks.sort_by_key(|s| s.series_idx);
        assert_eq!(marks.len(), 2);
        let at = |s: &CompiledShape| (mid_x(s), s.bounds_pt.top + s.bounds_pt.height / 2.0);
        // Month 3 of A is still at 100%; month 9 of B is at the 40% of month 6.
        let (x, y) = at(marks[0]);
        assert!((x - (tick(&c, "0") + tick(&c, "6")) / 2.0).abs() < 0.1 && (y - plot.top).abs() < 0.1);
        let (x, y) = at(marks[1]);
        assert!((x - (tick(&c, "6") + tick(&c, "12")) / 2.0).abs() < 0.1 && (y - (plot.top + 0.6 * plot.height)).abs() < 0.1);
    }

    #[test]
    fn the_landmarks_show_each_arm_and_the_difference_in_percentage_points() {
        let c = drawn(&starter(), STARTER);
        for t in ["At 12 months", "56%", "39%", "+17 percentage points", "At 24 months", "32%", "14%", "+18 percentage points"] {
            text(&c, t);
        }
        assert_eq!(of_role(&c, "chart_clin_dot").len(), 4);
    }

    #[test]
    fn the_statistics_are_the_ones_in_the_sheet() {
        let c = drawn(&starter(), STARTER);
        for t in ["Median, months", "15.0 vs 9.1", "HR 0.62 (95% CI 0.52–0.75)", "p < 0.001 (log-rank)"] {
            text(&c, t);
        }
        let c = drawn(&starter(), SMALL);
        assert!(!texts(&c).iter().any(|t| t.starts_with("HR ") || t.starts_with("Median") || t.starts_with("p ") || t.starts_with("At ")));
        let mut m = starter();
        m.decimal_comma = true;
        for t in ["HR 0,62 (95% CI 0,52–0,75)", "p < 0,001 (log-rank)"] {
            text(&drawn(&m, STARTER), t);
        }
        for (typed, shown) in [("< 0,001 (vs. placebo)", "p < 0,001 (vs. placebo)"), ("<.05", "p <,05")] {
            let cell: &[&str] = &["p", typed];
            text(&drawn(&m, &[STARTER, &[cell]].concat()), shown);
        }
    }

    #[test]
    fn the_numbers_at_risk_stand_under_their_time_ticks() {
        let c = drawn(&starter(), STARTER);
        let numbers = of_role(&c, "chart_clin_risk");
        assert_eq!(numbers.len(), 14);
        for (month, n) in [("0", "312"), ("12", "157"), ("36", "4")] {
            assert!((mid_x(text(&c, n)) - tick(&c, month)).abs() < 0.1, "{n} under {month}");
        }
        text(&c, "Number at risk");
        text(&c, "Months since randomization");
    }

    #[test]
    fn crowded_time_points_are_thinned_so_nothing_collides() {
        let mut rows = vec![vec!["Months".to_string(), "A".into(), "B".into()]];
        rows.extend((0..=36).map(|m| vec![m.to_string(), (100 - m).to_string(), (100 - 2 * m).to_string()]));
        rows.push(vec!["Number at risk".into()]);
        rows.extend((0..=36).map(|m| vec![m.to_string(), "3120".into(), "3080".into()]));
        let c = drawn_owned(&starter(), &rows);
        assert!(faults(&c, SLIDE).is_empty(), "{}", faults(&c, SLIDE).join("\n"));
        let ticks = of_role(&c, "chart_clin_tick").len();
        assert!((4..30).contains(&ticks), "{ticks} ticks");
        assert_eq!(of_role(&c, "chart_clin_risk").len(), 2 * ticks);
    }

    #[test]
    fn four_arms_with_long_names_fit_and_can_be_told_apart() {
        for look in Look::ALL {
            let c = drawn_owned(&model(SequenceChartKind::KaplanMeier, look), &four_arms());
            assert!(faults(&c, SLIDE).is_empty(), "{look:?}: {}", faults(&c, SLIDE).join("\n"));
            let colors: Vec<u32> = curves(&c).iter().map(|s| s.line_rgb.unwrap()).collect();
            for (i, a) in colors.iter().enumerate() {
                assert!(colors[i + 1..].iter().all(|b| super::apart(*a, *b) > 40 * 40), "{look:?}: {a:06X} looks like another arm in {colors:06X?}");
            }
            assert_eq!(of_role(&c, "chart_clin_risk").len(), 4 * 7);
            text(&c, "At 24 months");
            text(&c, "10.4");
        }
    }

    #[test]
    fn with_three_or_four_arms_every_median_and_the_ratio_say_whose_they_are() {
        // The frame the app inserts it in, and the whole slide of the other tests.
        for (bounds, arms) in [(RectPtBaseline { left: 36.0, top: 134.0, width: 888.0, height: 360.0 }, 4), (SLIDE, 4), (SLIDE, 3)] {
            let mut rows = four_arms();
            if arms == 3 {
                rows.iter_mut().filter(|r| r.len() > 3).for_each(|r| drop(r.remove(3)));
            }
            let mut m = starter();
            m.bounds_pt = bounds;
            let c = drawn_owned(&m, &rows);
            assert!(faults(&c, bounds).is_empty(), "{arms} arms: {}", faults(&c, bounds).join("\n"));
            text(&c, "At 12 months");
            text(&c, "At 24 months");
            assert!(texts(&c).iter().all(|t| !t.contains("14.8 vs")), "{:?}", texts(&c));

            let medians: &[(&str, &str)] = &[("Drug X 200", "14.8"), ("Drug X 100", "12.6"), ("Drug X 50", "10.4"), ("Placebo", "8.4")];
            for (name, median) in medians.iter().filter(|(name, _)| arms == 4 || *name != "Drug X 50") {
                let row = text(&c, median).bounds_pt.top;
                let beside = |s: &CompiledShape| (s.bounds_pt.top - row).abs() < 0.5 && s.text.as_deref().is_some_and(|t| t.starts_with(name));
                assert!(shapes(&c).any(beside), "{median} does not stand beside {name}");
            }
            let ratio = text(&c, "HR 0.62 (95% CI 0.48–0.81)").bounds_pt;
            let who = |s: &CompiledShape| {
                let below = s.bounds_pt.top - ratio.top;
                below > 0.0 && below < 20.0 && s.text.as_deref().is_some_and(|t| t.starts_with("Drug X 200") && t.contains(" vs Placebo"))
            };
            assert!(shapes(&c).any(who), "the ratio does not say which arms it compares: {:?}", texts(&c));
        }
    }

    #[test]
    fn a_time_the_curve_does_not_reach_is_not_filled_in() {
        let rows: &[&[&str]] = &[&["Months", "A", "B"], &["0", "100", "100"], &["12", "60", "40"], &["Landmarks", "12", "24"]];
        let c = drawn(&starter(), rows);
        text(&c, "60%");
        assert_eq!(texts(&c).iter().filter(|t| **t == "–").count(), 2);
    }

    #[test]
    fn shares_written_as_fractions_are_read_as_such() {
        let rows: &[&[&str]] = &[&["Months", "A", "B"], &["0", "1", "1"], &["12", "0.6", "0.4"], &["Landmarks", "12"]];
        let c = drawn(&starter(), rows);
        for t in ["60%", "40%", "+20 percentage points"] {
            text(&c, t);
        }
    }

    #[test]
    fn a_color_picked_for_an_arm_is_kept() {
        let mut m = starter();
        m.set_part_color(1, 0x123456);
        assert_eq!(curves(&drawn(&m, STARTER))[1].line_rgb, Some(0x123456));
    }

    fn rises_of(rows: &[&[&str]]) -> Vec<String> {
        rises(&starter(), &extract_series_from_datasheet(&sheet(rows)))
    }

    #[test]
    fn a_curve_that_goes_up_again_is_named_with_its_arm_and_its_time() {
        let rows: &[&[&str]] = &[&["Months", "Drug X", "Control"], &["0", "100", "100"], &["3", "80", "50"], &["6", "70", "60"]];
        assert_eq!(rises_of(rows), ["Survival rises: Control at month 6"]);
        // Past 100 the curve is drawn flat, and the number is still one that cannot be.
        assert_eq!(rises_of(&[&["Months", "A"], &["0", "100"], &["3", "105"]]), ["Survival rises: A at month 3"]);
    }

    #[test]
    fn each_arm_that_goes_up_is_named_once() {
        let rows: &[&[&str]] = &[&["Years", "Drug X", "Control"], &["0", "100", "100"], &["1", "80", "50"], &["2", "90", "40"], &["3", "95", "45"]];
        assert_eq!(rises_of(rows), ["Survival rises: Drug X at year 2", "Survival rises: Control at year 3"]);
    }

    #[test]
    fn equal_values_and_a_new_chart_are_no_rise() {
        assert!(rises_of(&[&["Months", "A"], &["0", "100"], &["3", "80"], &["6", "80"]]).is_empty());
        assert!(rises_of(STARTER).is_empty());
    }

    #[test]
    fn an_empty_cell_is_passed_over() {
        assert!(rises_of(&[&["Months", "A"], &["0", "100"], &["3", ""], &["6", "80"]]).is_empty());
        assert_eq!(rises_of(&[&["Months", "A"], &["0", "50"], &["3", ""], &["6", "60"]]), ["Survival rises: A at month 6"]);
    }

    #[test]
    fn a_deck_with_a_decimal_comma_is_read_and_answered_in_it() {
        let mut m = starter();
        m.decimal_comma = true;
        let rises_of = |rows: &[&[&str]]| rises(&m, &extract_series_from_datasheet(&sheet(rows)));
        assert!(rises_of(&[&["Months", "A"], &["0", "1"], &["0,5", "0,9"], &["1,5", "0,625"]]).is_empty());
        assert_eq!(rises_of(&[&["Months", "A"], &["0", "1"], &["0,5", "0,625"], &["1,5", "0,9"]]), ["Survival rises: A at month 1,5"]);
    }

    #[test]
    fn a_long_name_is_cut_and_other_charts_have_no_such_warning() {
        let long = "Drug X 200 mg once daily in combination with platinum chemotherapy";
        let rows: &[&[&str]] = &[&["Months", long], &["0", "50"], &["6", "60"]];
        let said = rises_of(rows).remove(0);
        assert!(said.starts_with("Survival rises: Drug X 200 mg") && said.ends_with("… at month 6"), "{said}");
        assert!(rises(&model(SequenceChartKind::Line, Look::HOUSE), &extract_series_from_datasheet(&sheet(rows))).is_empty());
    }
}
