//! Forest plot: a table of subgroups with their results drawn in the middle of it.
//!
//! The sheet: factor, subgroup, events and patients of the drug, the same of the control, ratio, lower and upper
//! end of its 95% interval, p for interaction. The first row without a factor is the overall result.

use super::{count, level, number, p_value, word, Pen, CENTER, DOTTED, FS, LEFT, RIGHT};
use crate::palette::readable_on;
use crate::sequence::{fit_text, text_width, two_lines, ChartOption, CompiledSequenceChart, SequenceChartModel, SequenceData};
use crate::style::mix;
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ForestSettings {
    /// The axis is logarithmic unless this is set.
    pub linear: bool,
    /// A ratio above 1 favors the drug, as with a response rate.
    pub higher_is_better: bool,
}

pub(crate) const STARTER: &[&[&str]] = &[
    &["Factor", "Subgroup", "Drug X", "Patients", "Control", "Patients", "HR", "Lower", "Upper", "p interaction"],
    &["", "All patients", "166", "312", "212", "308", "0.68", "0.55", "0.83"],
    &["Age", "Under 65", "96", "188", "124", "181", "0.64", "0.49", "0.84", "0.48"],
    &["", "65 and over", "70", "124", "88", "127", "0.74", "0.54", "1.01"],
    &["Sex", "Female", "68", "134", "86", "128", "0.66", "0.48", "0.91", "0.79"],
    &["", "Male", "98", "178", "126", "180", "0.70", "0.54", "0.91"],
    &["Biomarker", "Positive", "55", "121", "82", "118", "0.52", "0.37", "0.73", "0.04"],
    &["", "Negative", "111", "191", "130", "190", "0.80", "0.62", "1.03"],
    &["Prior therapies", "1", "104", "203", "134", "199", "0.65", "0.50", "0.84", "0.52"],
    &["", "2 or more", "62", "109", "78", "109", "0.76", "0.54", "1.06"],
];

