//! The charts of a clinical study: forest plot and Kaplan-Meier. Both draw what the sheet says and compute no statistics.

pub mod forest;
pub mod km;

pub use forest::ForestSettings;

use crate::decorations::freeform;
use crate::sequence::{free_chart, make_text_shape, text_width, title_shape, CompiledSequenceChart, CompiledShape, CompiledShapeKind, SequenceChartModel};
use cc_core::math::{format_metric, FormatMetricOptions};
use cc_datasheet::parse_numeric_token;
use cc_ooxml::persistence::RectPtBaseline;

/// The size of all small text: 10 pt on the slide once the chart is drawn in its text size.
pub(crate) const FS: f64 = 8.0;

/// `MsoLineDashStyle`.
pub(crate) const DOTTED: i32 = 3;
pub(crate) const DASHED: i32 = 4;

pub(crate) const LEFT: i32 = 1;
pub(crate) const CENTER: i32 = 2;
pub(crate) const RIGHT: i32 = 3;

/// What a cell says, without the spaces around it.
pub(crate) fn word(cell: Option<&String>) -> String {
    cell.map_or_else(String::new, |c| c.trim().to_string())
}

/// A cell that is a number and nothing else.
pub(crate) fn exact(cell: &str) -> Option<f64> {
    let text = cell.trim();
    text.parse().ok().or_else(|| parse_numeric_token(text)).filter(|v: &f64| v.is_finite())
}

/// The number a cell states, leaving aside a footnote mark or an interval written behind it.
pub(crate) fn number(cell: Option<&String>) -> Option<f64> {
    exact(cell?.split(['(', '[']).next()?.trim_end_matches(['*', '†', '‡', '§', ' ']))
}

/// A number of patients or events, where a point or a comma can only part the thousands.
pub(crate) fn count(cell: Option<&String>) -> Option<f64> {
    let parts: Vec<&str> = cell?.trim().split(['.', ',']).collect();
    let digits = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let is_grouped = parts.len() > 1 && parts.iter().all(digits) && parts[0].len() <= 3 && parts[0] != "0" && parts[1..].iter().all(|p| p.len() == 3);
    if is_grouped { parts.concat().parse().ok() } else { number(cell) }
}

/// The confidence level a heading states, as in "Lower 99%".
pub(crate) fn level(heading: &str) -> Option<String> {
    let heading = heading.replace(" %", "%");
    let mut words = heading.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '%')));
    words.find(|w| w.strip_suffix('%').is_some_and(|n| n.bytes().any(|b| b.is_ascii_digit()))).map(str::to_string)
}

/// A p-value as written, or a number with two decimals and a third where it says something.
pub(crate) fn p_value(model: &SequenceChartModel, cell: Option<&String>) -> String {
    let text = match cell.and_then(|c| exact(c)) {
        Some(v) if (0.0..0.001).contains(&v) => "<0.001".into(),
        Some(v) if (0.001..=1.0).contains(&v) => {
            let text = format!("{v:.3}");
            text.strip_suffix('0').unwrap_or(&text).to_string()
        }
        _ => word(cell),
    };
    if !model.decimal_comma {
        return text;
    }
    // Only before a digit: the study can add words, "< 0.001 (vs. placebo)".
    ('0'..='9').fold(text, |text, digit| text.replace(&format!(".{digit}"), &format!(",{digit}")))
}

/// Collects the shapes of one chart: boxes, lines and curves below, texts above.
pub(crate) struct Pen<'a> {
    pub model: &'a SequenceChartModel,
    pub under: Vec<CompiledShape>,
    pub over: Vec<CompiledShape>,
}

impl<'a> Pen<'a> {
    pub fn new(model: &'a SequenceChartModel) -> Self {
        Self { model, under: Vec::new(), over: vec![title_shape(model)] }
    }

    fn id(&self, name: &str) -> String {
        format!("{}_{name}", self.model.chart_id)
    }

    /// A number as the deck writes it.
    pub fn number(&self, v: f64, decimals: u8) -> String {
        let options = FormatMetricOptions { prefix: None, suffix: None, decimals: Some(decimals.into()), show_sign: None, decimal_comma: self.model.decimal_comma };
        format_metric(Some(v), &options)
    }

