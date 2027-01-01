//! Pie and doughnut: slices, pulled-out slices, and callouts that follow the slices around.

use crate::decorations::DecorationHandle;
use crate::legend::{self, LegendEntry};
use crate::labels::{one_d_solve, OneDLabelItem, SNAP_BACK_RADIUS_PT};
use crate::mekko;
use crate::sequence::{
    apply_manual_offset, fit_text, free_chart, make_text_shape, ordered_series, text_width, title_shape, Arc, CompiledSequenceChart,
    CompiledShape, CompiledShapeKind, LabelContentMode, SequenceChartKind, SequenceChartModel, SequenceData, SequenceSeriesData,
};
use cc_core::math::tc_round_1d;
use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const HOLE: f64 = 0.58;
const FONT_PT: f64 = 9.0;
/// From the edge of the pie to its callouts.
const CALLOUT_GAP: f64 = 14.0;
/// From the edge of the pie to the handle that turns it.
const TURN_GAP: f64 = 10.0;
/// Where on its radius a slice is grabbed.
const GRAB_AT: f64 = 0.79;
const MAX_PULL: f64 = 0.5;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PieSettings {
    /// Where the first slice starts, in degrees clockwise from twelve o'clock.
    pub rotation_deg: f64,
    /// How far a slice is pulled out, as a share of the radius, by source series.
    pub pulled_out: BTreeMap<usize, f64>,
}

struct Slice {
    series: usize,
    name: String,
    label: String,
    share: f64,
    /// Degrees clockwise from three o'clock, the way PowerPoint counts.
    start: f64,
    end: f64,
    pull: f64,
}

impl Slice {
    /// Unit vector through the middle of the slice.
    fn direction(&self) -> (f64, f64) {
        let mid = ((self.start + self.end) / 2.0).to_radians();
        (mid.cos(), mid.sin())
    }
}

struct Layout {
    center: (f64, f64),
    radius: f64,
    /// Every callout is this far from the center, or further.
    callout_radius: f64,
    slices: Vec<Slice>,
    total: f64,
}

fn layout(model: &SequenceChartModel, data: &SequenceData) -> Layout {
    let first_value = |s: SequenceSeriesData| {
        let value = s.values.first().copied().unwrap_or(0.0).max(0.0);
        SequenceSeriesData { values: vec![value], ..s }
    };
    let all = ordered_series(model, data).into_iter().map(|(i, s)| (i, first_value(s))).collect();
    let mut parts = mekko::fold_small(all, model.other_threshold_pct);
    parts.retain(|(_, s)| s.values[0] > 0.0);

    let decimals = model.decimals as i32;
    let round = |values: &[f64]| if model.use_tc_round { tc_round_1d(values, decimals) } else { values.to_vec() };
    let values: Vec<f64> = parts.iter().map(|(_, s)| s.values[0]).collect();
    let total: f64 = values.iter().sum();
    // Amounts are rounded in the unit they are shown in.
    let unit = model.unit();
    let shown: Vec<f64> = round(&values.iter().map(|v| v / unit).collect::<Vec<_>>()).into_iter().map(|v| v * unit).collect();
    let shares = round(&values.iter().map(|v| v / total * 100.0).collect::<Vec<_>>());

    let frame = model.bounds_pt;
    let mut start = model.pie.rotation_deg - 90.0;
    let slices: Vec<Slice> = parts
        .iter()
        .enumerate()
        .map(|(i, (series, s))| {
            let end = start + values[i] / total * 360.0;
            let (value, share) = (model.format_value(shown[i]), model.format_pct(shares[i]));
            let name = fit_text(&s.name, frame.width * 0.3, FONT_PT);
            let number = match model.label_content {
                LabelContentMode::Value => value,
                LabelContentMode::Percent => share,
                LabelContentMode::Both => format!("{value} ({share})"),
                LabelContentMode::SeriesName | LabelContentMode::None => String::new(),
            };
            // With a legend the names are not written at the slices.
            let label = match (model.label_content, model.legend.is_some()) {
                (LabelContentMode::None, _) => String::new(),
                (_, true) => number,
                (LabelContentMode::SeriesName, false) => name,
                (_, false) if name.is_empty() => number,
                (_, false) => format!("{name}\r{number}"),
            };
            let pull = model.pie.pulled_out.get(series).copied().unwrap_or(0.0).clamp(0.0, MAX_PULL);
            let slice = Slice { series: *series, name: s.name.clone(), label, share: shares[i], start, end, pull };
            start = end;
            slice
        })
        .collect();

    let label_w = slices.iter().map(|s| text_width(&s.label, FONT_PT)).fold(0.0, f64::max) + 4.0;
    let (top, bottom) = (frame.top + 36.0, frame.top + frame.height - 14.0 - legend::below(model));
    // Pulling a slice out makes the pie smaller, so everything stays in the frame.
    let width = frame.width - legend::room(model, slices.iter().map(|s| s.name.as_str()));
    let reach = (width / 2.0 - label_w - CALLOUT_GAP - 6.0).min((bottom - top) / 2.0).max(20.0);
    let pull = slices.iter().map(|s| s.pull).fold(0.0, f64::max);
    Layout {
        center: (frame.left + width / 2.0, (top + bottom) / 2.0),
        radius: reach / (1.0 + pull),
        callout_radius: reach + CALLOUT_GAP,
        slices,
        total,
    }
}