pub(crate) fn options(model: &SequenceChartModel) -> Vec<ChartOption> {
    let set = &model.forest;
    let option = |id, tip, choices: [&'static str; 2], on: bool| ChartOption { id, tip, choices: choices.to_vec(), selected: on as usize };
    vec![
        option("forest_axis", "Axis", ["Log axis", "Linear axis"], set.linear),
        option("forest_better", "Which side favors the drug", ["Below 1 favors the drug", "Above 1 favors the drug"], set.higher_is_better),
    ]
}

/// `choice` is one of [`options`].
pub(crate) fn set_option(model: &mut SequenceChartModel, id: &str, choice: usize) {
    match id {
        "forest_axis" => model.forest.linear = choice == 1,
        "forest_better" => model.forest.higher_is_better = choice == 1,
        _ => {}
    }
}

struct Row {
    /// The row of the sheet, which names the shapes.
    at: usize,
    name: String,
    /// Events and patients of the drug and of the control.
    counts: [[Option<f64>; 2]; 2],
    /// Ratio, lower and upper end, when all three can be drawn.
    result: Option<[f64; 3]>,
    /// The same three cells, to say what is there when they cannot.
    said: [String; 3],
}

struct Group {
    factor: String,
    p: String,
    rows: Vec<Row>,
}

/// The overall row, if there is one, and the subgroups by factor.
fn read(model: &SequenceChartModel, data: &SequenceData) -> (Option<Row>, Vec<Group>) {
    let (mut overall, mut groups): (Option<Row>, Vec<Group>) = (None, Vec::new());
    for (at, cells) in data.typed.iter().enumerate().skip(1) {
        let (factor, name) = (word(cells.first()), word(cells.get(1)));
        let counts = [[count(cells.get(2)), count(cells.get(3))], [count(cells.get(4)), count(cells.get(5))]];
        // A row without a ratio or with ends in the wrong order draws nothing rather than something wrong.
        let result = match [number(cells.get(6)), number(cells.get(7)), number(cells.get(8))] {
            [Some(ratio), Some(lower), Some(upper)] if ratio > 0.0 && lower >= 0.0 && lower <= ratio && ratio <= upper => Some([ratio, lower, upper]),
            _ => None,
        };
        let said = [6, 7, 8].map(|c| word(cells.get(c)));
        let has_numbers = (2..9).any(|c| !word(cells.get(c)).is_empty());
        if factor.is_empty() && name.is_empty() && !has_numbers {
            continue;
        }
        let p = p_value(model, cells.get(9));
        if !factor.is_empty() {
            groups.push(Group { factor, p: String::new(), rows: Vec::new() });
            // A factor may stand on its own row, above its subgroups.
            if name.is_empty() && !has_numbers {
                groups.last_mut().expect("just pushed").p = p;
                continue;
            }
        } else if overall.is_none() && groups.is_empty() {
            overall = Some(Row { at, name, counts, result, said });
            continue;
        } else if groups.is_empty() {
            groups.push(Group { factor: String::new(), p: String::new(), rows: Vec::new() });
        }
        let group = groups.last_mut().expect("there is one");
        if group.p.is_empty() {
            group.p = p;
        }
        group.rows.push(Row { at, name, counts, result, said });
    }
    (overall, groups)
}

/// Where a ratio stands.
struct Axis {
    lo: f64,
    hi: f64,
    is_log: bool,
    x0: f64,
    x1: f64,
}

impl Axis {
    /// Wide enough for every ratio; an interval that goes further ends in an arrow.
    fn over(results: &[[f64; 3]], is_log: bool) -> (f64, f64) {
        let min = |i: usize| results.iter().map(|r| r[i]).fold(f64::INFINITY, f64::min);
        let max = |i: usize| results.iter().map(|r| r[i]).fold(f64::NEG_INFINITY, f64::max);
        let (lowest, highest, lower, upper) = (min(0), max(0), min(1), max(2));
        let hi = match () {
            _ if highest > 4.0 && is_log => highest.log2().ceil().exp2(),
            _ if highest > 4.0 => highest.ceil(),
            _ if upper > 2.0 => 4.0,
            _ => 2.0,
        };
        let lo = match () {
            _ if !is_log => 0.0,
            _ if lowest < 0.25 => lowest.log2().floor().exp2(),
            _ if lower < 0.5 => 0.25,
            _ => 0.5,
        };
        (lo, hi)
    }

    fn x(&self, v: f64) -> f64 {
        let v = v.clamp(self.lo, self.hi);
        let share = if self.is_log { (v / self.lo).ln() / (self.hi / self.lo).ln() } else { (v - self.lo) / (self.hi - self.lo) };
        self.x0 + share * (self.x1 - self.x0)
    }

    fn ticks(&self) -> Vec<f64> {
        if self.is_log {
            return std::iter::successors(Some(self.lo), |v| Some(v * 2.0)).take_while(|v| *v <= self.hi * 1.001).take(40).collect();
        }
        let step = match () {
            _ if self.hi <= 2.0 => 0.5,
            _ if self.hi <= 8.0 => 1.0,
            _ => (self.hi / 6.0).ceil(),
        };
        (0..=(self.hi / step) as u32).map(|i| f64::from(i) * step).collect()
    }
}

/// How wide the columns of the table are.
struct Columns {
    factor: f64,
    name: f64,
    counts: [f64; 2],
    ratio: f64,
    p: f64,
    plot: f64,
}

/// The least room for the drawing; columns go before it gets narrower.
const MIN_PLOT: f64 = 100.0;
const GROUP_HEADER: &str = "Events / patients";
const P_HEADER: &str = "p (interaction)";

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    let mut pen = Pen::new(model);
    let (b, style, ground) = (model.bounds_pt, model.style(), model.ground());
    let (overall, groups) = read(model, data);
    let rows = || overall.iter().chain(groups.iter().flat_map(|g| &g.rows));
    let heading = |c: usize, or: &str| Some(word(data.typed.first().and_then(|r| r.get(c)))).filter(|w| !w.is_empty()).unwrap_or_else(|| or.into());
    let arms = [heading(2, "Drug"), heading(4, "Control")];
    let mut ratio_header = heading(6, "HR");
    if !ratio_header.contains('%') && !ratio_header.contains("CI") {
        let (lower, upper) = (heading(7, ""), heading(8, ""));
        ratio_header = format!("{ratio_header} ({} CI)", level(&lower).or_else(|| level(&upper)).unwrap_or_else(|| "95%".into()));
    }
    let decimals = model.decimals;

    // What cannot be drawn is still said as the sheet has it, so that no ratio gets lost.
    let ratio_line = |r: &Row| {
        let [ratio, lower, upper] = [0, 1, 2].map(|i| number(Some(&r.said[i])).map(|v| pen.number(v, decimals)).unwrap_or_else(|| r.said[i].clone()));
        let or_ne = |t: String| if t.is_empty() { "NE".to_string() } else { t };
        match (r.said[1].is_empty(), r.said[2].is_empty()) {
            (true, true) => or_ne(r.said[0].clone()),
            _ => format!("{} ({}–{})", or_ne(ratio), or_ne(lower), or_ne(upper)),
        }
    };
    let ratio_text: Vec<(usize, String)> = rows().map(|r| (r.at, ratio_line(r))).collect();
    let ratio_of = |at: usize| ratio_text.iter().find(|t| t.0 == at).map_or("", |t| t.1.as_str());
    let count_text = |r: &Row, arm: usize| {
        let [events, patients] = r.counts[arm].map(|v| v.map(|v| pen.number(v, 0)));
        match (events, patients) {
            (Some(events), Some(patients)) => format!("{events}/{patients}"),
            (events, patients) => events.or(patients).unwrap_or_default(),
        }
    };
    let counts: Vec<(usize, [String; 2])> = rows().map(|r| (r.at, [count_text(r, 0), count_text(r, 1)])).collect();
    let counts_of = |at: usize, arm: usize| counts.iter().find(|t| t.0 == at).map_or("", |t| t.1[arm].as_str());
    let has = |i: usize| rows().any(|r| r.counts.iter().any(|arm| arm[i].is_some()));
    let count_header = match (has(0), has(1)) {
        (true, true) => GROUP_HEADER,
        (true, false) => "Events",
        _ => "Patients",
    };

    // Widths: what the texts need, then columns are given up until the drawing has its room.
    let wide = |texts: &mut dyn Iterator<Item = &str>| texts.map(|t| text_width(t, FS)).fold(0.0, f64::max);
    let mut col = Columns {
        factor: wide(&mut groups.iter().map(|g| g.factor.as_str())).min(70.0),
        name: wide(&mut groups.iter().flat_map(|g| &g.rows).map(|r| r.name.as_str())).min(130.0),
        counts: [0, 1].map(|arm| {
            let cells = wide(&mut counts.iter().map(|c| c.1[arm].as_str()));
            if cells > 0.0 { cells.max(text_width(&arms[arm], FS).min(60.0)) + 8.0 } else { 0.0 }
        }),
        ratio: wide(&mut ratio_text.iter().map(|t| t.1.as_str()).chain([ratio_header.as_str()])) + 8.0,
        p: match wide(&mut groups.iter().map(|g| g.p.as_str())) {
            cells if cells > 0.0 => cells.max(text_width(P_HEADER, FS)) + 8.0,
            _ => 0.0,
        },
        plot: 0.0,
    };
    let (left, right) = (b.left + 8.0, b.left + b.width - 8.0);
    let room = |c: &Columns| right - left - c.factor - c.name - c.counts[0] - c.counts[1] - c.ratio - c.p - 6.0 - 8.0 - 10.0 - 8.0;
    if room(&col) < MIN_PLOT {
        col.counts = [0.0; 2];
    }
    if room(&col) < MIN_PLOT {
        col.p = 0.0;
    }
    if room(&col) < MIN_PLOT {
        (col.factor, col.name) = (col.factor.min(45.0), col.name.min(70.0));
    }
    col.plot = room(&col).max(40.0);
    // Room the drawing does not need goes to long subgroup names.
    let whole = wide(&mut groups.iter().flat_map(|g| &g.rows).map(|r| r.name.as_str()));
    let spare = (col.plot - 150.0).min(whole - col.name).max(0.0);
    (col.name, col.plot) = (col.name + spare, col.plot - spare);

    let name_x = left + col.factor + if col.factor > 0.0 { 6.0 } else { 0.0 };
    let count_right = [name_x + col.name + 8.0 + col.counts[0], name_x + col.name + 8.0 + col.counts[0] + col.counts[1]];
    let p_right = right;
    let ratio_right = right - col.p;
    let plot_right = ratio_right - col.ratio - 8.0;
    let plot_left = plot_right - col.plot;

    // Heights: a header of two lines, the rows, the axis.
    let top = b.top + 30.0;
    let rows_top = top + 27.0;
    let count = overall.is_some() as usize + groups.iter().map(|g| g.rows.len()).sum::<usize>();
    let gap = if count < 18 { 5.0 } else { 2.0 };
    let gaps = gap * groups.len() as f64;
    let rh = ((b.top + b.height - 2.0 - 17.0 - rows_top - gaps) / count.max(1) as f64).clamp(1.0, 20.0);
    // Only a crowd of rows makes the text smaller, and never below two thirds.
    let fs = if rh >= FS * 1.1 { FS } else { (rh / 1.1).max(FS * 0.7) };
    let end = rows_top + rh * count as f64 + gaps;

    let results: Vec<[f64; 3]> = rows().filter_map(|r| r.result).collect();
    let is_log = !model.forest.linear;
    let (lo, hi) = if results.is_empty() { (if is_log { 0.5 } else { 0.0 }, 2.0) } else { Axis::over(&results, is_log) };
    let axis = Axis { lo, hi, is_log, x0: plot_left, x1: plot_right };
    let one = axis.x(1.0);

    // The two sides of no effect: the drug's in the color of the theme.
    let drug_left = !model.forest.higher_is_better;
    let tints = [mix(ground, style.accent, 8), mix(ground, style.ink, 4)];
    let side_tint = |is_left: bool| tints[usize::from(is_left != drug_left)];
    let zone_top = top + 4.0;
    pen.rect("zone_l", "chart_clin_zone", axis.x0, zone_top, one - axis.x0, end - zone_top, side_tint(true));
    pen.rect("zone_r", "chart_clin_zone", one, zone_top, axis.x1 - one, end - zone_top, side_tint(false));
    let summary = overall.as_ref().and_then(|r| r.result);
    if let Some([ratio, lower, upper]) = summary {
        pen.rect("band", "chart_clin_zone", axis.x(lower), rows_top, axis.x(upper) - axis.x(lower), end - rows_top, mix(ground, style.accent, 18));
        pen.line("overall_line", "chart_clin_guide", (axis.x(ratio), rows_top), (axis.x(ratio), end), style.accent, 1.0, Some(DOTTED));
    }
    pen.line("unity", "chart_clin_axis", (one, zone_top), (one, end + 3.0), style.ink, 1.0, None);
    pen.line("axis", "chart_clin_axis", (axis.x0, end + 3.0), (axis.x1, end + 3.0), style.axis, 1.0, None);
    let mut free_from = f64::NEG_INFINITY;
    for (i, v) in axis.ticks().into_iter().enumerate() {
        let (x, text) = (axis.x(v), v.to_string());
        let text = if model.decimal_comma { text.replace('.', ",") } else { text };
        let half = text_width(&text, FS) / 2.0;
        pen.line(&format!("tick_{i}"), "chart_clin_axis", (x, end + 3.0), (x, end + 6.0), style.axis, 1.0, None);
        if x - half > free_from {
            pen.text(&format!("tick_text_{i}"), "chart_clin_tick", x, end + 11.0, &text, style.soft, FS, false, CENTER);
            free_from = x + half + 3.0;
        }
    }

    for (name, is_left, x, align, width) in [("favors_l", true, one - 5.0, RIGHT, one - axis.x0 - 7.0), ("favors_r", false, one + 5.0, LEFT, axis.x1 - one - 7.0)] {
        let arm = &arms[usize::from(is_left != drug_left)];
        let [long, short] = if is_left { [format!("←  Favors {arm}"), format!("← {arm}")] } else { [format!("Favors {arm}  →"), format!("{arm} →")] };
        let text = if text_width(&long, FS) <= width { long } else { fit_text(&short, width, FS) };
        let rgb = readable_on(if is_left == drug_left { style.accent } else { style.soft }, side_tint(is_left));
        pen.text(name, "chart_clin_favors", x, zone_top + 9.0, &text, rgb, FS, true, align);
    }

    // The headers of the table.
    let head_y = top + 19.0;
    let shown = [col.counts[0] > 0.0, col.counts[1] > 0.0];
    if shown[0] || shown[1] {
        let from = name_x + col.name + 8.0;
        let to = count_right[1];
        pen.text("head_counts", "chart_clin_head", (from + to) / 2.0, top + 5.0, &fit_text(count_header, to - from, FS), style.soft, FS, true, CENTER);
        pen.line("head_rule", "chart_clin_guide", (from + 4.0, top + 11.5), (to, top + 11.5), style.axis, 0.75, None);
    }
    for arm in [0, 1] {
        if shown[arm] {
            let text = fit_text(&arms[arm], col.counts[arm] - 4.0, FS);
            pen.text(&format!("head_arm_{arm}"), "chart_clin_head", count_right[arm], head_y, &text, style.soft, FS, true, RIGHT);
        }
    }
    pen.text("head_ratio", "chart_clin_head", ratio_right, head_y, &ratio_header, style.soft, FS, true, RIGHT);
    if col.p > 0.0 {
        pen.text("head_p", "chart_clin_head", p_right, head_y, P_HEADER, style.soft, FS, true, RIGHT);
    }

    let biggest = rows().map(|r| r.counts[0][1].unwrap_or(0.0) + r.counts[1][1].unwrap_or(0.0)).fold(0.0, f64::max);
    let mut y = rows_top;
    let line_of_row = |pen: &mut Pen, row: &Row, y: f64, is_overall: bool| {
        let cy = y + rh / 2.0;
        let at = row.at;
        for arm in [0, 1] {
            let text = counts_of(at, arm);
            if shown[arm] && !text.is_empty() {
                let rgb = if is_overall { style.ink } else { style.soft };
                pen.text(&format!("r{at}_n{arm}"), "chart_clin_text", count_right[arm], cy, text, rgb, fs, is_overall, RIGHT);
            }
        }
        pen.text(&format!("r{at}_ratio"), "chart_clin_text", ratio_right, cy, ratio_of(at), style.ink, fs, is_overall, RIGHT);
        let Some([ratio, lower, upper]) = row.result else { return };
        for (side, is_cut, tip, back) in [("lo", lower < axis.lo, axis.x0, 5.0), ("hi", upper > axis.hi, axis.x1, -5.0)] {
            if is_cut {
                pen.area(&format!("r{at}_arrow_{side}"), "chart_clin_arrow", vec![(tip, cy), (tip + back, cy - 3.0), (tip + back, cy + 3.0)], style.ink);
            }
        }
        if is_overall {
            let half = (rh * 0.36).min(5.6);
            let points = vec![(axis.x(lower), cy), (axis.x(ratio), cy - half), (axis.x(upper), cy), (axis.x(ratio), cy + half)];
            pen.area(&format!("r{at}_diamond"), "chart_clin_overall", points, style.accent);
        } else {
            pen.line(&format!("r{at}_interval"), "chart_clin_interval", (axis.x(lower), cy), (axis.x(upper), cy), style.ink, 1.25, None);
            let patients = row.counts[0][1].unwrap_or(0.0) + row.counts[1][1].unwrap_or(0.0);
            let by_size = if patients > 0.0 { (12.0 * (patients / biggest).sqrt()).max(3.6) } else { 6.0 };
            let side = by_size.min(rh * 0.7);
            let x = axis.x(ratio).clamp(axis.x0 + side / 2.0, axis.x1 - side / 2.0);
            pen.rect(&format!("r{at}_mark"), "chart_clin_mark", x - side / 2.0, cy - side / 2.0, side, side, style.ink);
        }
    };

    if let Some(row) = &overall {
        let text = fit_text(&row.name, name_x + col.name - left, fs);
        pen.text(&format!("r{}_name", row.at), "chart_clin_text", left, y + rh / 2.0, &text, style.ink, fs, true, LEFT);
        line_of_row(&mut pen, row, y, true);
        y += rh + gap;
    }
    for (i, group) in groups.iter().enumerate() {
        // A long factor takes a second line where there is a second row.
        let whole = if group.rows.len() > 1 { two_lines(&group.factor, col.factor, fs) } else { group.factor.clone() };
        for (line, text) in whole.split('\r').enumerate().filter(|(_, t)| !t.is_empty()) {
            pen.text(&format!("g{i}_factor_{line}"), "chart_clin_text", left, y + rh * (line as f64 + 0.5), &fit_text(text, col.factor, fs), style.ink, fs, true, LEFT);
        }
        if col.p > 0.0 && !group.p.is_empty() && !group.rows.is_empty() {
            pen.text(&format!("g{i}_p"), "chart_clin_text", p_right, y + rh / 2.0, &group.p, style.soft, fs, false, RIGHT);
        }
        for row in &group.rows {
            pen.text(&format!("r{}_name", row.at), "chart_clin_text", name_x, y + rh / 2.0, &fit_text(&row.name, col.name, fs), style.ink, fs, false, LEFT);
            line_of_row(&mut pen, row, y, false);
            y += rh;
        }
        y += gap;
    }

    pen.done(RectPtBaseline { left: plot_left, top: rows_top, width: col.plot, height: end - rows_top })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clinical::tests::*;
    use crate::sequence::{CompiledShape, CompiledShapeKind, SequenceChartKind};
    use crate::style::Look;

    const HEADER: &[&str] = &["Factor", "Subgroup", "Drug X", "Patients", "Control", "Patients", "HR", "Lower", "Upper", "p interaction"];

    fn starter() -> SequenceChartModel {
        model(SequenceChartKind::ForestPlot, Look::HOUSE)
    }

    fn marks(c: &CompiledSequenceChart) -> Vec<&CompiledShape> {
        of_role(c, "chart_clin_mark")
    }

    /// Where the tick with this number stands.
    fn tick(c: &CompiledSequenceChart, t: &str) -> f64 {
        mid_x(of_role(c, "chart_clin_tick").into_iter().find(|s| s.text.as_deref() == Some(t)).unwrap_or_else(|| panic!("no tick {t}")))
    }

    #[test]
    fn the_table_shows_each_subgroup_with_its_numbers() {
        let c = drawn(&starter(), STARTER);
        for t in ["All patients", "0.68 (0.55–0.83)", "166/312", "212/308", "Age", "Under 65", "0.64 (0.49–0.84)", "0.48", "0.80 (0.62–1.03)", "Events / patients", "HR (95% CI)", "p (interaction)"] {
            text(&c, t);
        }
        // Rows follow the sheet from top to bottom, the factor on its first row.
        let top = |t| text(&c, t).bounds_pt.top;
        assert!(top("All patients") < top("Under 65") && top("Under 65") < top("65 and over") && top("65 and over") < top("Female"));
        assert_eq!(top("Age"), top("Under 65"));
    }

    #[test]
    fn a_subgroup_is_a_square_sized_by_its_patients_and_the_overall_result_a_diamond() {
        let c = drawn(&starter(), STARTER);
        assert_eq!(marks(&c).len(), 8);
        assert!(marks(&c).iter().all(|s| s.kind == CompiledShapeKind::Rect));
        let overall = of_role(&c, "chart_clin_overall");
        assert_eq!((overall.len(), overall[0].kind, overall[0].points.len()), (1, CompiledShapeKind::Polygon, 4));
        // Male has 358 patients, "2 or more" 218.
        assert!(marks(&c)[3].bounds_pt.width > marks(&c)[7].bounds_pt.width);
    }

    #[test]
    fn the_axis_is_logarithmic_or_linear_as_picked() {
        let mut m = starter();
        let c = drawn(&m, STARTER);
        assert!((tick(&c, "1") - tick(&c, "0.5") - (tick(&c, "2") - tick(&c, "1"))).abs() < 0.1, "doubling takes the same room");
        assert_eq!(m.options().iter().map(|o| o.id).collect::<Vec<_>>(), ["forest_axis", "forest_better"]);
        m.set_option("forest_axis", 1);
        assert!(m.forest.linear);
        let c = drawn(&m, STARTER);
        assert!((tick(&c, "1") - tick(&c, "0.5") - (tick(&c, "1.5") - tick(&c, "1"))).abs() < 0.1, "steps of 0.5 take the same room");
        tick(&c, "0");
    }

    #[test]
    fn an_interval_that_leaves_the_axis_ends_in_an_arrow_and_stays_in_the_plot() {
        let rows: &[&[&str]] = &[HEADER, &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"], &["Kidney", "Poor", "", "", "", "", "1.42", "0.11", "8.3"]];
        let c = drawn(&starter(), rows);
        assert_eq!(of_role(&c, "chart_clin_arrow").len(), 2);
        let plot = c.plot_rect_pt;
        for s in ["chart_clin_arrow", "chart_clin_mark", "chart_clin_interval", "chart_clin_overall"].iter().flat_map(|r| of_role(&c, r)) {
            assert!(s.bounds_pt.left >= plot.left - 0.1 && s.bounds_pt.left + s.bounds_pt.width <= plot.left + plot.width + 0.1, "{} leaves the plot", s.cc_shape_id);
        }
    }

    #[test]
    fn the_favors_labels_name_the_arms_on_the_side_they_stand_for() {
        let mut m = starter();
        let c = drawn(&m, STARTER);
        let one = tick(&c, "1");
        assert!(mid_x(text(&c, "←  Favors Drug X")) < one && mid_x(text(&c, "Favors Control  →")) > one);
        m.set_option("forest_better", 1);
        let c = drawn(&m, STARTER);
        assert!(mid_x(text(&c, "←  Favors Control")) < one && mid_x(text(&c, "Favors Drug X  →")) > one);
    }

    #[test]
    fn a_row_without_a_usable_result_shows_what_the_sheet_says_and_draws_no_mark() {
        let rows: &[&[&str]] = &[
            HEADER,
            &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"],
            &["Region", "Nowhere", "", "", "", "", "", "", ""],
            &["", "Mistyped", "", "", "", "", "0.7", "0.9", "0.5"],
            &["", "Negative", "", "", "", "", "-0.7", "0.5", "0.9"],
        ];
        let c = drawn(&starter(), rows);
        for t in ["NE", "0.70 (0.90–0.50)", "-0.70 (0.50–0.90)"] {
            text(&c, t);
        }
        assert_eq!(marks(&c).len(), 0);
    }

    #[test]
    fn a_ratio_is_never_lost_because_an_end_of_its_interval_is_not_a_number() {
        let rows: &[&[&str]] = &[
            HEADER,
            &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"],
            &["Sex", "Female", "", "", "", "", "0.40", "0.05", "NE"],
            &["", "Male", "", "", "", "", "0.40", "0.05", ">10"],
            &["", "Both in one", "", "", "", "", "0.40 (0.05-3.20)", "", ""],
        ];
        let c = drawn(&starter(), rows);
        for t in ["0.40 (0.05–NE)", "0.40 (0.05–>10)", "0.40 (0.05-3.20)"] {
            text(&c, t);
        }
    }

    #[test]
    fn a_lower_end_of_zero_runs_off_the_axis() {
        let rows: &[&[&str]] = &[HEADER, &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"], &["Sex", "Female", "", "", "", "", "0.40", "0.00", "3.20"]];
        let c = drawn(&starter(), rows);
        text(&c, "0.40 (0.00–3.20)");
        assert_eq!((marks(&c).len(), of_role(&c, "chart_clin_arrow").len()), (1, 1));
    }

    #[test]
    fn typed_names_and_numbers_are_not_read_as_something_else() {
        let rows: &[&[&str]] = &[
            HEADER,
            &["", "All patients", "1.234", "2.500", "1,300", "2,500", "0,625", "0,500", "0,750"],
            &["Kidney disease stage", "3b", "10", "20", "12", "20", "0.70*", "0.50", "0.90", "0,004"],
        ];
        let c = drawn(&starter(), rows);
        for t in ["3b", "1,234/2,500", "1,300/2,500", "0.63 (0.50–0.75)", "0.70 (0.50–0.90)", "0.004"] {
            text(&c, t);
        }
    }

    #[test]
    fn the_interval_is_named_at_the_level_the_sheet_states() {
        let header: &[&str] = &["Factor", "Subgroup", "Drug X", "Patients", "Control", "Patients", "HR", "Lower 99%", "Upper 99%"];
        let row: &[&str] = &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"];
        text(&drawn(&starter(), &[header, row]), "HR (99% CI)");
        let header: &[&str] = &["Factor", "Subgroup", "Drug X", "Patients", "Control", "Patients", "HR (99% CI)", "Lower", "Upper"];
        text(&drawn(&starter(), &[header, row]), "HR (99% CI)");
        for lower in ["Lower 99 %", "99%-CI lower"] {
            let header: &[&str] = &["Factor", "Subgroup", "Drug X", "Patients", "Control", "Patients", "HR", lower, "Upper"];
            text(&drawn(&starter(), &[header, row]), "HR (99% CI)");
        }
    }

    #[test]
    fn many_subgroups_with_long_names_fit_without_overlaps() {
        let mut rows: Vec<Vec<String>> = vec![HEADER.iter().map(|s| s.to_string()).collect()];
        rows.push(["", "All patients", "1660", "3120", "2120", "3080", "0.68", "0.55", "0.83"].map(String::from).to_vec());
        for i in 0..24 {
            let factor = if i % 4 == 0 { "Kidney function at the start of the study" } else { "" };
            let name = format!("Moderately or severely impaired, eGFR below {i}");
            rows.push([factor, &name, "10", "17", "13", "18", "1.42", "0.11", "8.30", if i % 4 == 0 { "<0.001" } else { "" }].map(String::from).to_vec());
        }
        let owned: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
        let rows: Vec<&[&str]> = owned.iter().map(Vec::as_slice).collect();
        let c = drawn(&starter(), &rows);
        assert!(faults(&c, SLIDE).is_empty(), "{}", faults(&c, SLIDE).join("\n"));
        assert_eq!(marks(&c).len(), 24);
        // The drawing has room to spare here, so no subgroup name is cut.
        text(&c, "Moderately or severely impaired, eGFR below 23");
    }

    #[test]
    fn numbers_use_the_decimal_comma_of_the_deck() {
        let mut m = starter();
        m.decimal_comma = true;
        let c = drawn(&m, STARTER);
        text(&c, "0,68 (0,55–0,83)");
        tick(&c, "0,5");
    }

    #[test]
    fn columns_without_data_are_left_out() {
        let rows: &[&[&str]] = &[HEADER, &["", "All patients", "", "", "", "", "0.7", "0.6", "0.8"], &["Age", "Old", "", "", "", "", "0.7", "0.5", "0.9"]];
        let c = drawn(&starter(), rows);
        assert!(!texts(&c).iter().any(|t| t.contains("atients /") || t.starts_with("p (") || *t == "Events / patients" || *t == "Drug X"));
        text(&c, "0.70 (0.50–0.90)");
    }
}