    /// `x` is the left edge, the middle or the right edge of the text, as `align` says; `y` the middle of its line.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, name: &str, role: &str, x: f64, y: f64, text: &str, rgb: u32, size: f64, bold: bool, align: i32) -> &mut CompiledShape {
        let (w, h) = (text_width(text, size) + 2.0, size * 1.5);
        let left = match align {
            LEFT => x,
            RIGHT => x - w,
            _ => x - w / 2.0,
        };
        let bounds = RectPtBaseline { left, top: y - h / 2.0, width: w, height: h };
        self.over.push(make_text_shape(self.id(name), role, bounds, text.to_string(), rgb, size, bold, align, None, None));
        self.over.last_mut().expect("just pushed")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rect(&mut self, name: &str, role: &str, left: f64, top: f64, width: f64, height: f64, fill: u32) {
        self.under.push(CompiledShape {
            cc_shape_id: self.id(name),
            role: role.into(),
            kind: CompiledShapeKind::Rect,
            bounds_pt: RectPtBaseline { left, top, width: width.max(0.0), height: height.max(0.0) },
            fill_rgb: Some(fill),
            ..Default::default()
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, name: &str, role: &str, from: (f64, f64), to: (f64, f64), rgb: u32, weight: f64, dash_style: Option<i32>) {
        self.under.push(CompiledShape {
            cc_shape_id: self.id(name),
            role: role.into(),
            kind: CompiledShapeKind::Line,
            bounds_pt: crate::decorations::bounds_of(&[from, to]),
            line_endpoints: Some((from.0, from.1, to.0, to.1)),
            line_rgb: Some(rgb),
            line_weight_pt: weight,
            dash_style,
            ..Default::default()
        });
    }

    /// A filled area through `points`.
    pub fn area(&mut self, name: &str, role: &str, points: Vec<(f64, f64)>, fill: u32) {
        self.under.push(freeform(self.id(name), role, points, Some(fill)));
    }

    /// An open line through at least two `points`.
    pub fn curve(&mut self, name: &str, role: &str, points: Vec<(f64, f64)>, rgb: u32, weight: f64, dash_style: Option<i32>) -> &mut CompiledShape {
        let mut shape = freeform(self.id(name), role, points, None);
        (shape.line_rgb, shape.line_weight_pt, shape.dash_style) = (Some(rgb), weight, dash_style);
        self.under.push(shape);
        self.under.last_mut().expect("just pushed")
    }

    pub fn dot(&mut self, name: &str, role: &str, (x, y): (f64, f64), radius: f64, fill: u32, edge: u32) {
        self.under.push(CompiledShape {
            cc_shape_id: self.id(name),
            role: role.into(),
            kind: CompiledShapeKind::Oval,
            bounds_pt: RectPtBaseline { left: x - radius, top: y - radius, width: 2.0 * radius, height: 2.0 * radius },
            fill_rgb: Some(fill),
            line_rgb: Some(edge),
            line_weight_pt: 1.0,
            ..Default::default()
        });
    }

    pub fn done(self, plot: RectPtBaseline) -> CompiledSequenceChart {
        free_chart(self.model, plot, self.over, self.under, Vec::new())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::palette::contrast_ratio;
    use crate::sequence::*;
    use crate::style::Look;
    use cc_datasheet::Datasheet;
    use cc_ooxml::persistence::RectPtBaseline;

    /// A chart as wide as the slide allows.
    pub(crate) const SLIDE: RectPtBaseline = RectPtBaseline { left: 33.0, top: 112.0, width: 894.0, height: 388.0 };

    pub(crate) fn model(kind: SequenceChartKind, look: Look) -> SequenceChartModel {
        let mut m = SequenceChartModel::new("c", kind, SLIDE);
        m.start_in(look);
        m
    }

    pub(crate) fn sheet(rows: &[&[&str]]) -> Datasheet {
        let mut ds = Datasheet::new("s", rows.len(), rows.iter().map(|r| r.len()).max().unwrap_or(1));
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
                ds.set_cell(r, c, *cell);
            }
        }
        ds
    }

    pub(crate) fn drawn(m: &SequenceChartModel, rows: &[&[&str]]) -> CompiledSequenceChart {
        compile_sequence_chart(m, &extract_series_from_datasheet(&sheet(rows)), None)
    }

    pub(crate) fn shapes(c: &CompiledSequenceChart) -> impl Iterator<Item = &CompiledShape> {
        c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes)
    }

    pub(crate) fn texts(c: &CompiledSequenceChart) -> Vec<&str> {
        shapes(c).filter_map(|s| s.text.as_deref()).filter(|t| !t.is_empty()).collect()
    }