pub(crate) fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
    let pie = layout(model, data);
    let (cid, frame, r) = (&model.chart_id, model.bounds_pt, pie.radius);
    let (cx, cy) = pie.center;
    let hole = if model.kind == SequenceChartKind::Doughnut { HOLE } else { 0.0 };
    let circle = RectPtBaseline { left: cx - r, top: cy - r, width: 2.0 * r, height: 2.0 * r };

    let mut overlay = vec![title_shape(model)];
    let mut handles = Vec::new();
    let mut handle = |name: String, x: f64, y: f64| {
        let bounds_pt = RectPtBaseline { left: x - 7.0, top: y - 7.0, width: 14.0, height: 14.0 };
        handles.push(DecorationHandle { deco_id: 0, handle: name, bounds_pt, dot_x_pt: x, dot_y_pt: y });
    };
    let mut wedges: Vec<CompiledShape> = pie
        .slices
        .iter()
        .map(|s| {
            let (dx, dy) = s.direction();
            handle(format!("slice_{}", s.series), cx + dx * r * (GRAB_AT + s.pull), cy + dy * r * (GRAB_AT + s.pull));
            CompiledShape {
                cc_shape_id: format!("{cid}_fb_s{}", s.series),
                role: "chart_fb_slice".into(),
                kind: CompiledShapeKind::Wedge,
                bounds_pt: RectPtBaseline { left: circle.left + dx * r * s.pull, top: circle.top + dy * r * s.pull, ..circle },
                fill_rgb: Some(model.fill(s.series, Some(0), false)),
                line_rgb: Some(model.ground()),
                line_weight_pt: 1.25,
                series_idx: Some(s.series),
                // PowerPoint draws nothing between two equal angles, also when they are a full turn apart.
                arc: Some(Arc { start_deg: s.start, end_deg: s.end.min(s.start + 359.99), hole }),
                ..Default::default()
            }
        })
        .collect();
    let entries: Vec<LegendEntry> = pie
        .slices
        .iter()
        .filter(|s| !s.name.is_empty())
        .map(|s| LegendEntry { part: s.series, name: s.name.clone(), rgb: model.fill(s.series, Some(0), false), is_line: false })
        .collect();
    // Beside the pie a legend begins where the pie can begin.
    let beside = RectPtBaseline { top: frame.top + 36.0, height: circle.top + circle.height - frame.top - 36.0, ..circle };
    let legend = legend::draw(model, &entries, beside, false, &mut wedges, &mut overlay);

    // Callouts are stacked down each side and hug the pie, so their lines stay outside of it.
    // lean: about 26 callouts fit the starting frame; more run past its bottom, "Other" groups them.
    for right in [true, false] {
        let side: Vec<&Slice> = pie.slices.iter().filter(|s| (s.direction().0 >= 0.0) == right && !s.label.is_empty()).collect();
        let height = |s: &Slice| (s.label.matches('\r').count() + 1) as f64 * FONT_PT * 1.2 + 2.0;
        let items: Vec<OneDLabelItem> = side
            .iter()
            .map(|s| {
                let center = cy + s.direction().1 * r * (1.0 + s.pull);
                OneDLabelItem { id: s.series.to_string(), desired_center: center, size: height(s), seg_min: center, seg_max: center, anchor: center }
            })
            .collect();
        for p in one_d_solve(&items, 1.0, 0.0, Some((frame.top + 30.0, frame.top + frame.height - 6.0))) {
            let Some(s) = side.iter().find(|s| s.series.to_string() == p.id) else { continue };
            let (w, h) = (text_width(&s.label, FONT_PT) + 4.0, p.end - p.start);
            let off = ((p.center - cy).abs() - h / 2.0).max(0.0);
            let clear = (pie.callout_radius.powi(2) - off.powi(2)).max(0.0).sqrt().max(6.0);
            let left = if right { cx + clear } else { cx - clear - w };
            let (dx, dy) = s.direction();
            let anchor = (cx + dx * r * (1.0 + s.pull), cy + dy * r * (1.0 + s.pull));
            let id = format!("{cid}_lbl_s{}_c0", s.series);
            let rect = RectPtBaseline { left, top: p.start, width: w, height: h };
            let rect = apply_manual_offset(model, &id, rect, anchor, true, None, &mut overlay);
            let align = if right { 1 } else { 3 };
            overlay.push(make_text_shape(
                id, "chart_seg_label", rect, s.label.clone(), model.lit_text(s.series, Some(0), false).unwrap_or(model.style().ink), FONT_PT, true, align, Some(s.series), Some(anchor),
            ));
        }
    }

    if let Some(first) = pie.slices.first() {
        let (sin, cos) = first.start.to_radians().sin_cos();
        handle("rotate".into(), cx + cos * (r + TURN_GAP), cy + sin * (r + TURN_GAP));
        if hole > 0.0 {
            let (w, h) = (2.0 * r * hole * 0.8, 32.0);
            let rect = RectPtBaseline { left: cx - w / 2.0, top: cy - h / 2.0, width: w, height: h };
            let text = format!("Total\r{}", model.format_value(pie.total));
            overlay.push(make_text_shape(format!("{cid}_tot_0"), "chart_total_label", rect, text, if model.look.is_some() { model.style().ink } else { model.style().soft }, 12.0, true, 2, None, None));
        }
    }

    let shares: Vec<Vec<f64>> = pie.slices.iter().map(|s| vec![s.share]).collect();
    CompiledSequenceChart {
        displayed_category_sums: vec![shares.iter().map(|s| s[0]).sum()],
        displayed_values: shares,
        legend,
        legend_entries: entries,
        ..free_chart(model, circle, overlay, wedges, handles)
    }
}

