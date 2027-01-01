//! Pulling a bar to another number: how far it goes while everything else keeps its place.

use crate::sequence::{nice_ticks, CompiledSequenceChart, LabelContentMode, SequenceChartKind, SequenceChartModel, SequenceData};
use crate::waterfall;
use serde::{Deserialize, Serialize};

/// What a scale was made for. Kept at a pull, so that no other column moves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HeldAxis {
    /// The numbers, with the room over them. The axis and its steps follow from them.
    pub low: f64,
    pub high: f64,
    /// Room for numbers beside the last column, which makes all columns narrower. `None` is worked out again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<f64>,
}

/// How far the number of one part can be pulled. All places are points on the slide: x for bars, y for columns.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reach {
    /// The foot of the part.
    pub zero: f64,
    /// The number at a place is `(place - zero) * per_pt`.
    pub per_pt: f64,
    /// The places of the largest and the smallest number.
    pub top: f64,
    pub bottom: f64,
    #[serde(skip)]
    pub most: f64,
    #[serde(skip)]
    pub least: f64,
    /// Round numbers on the way, and how the chart writes them. A short way can have none.
    pub ticks: Vec<(f64, String)>,
    /// One of the last decimal that the chart shows.
    pub step: f64,
    pub decimals: u8,
    /// What stands before and after a number, to write those in between.
    pub prefix: String,
    pub suffix: String,
    pub decimal_comma: bool,
    pub is_h: bool,
}

/// The scale goes this much higher than the largest number, for the text over it.
pub(crate) fn headroom(model: &SequenceChartModel) -> f64 {
    match model.kind {
        SequenceChartKind::Waterfall if model.label_content == LabelContentMode::Both => 1.14,
        kind if kind.is_stacked() => 1.08,
        _ => 1.12,
    }
}