    pub(crate) fn text<'a>(c: &'a CompiledSequenceChart, t: &str) -> &'a CompiledShape {
        shapes(c).find(|s| s.text.as_deref() == Some(t)).unwrap_or_else(|| panic!("no text {t:?} in {:?}", texts(c)))
    }

    pub(crate) fn of_role<'a>(c: &'a CompiledSequenceChart, role: &str) -> Vec<&'a CompiledShape> {
        shapes(c).filter(|s| s.role == role).collect()
    }

    /// The middle of a shape, across.
    pub(crate) fn mid_x(s: &CompiledShape) -> f64 {
        s.bounds_pt.left + s.bounds_pt.width / 2.0
    }

    /// Texts that lie on each other, leave the chart or are too small to be read from the back of a room.
    pub(crate) fn faults(c: &CompiledSequenceChart, frame: RectPtBaseline) -> Vec<String> {
        let mut out = Vec::new();
        let labels: Vec<_> = shapes(c).filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())).collect();
        // The same width estimate as in the tests of the other charts.
        let rect = crate::sequence::text_rect;
        for (i, a) in labels.iter().enumerate() {
            let ra = rect(a);
            if a.font_size_pt < 9.99 {
                out.push(format!("{:?} is written in {} pt", a.text, a.font_size_pt));
            }
            if ra.0 < frame.left - 1.0 || ra.1 < frame.top - 1.0 || ra.2 > frame.left + frame.width + 1.0 || ra.3 > frame.top + frame.height + 1.0 {
                out.push(format!("{:?} leaves the chart at {ra:?}", a.text));
            }
            for b in &labels[i + 1..] {
                let rb = rect(b);
                if ra.0 < rb.2 && rb.0 < ra.2 && ra.1 < rb.3 && rb.1 < ra.3 {
                    out.push(format!("{:?} lies on {:?}", a.text, b.text));
                }
            }
        }
        for s in shapes(c).filter(|s| s.text.is_none()) {
            let b = s.bounds_pt;
            if b.left < frame.left - 1.0 || b.top < frame.top - 1.0 || b.left + b.width > frame.left + frame.width + 1.0 || b.top + b.height > frame.top + frame.height + 1.0 {
                out.push(format!("{} leaves the chart", s.cc_shape_id));
            }
        }
        out
    }

    /// Every text against the box it stands on, or else the slide.
    pub(crate) fn unreadable(c: &CompiledSequenceChart, ground: u32) -> Vec<String> {
        let mut out = Vec::new();
        let boxes: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.kind == CompiledShapeKind::Rect && s.fill_rgb.is_some()).collect();
        for t in c.overlay_shapes.iter().filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())) {
            let r = crate::sequence::text_rect(t);
            let mid = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
            let holds = |b: RectPtBaseline| b.left < mid.0 && mid.0 < b.left + b.width && b.top < mid.1 && mid.1 < b.top + b.height;
            let on = t.fill_rgb.or_else(|| boxes.iter().rev().find(|b| holds(b.bounds_pt))?.fill_rgb).unwrap_or(ground);
            let ratio = contrast_ratio(t.text_rgb.unwrap(), on);
            if ratio < 4.4 {
                out.push(format!("{:?} on {on:06X} has {ratio:.1}", t.text));
            }
        }
        out
    }

    /// PowerPoint updates a shape by its name, so two of one name would fight.
    #[test]
    fn every_shape_has_a_name_of_its_own() {
        for kind in [SequenceChartKind::ForestPlot, SequenceChartKind::KaplanMeier] {
            let c = compile_sequence_chart(&model(kind, Look::HOUSE), &extract_series_from_datasheet(&starter_datasheet("s", kind)), None);
            let mut names = std::collections::BTreeSet::new();
            for s in shapes(&c) {
                assert!(names.insert(&s.cc_shape_id), "{kind:?}: {}", s.cc_shape_id);
            }
        }
    }

    #[test]
    fn out_of_range_p_values_stay_verbatim_instead_of_claiming_significance() {
        let m = model(SequenceChartKind::ForestPlot, Look::HOUSE);
        let fmt = |s: &str| super::p_value(&m, Some(&s.to_string()));
        assert_eq!(fmt("0.0004"), "<0.001");
        assert_eq!(fmt("0"), "<0.001");
        assert_eq!(fmt("0.001"), "0.001");
        assert_eq!(fmt("0.04"), "0.04");
        assert_eq!(fmt("1"), "1.00");
        assert_eq!(fmt("-0.45"), "-0.45");
        assert_eq!(fmt("-0.0001"), "-0.0001");
        assert_eq!(fmt("1.5"), "1.5");
    }

    #[test]
    fn every_text_can_be_read_on_what_is_behind_it_in_every_theme() {
        for look in Look::ALL {
            for kind in [SequenceChartKind::ForestPlot, SequenceChartKind::KaplanMeier] {
                for higher in [false, true] {
                    let mut m = model(kind, look);
                    m.forest.higher_is_better = higher;
                    let c = compile_sequence_chart(&m, &extract_series_from_datasheet(&starter_datasheet("s", kind)), None);
                    assert!(unreadable(&c, m.ground()).is_empty(), "{look:?} {kind:?}: {:?}", unreadable(&c, m.ground()));
                    assert!(texts(&c).len() > 15, "{look:?} {kind:?} has hardly any text");
                }
            }
        }
    }
}