/// Turns the pie or pulls a slice out. False when the handle is not one of a pie.
pub fn drag(model: &mut SequenceChartModel, data: &SequenceData, handle: &str, x: f64, y: f64) -> bool {
    let (pie, zoom) = (layout(&model.laid_out(), data), model.zoom());
    let (dx, dy) = (x / zoom - pie.center.0, y / zoom - pie.center.1);
    if handle == "rotate" {
        model.pie.rotation_deg = (dy.atan2(dx).to_degrees() + 90.0).round().rem_euclid(360.0);
        return true;
    }
    let Some(slice) = pie.slices.iter().find(|s| handle == format!("slice_{}", s.series)) else { return false };
    let (ux, uy) = slice.direction();
    let pulled = dx * ux + dy * uy - GRAB_AT * pie.radius;
    if pulled <= SNAP_BACK_RADIUS_PT {
        model.pie.pulled_out.remove(&slice.series);
    } else {
        model.pie.pulled_out.insert(slice.series, (pulled / pie.radius).min(MAX_PULL));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::{
        compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, CompiledShape, SequenceChartKind,
        SequenceSeriesData, PART_OTHER,
    };
    use cc_ooxml::persistence::RectPtBaseline;

    const BOTH: [SequenceChartKind; 2] = [SequenceChartKind::Pie, SequenceChartKind::Doughnut];

    fn chart(kind: SequenceChartKind, values: &[f64]) -> (SequenceChartModel, SequenceData) {
        let frame = RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 };
        let series = values.iter().enumerate().map(|(i, v)| SequenceSeriesData { name: format!("Segment {i}"), values: vec![*v] });
        (SequenceChartModel::new("c", kind, frame), SequenceData { categories: vec!["Share".into()], series: series.collect(), ..Default::default() })
    }

    fn shape<'a>(c: &'a CompiledSequenceChart, id: &str) -> &'a CompiledShape {
        c.overlay_shapes.iter().chain(&c.fallback_geometry_shapes).find(|s| s.cc_shape_id == id).unwrap_or_else(|| panic!("no {id}"))
    }

    fn middle(b: RectPtBaseline) -> (f64, f64) {
        (b.left + b.width / 2.0, b.top + b.height / 2.0)
    }

    fn handle(c: &CompiledSequenceChart, name: &str) -> (f64, f64) {
        let h = c.handles.iter().find(|h| h.handle == name).unwrap_or_else(|| panic!("no handle {name}"));
        assert_eq!(h.deco_id, 0, "handles of the chart itself belong to no decoration");
        (h.dot_x_pt, h.dot_y_pt)
    }

    #[test]
    fn shown_shares_add_up_to_100_percent_at_every_angle_and_precision() {
        for kind in BOTH {
            for values in [vec![1.0, 1.0, 1.0], vec![44.2, 36.5, 17.3, 2.1], vec![7.0; 7]] {
                let (mut model, data) = chart(kind, &values);
                for (decimals, turn) in [(0, 0.0), (1, 37.0), (2, 300.0)] {
                    (model.decimals, model.pie.rotation_deg) = (decimals, turn);
                    let c = compile_sequence_chart(&model, &data, None);
                    assert!((c.displayed_category_sums[0] - 100.0).abs() < 1e-9);
                    let hundredths: i64 = (0..values.len())
                        .map(|i| {
                            let text = shape(&c, &format!("c_lbl_s{i}_c0")).text.clone().unwrap();
                            let pct = text.rsplit_once('\r').unwrap().1.trim_end_matches('%').parse::<f64>().unwrap();
                            (pct * 100.0).round() as i64
                        })
                        .sum();
                    assert_eq!(hundredths, 10_000, "{kind:?} {values:?} with {decimals} decimals");
                }
            }
        }
    }

    #[test]
    fn dragging_the_handle_a_quarter_turn_turns_the_slices_and_reroutes_every_callout() {
        for kind in BOTH {
            let (mut model, data) = chart(kind, &[40.0, 30.0, 20.0, 10.0]);
            let before = compile_sequence_chart(&model, &data, None);
            let center = middle(shape(&before, "c_fb_s0").bounds_pt);
            let top = handle(&before, "rotate");
            assert!((top.0 - center.0).abs() < 1e-9 && top.1 < center.1, "starts at twelve o'clock");
            assert!(drag(&mut model, &data, "rotate", center.0 + 90.0, center.1 + 0.2));
            assert_eq!(model.pie.rotation_deg, 90.0);

            let after = compile_sequence_chart(&model, &data, None);
            for i in 0..4 {
                let turned = |c: &CompiledSequenceChart| shape(c, &format!("c_fb_s{i}")).arc.unwrap();
                let (a, b) = (turned(&before), turned(&after));
                assert!((b.start_deg - a.start_deg - 90.0).rem_euclid(360.0) < 1e-6, "{a:?} {b:?}");
                assert!(((b.end_deg - b.start_deg) - (a.end_deg - a.start_deg)).abs() < 1e-6);

                let line = |c: &CompiledSequenceChart| shape(c, &format!("c_lbl_s{i}_c0_ldr")).line_endpoints.unwrap();
                let (x1, y1, x2, y2) = line(&after);
                assert_ne!(line(&before), (x1, y1, x2, y2));
                // From the middle of the slice's own edge ...
                let mid = ((b.start_deg + b.end_deg) / 2.0).to_radians();
                let radius = shape(&after, "c_fb_s0").bounds_pt.width / 2.0;
                assert!((x1 - (center.0 + radius * mid.cos())).abs() < 0.01 && (y1 - (center.1 + radius * mid.sin())).abs() < 0.01);
                // ... to the edge of its label.
                let b = shape(&after, &format!("c_lbl_s{i}_c0")).bounds_pt;
                let on_edge = |v: f64, from: f64, len: f64| v > from - 0.01 && v < from + len + 0.01;
                assert!(on_edge(x2, b.left, b.width) && on_edge(y2, b.top, b.height));
            }
        }
    }

    #[test]
    fn a_slice_pulled_out_moves_along_its_middle_and_a_small_pull_snaps_back() {
        for kind in BOTH {
            let (mut model, data) = chart(kind, &[25.0, 25.0, 50.0]);
            let c = compile_sequence_chart(&model, &data, None);
            // The second slice runs from three to six o'clock, so its middle points down and to the right.
            let (x, y) = handle(&c, "slice_1");
            assert!(drag(&mut model, &data, "slice_1", x + 20.0, y + 20.0));
            let pulled = compile_sequence_chart(&model, &data, None);
            let (home, away) = (middle(shape(&pulled, "c_fb_s0").bounds_pt), middle(shape(&pulled, "c_fb_s1").bounds_pt));
            assert!(away.0 - home.0 > 10.0 && ((away.0 - home.0) - (away.1 - home.1)).abs() < 1e-6, "{home:?} {away:?}");
            assert_eq!(middle(shape(&pulled, "c_fb_s2").bounds_pt), home, "the others stay");

            let (x, y) = handle(&pulled, "slice_1");
            let back = (away.0 - home.0 - 2.0, away.1 - home.1 - 2.0);
            assert!(drag(&mut model, &data, "slice_1", x - back.0, y - back.1));
            assert!(model.pie.pulled_out.is_empty(), "{:?}", model.pie);
            assert!(!drag(&mut model, &data, "slice_9", x, y), "no such slice");
        }
    }

    #[test]
    fn callouts_never_overlap_run_through_the_pie_or_leave_the_frame() {
        let crowded = [30.0, 2.0, 2.0, 2.0, 1.0, 1.0, 3.0, 22.0, 1.0, 1.0, 5.0, 30.0];
        for kind in BOTH {
            for values in [&[34.0, 27.0, 18.0, 12.0, 9.0][..], &crowded, &[100.0]] {
                let (mut model, data) = chart(kind, values);
                for turn in (0..360).step_by(15) {
                    model.pie.rotation_deg = turn as f64;
                    let c = compile_sequence_chart(&model, &data, None);
                    let labels: Vec<_> = c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label").collect();
                    assert_eq!(labels.len(), values.len());
                    let f = model.bounds_pt;
                    for (i, a) in labels.iter().enumerate() {
                        let a = a.bounds_pt;
                        assert!(a.left >= f.left && a.left + a.width <= f.left + f.width, "{kind:?} at {turn}: {a:?}");
                        assert!(a.top >= f.top + 28.0 && a.top + a.height <= f.top + f.height, "{kind:?} at {turn}: {a:?}");
                        for b in labels[i + 1..].iter().map(|s| s.bounds_pt) {
                            let apart = a.left + a.width <= b.left || b.left + b.width <= a.left || a.top + a.height <= b.top || b.top + b.height <= a.top;
                            assert!(apart, "{kind:?} at {turn}: {a:?} {b:?}");
                        }
                    }
                    let circle = shape(&c, "c_fb_s0").bounds_pt;
                    let (center, radius) = (middle(circle), circle.width / 2.0);
                    for (x1, y1, x2, y2) in c.overlay_shapes.iter().filter_map(|s| s.line_endpoints) {
                        for t in 0..=20 {
                            let t = t as f64 / 20.0;
                            let away = (x1 + (x2 - x1) * t - center.0).hypot(y1 + (y2 - y1) * t - center.1);
                            assert!(away > radius - 4.0, "{kind:?} at {turn}: a leader line cuts {} into the pie", radius - away);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn small_slices_can_be_grouped_and_empty_or_negative_ones_are_left_out() {
        let (mut model, data) = chart(SequenceChartKind::Pie, &[60.0, 3.0, 35.0, 2.0, 0.0, -5.0]);
        let slices = |m: &SequenceChartModel| -> Vec<Option<usize>> {
            compile_sequence_chart(m, &data, None).fallback_geometry_shapes.iter().map(|s| s.series_idx).collect()
        };
        assert_eq!(slices(&model), [Some(0), Some(1), Some(2), Some(3)]);
        model.other_threshold_pct = 5;
        assert_eq!(slices(&model), [Some(0), Some(2), Some(PART_OTHER)]);
        let label = shape(&compile_sequence_chart(&model, &data, None), &format!("c_lbl_s{PART_OTHER}_c0")).text.clone();
        assert_eq!(label.as_deref(), Some("Other\r5%"));

        let (model, nothing) = chart(SequenceChartKind::Doughnut, &[0.0, 0.0]);
        assert!(compile_sequence_chart(&model, &nothing, None).fallback_geometry_shapes.is_empty());
    }

    #[test]
    fn a_doughnut_has_a_hole_with_the_total_in_it() {
        let read = |kind| {
            let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            let (model, _) = chart(kind, &[]);
            compile_sequence_chart(&model, &data, None)
        };
        let (pie, ring) = (read(SequenceChartKind::Pie), read(SequenceChartKind::Doughnut));
        assert!(pie.fallback_geometry_shapes.iter().all(|s| s.arc.unwrap().hole == 0.0));
        assert!(ring.fallback_geometry_shapes.iter().all(|s| s.arc.unwrap().hole > 0.4));
        assert!(!pie.overlay_shapes.iter().any(|s| s.role == "chart_total_label"));
        let total = shape(&ring, "c_tot_0");
        assert_eq!(middle(total.bounds_pt), middle(shape(&ring, "c_fb_s0").bounds_pt));
        assert_eq!(total.text.as_deref(), Some("Total\r$240M"));
    }
}