/// `None` where a pull has no clear meaning.
pub fn reach(model: &SequenceChartModel, data: &SequenceData, chart: &CompiledSequenceChart, series: usize, column: usize) -> Option<Reach> {
    use SequenceChartKind::*;
    let geo = &chart.map.geo;
    if !matches!(model.kind, StackedColumn | StackedBar | ClusteredColumn | ClusteredBar | Line | Combo | Waterfall | WaterfallBar) || geo.scale.brk.is_some() {
        return None;
    }
    // lean: no pull while the chart shows thousands; its texts would need the unit, in the panel too.
    if model.unit() != 1.0 {
        return None;
    }
    // Bars cut off at their foot, by a scale set by hand, have nothing to be pulled from.
    if model.kind != Line && (geo.scale.min > 0.0 || geo.scale.max < 0.0) {
        return None;
    }
    let value = *data.series.get(series)?.values.get(column)?;
    let numbers_in = |c: usize| data.series.iter().map(|s| s.values[c]).collect::<Vec<f64>>();
    let per_step = 10f64.powi(model.decimals.into());
    // What the scale has room for, with the text over the largest number. An end set by hand is the end.
    let is_top_set = model.value_axis.max.is_some() && chart.scale_note().is_none();
    let (lowest, highest) = (geo.scale.min, if is_top_set { geo.scale.max } else { geo.scale.max / headroom(model) });
    let (foot, least, most) = if !model.kind.is_stacked() {
        (0.0, lowest, highest)
    } else if value.abs() < 1e-9 {
        return None;
    } else {
        let steps = if model.kind.is_waterfall() {
            let all: Vec<Vec<f64>> = (0..data.categories.len()).map(numbers_in).collect();
            waterfall::solve(&all, &data.totals, None).split_off(column)
        } else {
            waterfall::solve(&[numbers_in(column)], &[], None)
        };
        let (own, later) = steps.split_first()?;
        let is_alone = own.parts.iter().filter(|v| **v != 0.0).count() == 1;
        let changes_sides = is_alone && !own.is_total;
        // Every step up to the next total with a number of its own stands on this one.
        let on_it = later.iter().take_while(|s| !s.is_total || s.is_computed_total()).filter(|s| !s.is_total).map(|s| s.range());
        // The parts on the other side of the foot stay.
        let moves = match own.range() {
            _ if changes_sides => (own.end, own.end),
            (_, high) if value > 0.0 => (f64::INFINITY, high),
            (low, _) => (low, f64::NEG_INFINITY),
        };
        let (low, high) = on_it.fold(moves, |(low, high), (l, h)| (low.min(l), high.max(h)));
        let (mut least, mut most) = (value + lowest - low, value + highest - high);
        if !changes_sides {
            // Without any number, a total shows the level before it.
            let end = if is_alone { 1.0 / per_step } else { 0.0 };
            if value > 0.0 { least = least.max(end) } else { most = most.min(-end) }
        }
        let part = chart.map.columns.get(column)?.parts.iter().find(|p| is_alone || p.series == series)?;
        (part.base, least, most)
    };
    let least = (least * per_step - 1e-6).ceil() / per_step + 0.0;
    let most = (most * per_step + 1e-6).floor() / per_step + 0.0;
    if most <= least {
        return None;
    }
    let span_pt = if geo.is_h { geo.plot.width } else { geo.plot.height };
    if !(span_pt.is_finite() && span_pt > 0.0) {
        return None;
    }
    let slide_span = geo.on_slide(geo.scale.max) - geo.on_slide(geo.scale.min);
    if !(slide_span.is_finite() && slide_span != 0.0) {
        return None;
    }
    let [zero, bottom, top] = [0.0, least, most].map(|v| geo.on_slide(foot + v));
    let per_pt = (geo.scale.max - geo.scale.min) / slide_span;
    if !per_pt.is_finite() {
        return None;
    }
    // Far enough apart for their texts, and never less than a step.
    let room = per_pt.abs() * if geo.is_h { 44.0 } else { 14.0 };
    let ticks_step = nice_ticks(0.0, room.max(1.0 / per_step), 2).2;
    let apart = ticks_step.get(1).copied().filter(|a| a.is_finite() && *a > 0.0).unwrap_or(1.0 / per_step);
    let ticks = ((least / apart - 1e-6).ceil() as i64..=(most / apart + 1e-6).floor() as i64).map(|i| (i as f64 * apart * per_step).round() / per_step);
    let (prefix, suffix) = model.around_numbers();
    Some(Reach {
        zero,
        per_pt,
        top,
        bottom,
        most,
        least,
        ticks: ticks.map(|v| (v, model.format_value(v))).collect(),
        step: 1.0 / per_step,
        decimals: model.decimals,
        prefix,
        suffix,
        decimal_comma: model.decimal_comma,
        is_h: geo.is_h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decorations::{self, follow_sheet, DecorationKind};
    use crate::sequence::tests::ALL_KINDS;
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, CompiledShape, LabelContentMode, SequenceChartKind};
    use crate::style::Look;
    use cc_ooxml::persistence::RectPtBaseline;
    use std::collections::BTreeMap;
    use SequenceChartKind::*;

    const PULLED: [SequenceChartKind; 8] = [StackedColumn, StackedBar, ClusteredColumn, ClusteredBar, Line, Combo, Waterfall, WaterfallBar];

    fn compile(model: &SequenceChartModel, data: &SequenceData) -> CompiledSequenceChart {
        compile_sequence_chart(model, data, None)
    }

    /// The charts of one kind: of an older deck, in two looks and sizes, with every arrow and line, and turned over.
    fn charts(kind: SequenceChartKind) -> Vec<(String, SequenceChartModel, SequenceData)> {
        let bounds = RectPtBaseline { left: 36.0, top: 96.0, width: 560.0, height: 360.0 };
        let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
        let old = SequenceChartModel::new("c", kind, bounds);
        let mut house = old.clone();
        house.start_in(Look::HOUSE);
        let mut full = SequenceChartModel { label_pt: Some(12.0), label_content: LabelContentMode::Both, ..old.clone() };
        full.change_look(Look::SLATE);
        let map = compile(&full, &data).map;
        for deco in decorations::KINDS.into_iter().filter(|deco| *deco != "axis_break") {
            decorations::add(&mut full, &map, deco, None);
        }
        let turned = SequenceChartModel { upside_down: true, ..house.clone() };
        let mut reversed = house.clone();
        reversed.value_axis.reversed = true;
        // Thin parts in the last column have their numbers beside it.
        let mut thin = data.clone();
        for series in thin.series.iter_mut().skip(1) {
            series.values.last_mut().into_iter().for_each(|v| *v /= 12.0);
        }
        // Every other series below zero.
        let mut below = data.clone();
        below.series.iter_mut().skip(1).step_by(2).flat_map(|s| &mut s.values).for_each(|v| *v = -*v);
        let all = [("old", old, &data), ("house", house.clone(), &data), ("full", full, &data), ("turned", turned, &data), ("thin", house.clone(), &thin), ("reversed", reversed, &data), ("below zero", house, &below)];
        all.map(|(name, model, data)| (format!("{kind:?} {name}"), model, data.clone())).into()
    }

    /// Every number of these charts that can be pulled.
    fn pulls(kinds: &[SequenceChartKind]) -> Vec<(String, SequenceChartModel, SequenceData, (usize, usize), Reach)> {
        let mut all = Vec::new();
        for (name, model, data) in kinds.iter().flat_map(|kind| charts(*kind)) {
            let chart = compile(&model, &data);
            let before = all.len();
            for (s, c) in (0..data.series.len()).flat_map(|s| (0..data.categories.len()).map(move |c| (s, c))) {
                if let Some(reach) = reach(&model, &data, &chart, s, c) {
                    all.push((format!("{name} s{s} c{c}"), model.clone(), data.clone(), (s, c), reach));
                }
            }
            assert!(all.len() > before, "{name}: nothing can be pulled");
        }
        all
    }

    /// The chart after a pull, with its scale held.
    fn pulled(model: &SequenceChartModel, data: &SequenceData, (s, c): (usize, usize), value: f64) -> (SequenceChartModel, SequenceData, CompiledSequenceChart) {
        let mut model = SequenceChartModel { held_axis: compile(model, data).map.held, ..model.clone() };
        let mut data = data.clone();
        data.series[s].values[c] = value;
        model = serde_json::from_value(serde_json::to_value(&model).unwrap()).unwrap();
        let chart = compile(&model, &data);
        (model, data, chart)
    }

    fn axis(chart: &CompiledSequenceChart) -> (f64, f64, &[f64], RectPtBaseline) {
        (chart.axis_min, chart.axis_max, &chart.axis_ticks, chart.plot_rect_pt)
    }

    fn shapes(chart: &CompiledSequenceChart) -> BTreeMap<&str, &CompiledShape> {
        chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes).map(|s| (s.cc_shape_id.strip_prefix("c_").unwrap(), s)).collect()
    }

    #[test]
    fn a_largest_value_set_by_hand_is_as_far_as_a_pull_goes() {
        let (_, mut model, data) = charts(ClusteredColumn).swap_remove(1);
        let top = compile(&model, &data).axis_max * 2.0;
        model.value_axis.max = Some(top);
        let chart = compile(&model, &data);
        assert_eq!(reach(&model, &data, &chart, 0, 0).unwrap().most, top);
        // With the foot cut off, a pull would have nothing to stand on.
        decorations::add(&mut model, &chart.map, "axis_break", None);
        model.value_axis.min = Some(top / 4.0);
        assert!(reach(&model, &data, &compile(&model, &data), 0, 0).is_none());
    }

    #[test]
    fn a_held_scale_stays() {
        for (what, model, data, at, reach) in pulls(&PULLED) {
            let before = compile(&model, &data);
            let held = SequenceChartModel { held_axis: before.map.held, ..model.clone() };
            assert!(held.held_axis.is_some(), "{what}");
            assert_eq!(shapes(&compile(&held, &data)), shapes(&before), "{what}: holding alone changes nothing");
            for value in [reach.least, reach.most, (reach.least + reach.most) / 2.0] {
                let (once, new, after) = pulled(&model, &data, at, value);
                assert_eq!(axis(&after), axis(&before), "{what} to {value}");
                // Back again, by a second pull.
                let (_, _, back) = pulled(&once, &new, at, data.series[at.0].values[at.1]);
                assert_eq!(shapes(&back), shapes(&before), "{what} to {value} and back");
            }
        }
    }

    #[test]
    fn numbers_that_no_longer_fit_and_any_other_change_give_a_new_scale() {
        for (what, model, data, at, reach) in pulls(&PULLED) {
            let (held, small, _) = pulled(&model, &data, at, reach.least);
            let mut large = small.clone();
            large.series[at.0].values[at.1] = if data.series[at.0].values[at.1] < 0.0 { reach.least * 10.0 - 1.0 } else { reach.most * 10.0 + 1.0 };
            assert_eq!(shapes(&compile(&held, &large)), shapes(&compile(&model, &large)), "{what}: too large");
            // The sheet or an update from Excel.
            let mut typed = held.clone();
            follow_sheet(&mut typed, &small, &large);
            assert_eq!(typed.held_axis, None, "{what}: typed");
            let mut renamed = small.clone();
            renamed.series[0].name = "Another name".into();
            let mut same = held.clone();
            follow_sheet(&mut same, &small, &renamed);
            assert_eq!(same.held_axis, held.held_axis, "{what}: a name is no number");
        }
    }

    /// What moves with this number, by the names of the shapes. A waterfall stands on every step before it.
    fn moves_with(kind: SequenceChartKind, data: &SequenceData, (s, c): (usize, usize), id: &str) -> bool {
        let last = data.categories.len() - 1;
        let own = |c: usize| (0..data.series.len()).any(|s| [format!("fb_s{s}_c{c}"), format!("lbl_s{s}_c{c}"), format!("lbl_s{s}_c{c}_leader")].contains(&id.to_string())) || id == format!("tot_{c}") || id == format!("fb_tot_c{c}");
        let names = c == last && id.starts_with("ser_");
        match kind {
            StackedColumn | StackedBar => own(c) || names,
            Waterfall | WaterfallBar => {
                let states = |k: usize| data.totals[k] && data.series.iter().any(|s| s.values[k] != 0.0);
                let end = (c + 1..=last).find(|k| states(*k)).unwrap_or(last + 1);
                // Without a second part in its column, the names of the parts have nothing to explain.
                let is_split = data.series.iter().filter(|s| s.values[c] != 0.0).count() > 1;
                (c..end).any(own) || (c + 1..end).any(|k| id == format!("fb_link_{k}")) || is_split && (id.starts_with("ser_") || id.starts_with("fb_key_"))
            }
            _ => {
                let line = [format!("fb_mk_s{s}_{c}"), format!("fb_line_s{s}_{c}"), c.checked_sub(1).map_or_else(String::new, |c| format!("fb_line_s{s}_{c}"))];
                let is_line = kind == Line || (kind == Combo && s + 1 == data.series.len());
                id == format!("fb_s{s}_c{c}") || id == format!("lbl_s{s}_c{c}") || is_line && (line.contains(&id.to_string()) || names || own(c) && id.starts_with("lbl_"))
            }
        }
    }

    #[test]
    fn other_bars_do_not_move() {
        for (what, model, data, at, reach) in pulls(&PULLED) {
            let before = compile(&model, &data);
            // Growth and difference are worked out from the numbers. A line at a value and a bracket are not.
            let follows: Vec<String> = model.decorations.iter().filter(|d| matches!(d.kind, DecorationKind::Cagr { .. } | DecorationKind::Difference { .. } | DecorationKind::SeriesBracket { .. })).map(|d| format!("deco_{}_", d.id)).collect();
            for value in [reach.least, reach.most] {
                let (_, _, after) = pulled(&model, &data, at, value);
                let (was, is) = (shapes(&before), shapes(&after));
                // The middle of what is drawn: the number of a line gets a plain ground where the line runs through it.
                let place = |s: &CompiledShape| {
                    let b = s.bounds_pt;
                    let [x, y] = [b.left + b.width / 2.0, b.top + b.height / 2.0].map(|v| (v * 1e6).round());
                    (x, y, s.points.clone(), s.line_endpoints)
                };
                for (id, shape) in &was {
                    let is_free = moves_with(model.kind, &data, at, id) || follows.iter().any(|deco| id.starts_with(deco));
                    // The names beside the last column make room for the line at a value, and it for them.
                    let is_beside = at.1 + 1 == data.categories.len() && id.starts_with("deco_") && id.ends_with("_txt");
                    if !is_free && !is_beside {
                        let now = is.get(id).unwrap_or_else(|| panic!("{what} to {value}: {id} is gone"));
                        assert_eq!(place(now), place(shape), "{what} to {value}: {id}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_parts_under_the_pulled_one_stay() {
        for (what, model, data, at, reach) in pulls(&[StackedColumn, StackedBar]) {
            let before = compile(&model, &data);
            let (_, _, after) = pulled(&model, &data, at, reach.least);
            let parts = |chart: &CompiledSequenceChart| chart.map.columns[at.1].parts.iter().map(|p| (p.series, p.base, p.tip)).collect::<Vec<_>>();
            let (was, is) = (parts(&before), parts(&after));
            let own = was.iter().find(|p| p.0 == at.0).unwrap();
            let is_other_side = |p: &(usize, f64, f64)| (p.2 >= p.1) != (own.2 >= own.1);
            for part in was.iter().filter(|p| p.2.abs() <= own.1.abs() || is_other_side(p)) {
                assert!(is.contains(part), "{what}: {part:?} is not in {is:?}");
            }
        }
    }

    #[test]
    fn the_bar_ends_where_the_hand_is() {
        for (what, model, data, at, reach) in pulls(&PULLED) {
            let mut values = vec![data.series[at.0].values[at.1], reach.least, reach.most];
            values.extend(reach.ticks.iter().map(|tick| tick.0));
            for value in values.into_iter().filter(|v| *v != 0.0) {
                let (_, _, chart) = pulled(&model, &data, at, value);
                let all = shapes(&chart);
                let hand = reach.zero + value / reach.per_pt;
                let name = |kind: &str, c: &str| format!("{kind}_s{}_{c}{}", at.0, at.1);
                let ends = match (all.get(name("fb", "c").as_str()), all.get(name("fb_mk", "").as_str())) {
                    (Some(bar), _) => {
                        let b = bar.bounds_pt;
                        if reach.is_h { [b.left, b.left + b.width] } else { [b.top, b.top + b.height] }
                    }
                    (_, Some(dot)) => [dot.anchor_pt.unwrap().1; 2],
                    _ => panic!("{what}: no shape"),
                };
                let is_bar = ends[0] != ends[1];
                assert!(ends.iter().any(|end| (end - hand).abs() < 0.51), "{what} at {value}: {ends:?}, the hand is at {hand}");
                assert!(!is_bar || ends.iter().any(|end| (end - reach.zero).abs() < 0.51), "{what} at {value}: {ends:?}, the foot is at {}", reach.zero);
            }
            assert!((reach.zero + reach.most / reach.per_pt - reach.top).abs() < 1e-6 && (reach.zero + reach.least / reach.per_pt - reach.bottom).abs() < 1e-6, "{what}");
        }
    }

    #[test]
    fn the_bar_stops_at_the_top() {
        for (what, model, data, at, reach) in pulls(&PULLED) {
            let before = compile(&model, &data);
            let value = data.series[at.0].values[at.1];
            assert!(reach.least <= value + reach.step && value <= reach.most + reach.step, "{what}: {value} is not in {reach:?}");
            // One step further the scale would change, or the part would change sides.
            for (end, step) in [(reach.most, reach.step), (reach.least, -reach.step)] {
                let (_, _, after) = pulled(&model, &data, at, end + step);
                assert!(axis(&after).1 != axis(&before).1 || axis(&after).0 != axis(&before).0 || end.abs() <= reach.step, "{what}: {end} is not the end");
            }
            let plot = before.plot_rect_pt;
            let (low, high) = if reach.is_h { (plot.left, plot.left + plot.width) } else { (plot.top, plot.top + plot.height) };
            let is_turned = model.upside_down && model.can_turn_over();
            assert!(is_turned || [reach.top, reach.bottom, reach.zero].iter().all(|at| (low - 0.01..=high + 0.01).contains(at)), "{what}: {reach:?} in {plot:?}");
        }
    }

    #[test]
    fn a_part_of_a_stack_stays_on_its_side() {
        let (_, model, data) = charts(StackedColumn).pop().unwrap();
        let chart = compile(&model, &data);
        let up = reach(&model, &data, &chart, 0, 1).unwrap();
        let down = reach(&model, &data, &chart, 1, 1).unwrap();
        assert_eq!((up.least, down.most), (0.0, 0.0));
        assert!(up.most > 0.0 && down.least < 0.0);
        // The only step of a waterfall can turn from a gain to a loss.
        let (_, model, data) = charts(Waterfall).swap_remove(1);
        let chart = compile(&model, &data);
        assert!(reach(&model, &data, &chart, 0, 2).unwrap().least < 0.0, "Price");
        assert_eq!(reach(&model, &data, &chart, 1, 1).unwrap().least, 0.0, "a part of Volume");
        assert_eq!(reach(&model, &data, &chart, 0, 0).unwrap().least, 1.0, "at 0 a total would show the level before it");
    }

    #[test]
    fn the_step_is_what_the_chart_shows() {
        for (kind, decimals, step) in PULLED.into_iter().flat_map(|kind| [(kind, 0, 1.0), (kind, 1, 0.1), (kind, 2, 0.01)]) {
            let (_, model, data) = charts(kind).swap_remove(1);
            let model = SequenceChartModel { decimals, decimal_comma: true, prefix: "€".into(), suffix: " m".into(), ..model };
            let reach = reach(&model, &data, &compile(&model, &data), 0, 1).unwrap();
            assert_eq!((reach.decimals, reach.step), (decimals, step), "{kind:?}");
            assert_eq!((reach.prefix.as_str(), reach.suffix.as_str(), reach.decimal_comma), ("€", " m", true), "{kind:?}");
            assert!((1..=30).contains(&reach.ticks.len()), "{kind:?}: {:?}", reach.ticks);
            for (value, text) in &reach.ticks {
                assert_eq!(*text, model.format_value(*value), "{kind:?}");
                assert!((value / step - (value / step).round()).abs() < 1e-6, "{kind:?}: {value} is no step");
                assert!((reach.least..=reach.most).contains(value), "{kind:?}: {value}");
            }
        }
        // Small numbers: never two marks with the same text.
        let (_, model, mut data) = charts(ClusteredColumn).swap_remove(1);
        data.series.iter_mut().flat_map(|s| &mut s.values).for_each(|v| *v /= 200.0);
        let small = reach(&model, &data, &compile(&model, &data), 0, 1).unwrap();
        let texts: std::collections::BTreeSet<&String> = small.ticks.iter().map(|tick| &tick.1).collect();
        assert_eq!(texts.len(), small.ticks.len(), "{:?}", small.ticks);
    }

    #[test]
    fn no_pull_for_these_kinds() {
        for kind in ALL_KINDS.into_iter().filter(|kind| !PULLED.contains(kind)) {
            for (what, model, data) in charts(kind) {
                let chart = compile(&model, &data);
                let any = (0..9).flat_map(|s| (0..9).map(move |c| (s, c))).find_map(|(s, c)| reach(&model, &data, &chart, s, c));
                assert_eq!(any, None, "{what}");
            }
        }
        // A broken axis has two scales.
        let (_, mut model, data) = charts(StackedColumn).swap_remove(1);
        assert!(reach(&model, &data, &compile(&model, &data), 0, 1).is_some());
        let map = compile(&model, &data).map;
        decorations::add(&mut model, &map, "axis_break", None);
        assert_eq!(reach(&model, &data, &compile(&model, &data), 0, 1), None);
        // Nothing to hold: a total that is worked out, and a part of a stack with no height.
        let (_, model, mut data) = charts(Waterfall).swap_remove(1);
        assert_eq!(reach(&model, &data, &compile(&model, &data), 0, 5), None);
        data.series[0].values[2] = 0.0;
        assert_eq!(reach(&model, &data, &compile(&model, &data), 0, 2), None);
    }

    /// Its drawing is compared with `charts-drawn.txt` in `charts_without_a_style_are_drawn_as_before`.
    #[test]
    fn an_old_chart_is_drawn_as_before() {
        for (what, model, data) in ALL_KINDS.into_iter().flat_map(charts) {
            let stored = serde_json::to_value(&model).unwrap();
            assert!(stored.get("held_axis").is_none(), "{what}: an older version must read it");
            assert_eq!(serde_json::from_value::<SequenceChartModel>(stored).unwrap().held_axis, None, "{what}");
            // Nor does a scale that is far too large for its numbers stay when it holds nothing any more.
            let lost = SequenceChartModel { held_axis: Some(HeldAxis { low: 0.0, high: 1e-9, beside: Some(80.0) }), ..model.clone() };
            assert_eq!(shapes(&compile(&lost, &data)), shapes(&compile(&model, &data)), "{what}");
        }
    }

    #[test]
    fn zero_sized_plot_reach_returns_none() {
        let (_, model, data) = charts(ClusteredColumn).swap_remove(1);
        let mut chart = compile(&model, &data);
        chart.map.geo.plot.height = 0.0;
        assert_eq!(reach(&model, &data, &chart, 0, 0), None);
    }
}
