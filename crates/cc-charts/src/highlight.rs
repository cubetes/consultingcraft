//! One series or one column in the accent color of the theme, everything else in calm greys.

use crate::decorations::moved_to;
use crate::palette::{contrast_ratio, pick_contrast_text_rgb, readable_on, TEXT_LIGHT_RGB};
use crate::sequence::{compile_sequence_chart, SequenceChartKind, SequenceChartModel, SequenceData, PART_DOWN, PART_OTHER, PART_UP};
use crate::style::mix;
use crate::tint::looks_like;
use crate::{gantt, scatter};
use serde::{Deserialize, Serialize};

/// What is highlighted. A series is a row of the sheet's numbers, a slice, a group of points, or `ITEM + row` in a plan;
/// a column of a scatter is one point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Highlight {
    Series(usize),
    Column(usize),
}

impl SequenceChartModel {
    /// The color of a part in one column, or in the key of the chart with no column.
    pub(crate) fn fill(&self, part: usize, column: Option<usize>, is_loss: bool) -> u32 {
        let Some(h) = self.highlight else { return self.part_color(part) };
        let (style, ground) = (self.style(), self.ground());
        let is_loss = self.kind.is_waterfall() && (is_loss || part == PART_DOWN);
        if !self.is_lit(part, column) {
            return readable(if is_loss { mix(ground, style.loss, [55, 35][part % 2]) } else { mix(ground, style.ink, [34, 14, 42, 22][part % 4]) });
        }
        if is_loss {
            // Where a theme shows losses in a quiet color, the highlighted one would be lost among the greys.
            let rgb = [16, 8, 0].map(|s| style.loss >> s & 0xFF);
            return if rgb.iter().max() >= rgb.iter().min().map(|low| low + 80).as_ref() { style.loss } else { style.ink };
        }
        // Where the accent is as red as a loss, a gain must not look like one.
        let apart: u32 = [16, 8, 0].iter().map(|s| (style.accent >> s & 0xFF).abs_diff(style.loss >> s & 0xFF)).sum();
        let accent = if self.kind.is_waterfall() && apart < 100 { style.ink } else { style.accent };
        // A column on its own: its series must still be told apart.
        let is_series = part < PART_UP || part == PART_OTHER;
        let paler = if matches!(h, Highlight::Column(_)) && !self.kind.is_xy() && is_series { [0, 40, 64, 16][part % 4] } else { 0 };
        readable(mix(accent, ground, paler))
    }

    /// The color of what is small or thin: lines, dots and points. Its greys are darker than those of columns, so that it is still seen.
    pub(crate) fn mark_rgb(&self, part: usize, column: Option<usize>) -> u32 {
        match self.highlight {
            None => self.part_color(part),
            Some(_) if self.is_lit(part, column) => self.style().accent,
            Some(_) => mix(self.ground(), self.style().ink, [55, 36, 46][part % 3]),
        }
    }

    pub(crate) fn is_lit(&self, part: usize, column: Option<usize>) -> bool {
        self.highlight.is_some_and(|h| match h {
            Highlight::Series(s) => s == part,
            Highlight::Column(c) => column == Some(c),
        })
    }

    /// The text that belongs to a part but does not stand on it, in the color of the part where that is highlighted.
    pub(crate) fn lit_text(&self, part: usize, column: Option<usize>, is_loss: bool) -> Option<u32> {
        self.is_lit(part, column).then(|| readable_on(self.fill(part, column, is_loss), self.ground()))
    }

    /// The name of a series: with a highlighted series, that one in the accent color and the others soft.
    pub(crate) fn name_rgb(&self, part: usize, usual: u32) -> u32 {
        match self.highlight {
            Some(Highlight::Series(lit)) if lit == part => readable_on(self.fill(part, None, false), self.ground()),
            Some(Highlight::Series(_)) => self.style().soft,
            // Charts from before the themes write names in the color of the series, and pale grey cannot be read.
            Some(_) if self.look.is_none() => self.style().soft,
            _ => usual,
        }
    }
}

/// The next highlight after a click on the shape `shape_id` of the chart, whose series tag is `series`, and what to tell the user.
/// First the series of what was clicked, then its column, then nothing. `before` is the series tag of the part clicked last time:
/// with a column highlighted, a click on another series starts anew.
pub fn click(model: &SequenceChartModel, data: &SequenceData, shape_id: &str, series: Option<usize>, before: Option<usize>) -> Result<(Option<Highlight>, String), &'static str> {
    // A slice has no column, and lines and areas show none.
    let column = column_of(model, shape_id).filter(|_| has_columns(model));
    let groups = if model.kind.is_xy() { scatter::groups(model, data) } else { Vec::new() };
    let count = if model.kind.is_xy() { groups.len() } else { data.series.len() };
    let tag = series;
    // The gains, losses and totals of a waterfall are no series, and its series light next to nothing. With only one series, its column says more.
    // The colors in the legend of a map are no rows.
    let is_map = model.kind == SequenceChartKind::Map;
    let series = series.filter(|&s| !model.kind.is_waterfall() && !(PART_UP..PART_OTHER).contains(&s) && !(is_map && s >= PART_UP) && (column.is_none() || count > 1));
    let steps: Vec<Highlight> = [series.map(Highlight::Series), column.map(Highlight::Column)]
        .into_iter()
        .flatten()
        .collect();
    if steps.is_empty() {
        return match model.highlight {
            Some(_) => Ok((None, REMOVED.into())),
            None if is_map => Err("Click a country or a region on the map first."),
            None => Err("Click a column, a slice or a line in the chart first."),
        };
    }
    let at = steps.iter().position(|step| model.highlight == Some(*step)).filter(|&i| i == 0 || before.is_none() || before == tag);
    let next = at.map_or(0, |i| i + 1);
    let Some(&step) = steps.get(next) else { return Ok((None, REMOVED.into())) };
    let name = |h: Highlight| name_of(model, data, &groups, h);
    let then = match steps.get(next + 1) {
        Some(&after) => format!("for {} instead", name(after)),
        None => "to take it away".into(),
    };
    Ok((Some(step), format!("Highlighted: {}. Click Highlight again {then}.", name(step))))
}

impl SequenceChartModel {
    /// Takes the highlight away when its series is not drawn any more, as with a slice that went into "Other".
    pub fn drop_lost_highlight(&mut self, data: &SequenceData) {
        let Some(Highlight::Series(s)) = self.highlight else { return };
        if !compile_sequence_chart(self, data, None).fallback_geometry_shapes.iter().any(|shape| shape.series_idx == Some(s)) {
            self.highlight = None;
        }
    }
}

impl SequenceChartModel {
    /// The other series this one could be taken for. Bars of a plan and areas of a map may be alike, and gain, loss and total have no name.
    pub fn looks_like(&self, data: &SequenceData, part: usize) -> Option<String> {
        if matches!(self.kind, SequenceChartKind::Gantt | SequenceChartKind::Map) || part >= PART_UP {
            return None;
        }
        let groups = if self.kind.is_xy() { scatter::groups(self, data) } else { Vec::new() };
        let count = if self.kind.is_xy() { groups.len() } else { data.series.len() };
        let others: Vec<_> = (0..count).filter(|s| *s != part).map(|s| (name_of(self, data, &groups, Highlight::Series(s)), self.part_color(s))).collect();
        looks_like(self.part_color(part), &others).map(String::from)
    }
}

/// Some shades are too middling for white and for dark numbers; those are deepened a little.
pub(crate) fn readable(rgb: u32) -> u32 {
    if contrast_ratio(rgb, pick_contrast_text_rgb(rgb)) >= 4.5 { rgb } else { readable_on(rgb, TEXT_LIGHT_RGB) }
}

const REMOVED: &str = "Highlight removed.";

fn has_columns(model: &SequenceChartModel) -> bool {
    use SequenceChartKind::{Area, Doughnut, Gantt, Line, Map, Pie};
    !matches!(model.kind, Area | Doughnut | Gantt | Line | Map | Pie)
}

fn column_of(model: &SequenceChartModel, shape_id: &str) -> Option<usize> {
    let rest = shape_id.strip_prefix(model.chart_id.as_str())?.strip_prefix('_')?;
    let after = |prefix: &str| rest.strip_prefix(prefix);
    let number = if model.kind.is_xy() {
        after("fb_p").or_else(|| after("lbl_p"))?
    } else if let Some(n) = after("cat_").or_else(|| after("tot_")) {
        n
    } else if let Some(marker) = after("fb_mk_") {
        marker.rsplit_once('_')?.1
    } else {
        rest.rsplit_once("_c")?.1
    };
    number.parse().ok()
}

fn name_of(model: &SequenceChartModel, data: &SequenceData, groups: &[String], h: Highlight) -> String {
    let text = |row: usize, col: usize| data.rows.get(row).and_then(|r| r.get(col)).map(|v| v.display_string(None).trim().to_string());
    let (name, unnamed) = match h {
        Highlight::Series(s) if model.kind == SequenceChartKind::Gantt => (s.checked_sub(gantt::ITEM).and_then(|r| gantt::name_of(data, r)), "this item"),
        Highlight::Series(PART_OTHER) => (Some("Other".into()), "Other"),
        Highlight::Series(s) if model.kind.is_xy() => (groups.get(s).cloned(), "this series"),
        Highlight::Series(s) => (data.series.get(s).map(|s| s.name.clone()), "this series"),
        Highlight::Column(row) if model.kind.is_xy() => (text(row + 1, 0), "this point"),
        Highlight::Column(c) => (data.categories.get(c).cloned(), "this column"),
    };
    name.filter(|n| !n.is_empty()).unwrap_or_else(|| unnamed.into())
}

/// Keeps the highlight on its own series and column when the sheet changes shape, by their names.
pub(crate) fn follow_sheet(model: &mut SequenceChartModel, old: &SequenceData, new: &SequenceData) {
    let Some(h) = model.highlight else { return };
    let names = |d: &SequenceData| -> (Vec<String>, Vec<String>) {
        if model.kind.is_xy() {
            let points = d.rows.iter().skip(1).map(|r| r.first().map_or_else(String::new, |v| v.display_string(None))).collect();
            (scatter::groups(model, d), points)
        } else {
            (d.series.iter().map(|s| s.name.clone()).collect(), d.categories.clone())
        }
    };
    let (old, new) = (names(old), names(new));
    // In a transposed sheet the series are the columns and the columns the series.
    let turned = |own: &[String], now: &[String], other: &[String], at: usize| {
        let name = own.get(at).filter(|name| !model.kind.is_xy() && !now.contains(name))?;
        other.iter().position(|n| n == name)
    };
    // What was deleted takes its highlight with it.
    model.highlight = match h {
        Highlight::Series(s) if s >= PART_UP => Some(h),
        Highlight::Series(s) => match turned(&old.0, &new.0, &new.1, s) {
            Some(c) => has_columns(model).then_some(Highlight::Column(c)),
            None => moved_to(&old.0, &new.0, s).map(Highlight::Series),
        },
        Highlight::Column(c) => turned(&old.1, &new.1, &new.0, c).map(Highlight::Series).or_else(|| moved_to(&old.1, &new.1, c).map(Highlight::Column)),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gantt::ITEM;
    use crate::sequence::tests::ALL_KINDS;
    use crate::sequence::*;
    use crate::style::Look;
    use cc_ooxml::persistence::RectPtBaseline;
    use Highlight::{Column, Series};
    use SequenceChartKind::*;

    fn chart(kind: SequenceChartKind, look: Option<Look>) -> (SequenceChartModel, SequenceData) {
        let mut m = SequenceChartModel::new("c", kind, RectPtBaseline { left: 40.0, top: 100.0, width: 440.0, height: 300.0 });
        if let Some(look) = look {
            m.start_in(look);
        }
        (m, extract_series_from_datasheet(&starter_datasheet("s", kind)))
    }

    fn lit(m: &SequenceChartModel, highlight: Highlight) -> SequenceChartModel {
        SequenceChartModel { highlight: Some(highlight), ..m.clone() }
    }

    fn fill(c: &CompiledSequenceChart, id: &str) -> u32 {
        let all = c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes);
        all.clone().find(|s| s.cc_shape_id == id).unwrap_or_else(|| panic!("no {id}")).fill_rgb.unwrap()
    }

    fn accent(m: &SequenceChartModel) -> u32 {
        m.style().accent
    }

    fn is_grey(m: &SequenceChartModel, rgb: u32) -> bool {
        let (ground, ink) = (m.ground(), m.style().ink);
        (10..=60).any(|pct| crate::style::mix(ground, ink, pct) == rgb)
    }

    const LOOKS: [Option<Look>; 7] = [None, Some(Look::HOUSE), Some(Look::DEEP_BLUE), Some(Look::FOREST), Some(Look::CRIMSON), Some(Look::GARNET), Some(Look::SLATE)];

    #[test]
    fn a_highlighted_series_or_column_has_the_accent_and_the_rest_is_grey_in_every_theme() {
        for look in LOOKS {
            let (m, data) = chart(StackedColumn, look);
            let at = |m: &SequenceChartModel, id: &str| fill(&compile_sequence_chart(m, &data, None), id);
            let series = lit(&m, Series(1));
            assert_eq!(at(&series, "c_fb_s1_c0"), accent(&m), "{look:?}");
            assert!([0, 2, 3].iter().all(|s| is_grey(&m, at(&series, &format!("c_fb_s{s}_c0")))), "{look:?}");
            let column = lit(&m, Column(1));
            assert_eq!(at(&column, "c_fb_s0_c1"), accent(&m), "{look:?}");
            assert!(!is_grey(&m, at(&column, "c_fb_s2_c1")) && is_grey(&m, at(&column, "c_fb_s0_c0")), "{look:?}");
        }
    }

    #[test]
    fn neighbors_in_a_greyed_column_can_be_told_apart() {
        for look in LOOKS {
            let (m, data) = chart(StackedColumn, look);
            let c = compile_sequence_chart(&lit(&m, Column(1)), &data, None);
            for column in [0, 1] {
                let colors: Vec<u32> = (0..4).map(|s| fill(&c, &format!("c_fb_s{s}_c{column}"))).collect();
                for pair in colors.windows(2) {
                    assert!(contrast_ratio(pair[0], pair[1]) >= 1.3, "{look:?} column {column}: {:06X} and {:06X}", pair[0], pair[1]);
                }
            }
        }
    }

    /// Every highlight that fits a kind of chart.
    fn highlights(kind: SequenceChartKind) -> Vec<Highlight> {
        match kind {
            Gantt => vec![Series(ITEM + 2)],
            Pie | Doughnut | Line | Area | Map => vec![Series(1)],
            Scatter | Bubble => vec![Series(0), Column(2)],
            _ => vec![Series(1), Column(1), Column(2)],
        }
    }

    #[test]
    fn every_label_can_still_be_read_on_its_fill_with_a_highlight() {
        for (look, kind) in LOOKS.into_iter().flat_map(|l| ALL_KINDS.map(|k| (l, k))) {
            for highlight in highlights(kind) {
                let (m, data) = chart(kind, look);
                let m = lit(&m, highlight);
                let c = compile_sequence_chart(&m, &data, None);
                let areas: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.fill_rgb.is_some()).collect();
                // Bands and slices are no boxes: what lies under their numbers is checked by eye.
                if areas.iter().any(|a| !a.points.is_empty() && kind == Area || a.arc.is_some() || !a.rings.is_empty()) {
                    continue;
                }
                for text in c.overlay_shapes.iter().filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())) {
                    let b = text.bounds_pt;
                    let mid = (b.left + b.width / 2.0, b.top + b.height / 2.0);
                    let is_under = |b: RectPtBaseline| b.left < mid.0 && mid.0 < b.left + b.width && b.top < mid.1 && mid.1 < b.top + b.height;
                    let ground = text.fill_rgb.or_else(|| areas.iter().rev().find(|a| is_under(a.bounds_pt))?.fill_rgb).unwrap_or(m.ground());
                    let ratio = contrast_ratio(text.text_rgb.unwrap(), ground);
                    // Charts from before the themes write their series names in the color itself.
                    let least = if look.is_none() { 3.9 } else { 4.4 };
                    assert!(ratio >= least, "{look:?} {kind:?} {highlight:?}: {:?} ({}) on {ground:06X} has {ratio:.1}", text.text, text.role);
                }
            }
        }
    }

    #[test]
    fn losses_in_a_waterfall_stay_red_and_the_highlighted_bar_stands_out() {
        for look in LOOKS {
            let (m, data) = chart(Waterfall, look);
            let plain = compile_sequence_chart(&m, &data, None);
            let bars: Vec<(String, u32)> = plain.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").map(|s| (s.cc_shape_id.clone(), s.fill_rgb.unwrap())).collect();
            let loss = m.style().loss;
            let losses: Vec<&String> = bars.iter().filter(|b| b.1 == loss).map(|b| &b.0).collect();
            assert!(losses.len() > 1, "{look:?}");
            let column = |id: &str| id.rsplit_once("_c").unwrap().1.parse::<usize>().unwrap();
            let on_loss = compile_sequence_chart(&lit(&m, Column(column(losses[0]))), &data, None);
            // In two themes losses are a quiet grey, which would not stand out.
            let is_quiet = [Some(Look::DEEP_BLUE), Some(Look::GARNET)].contains(&look);
            assert_eq!(fill(&on_loss, losses[0]), if is_quiet { m.style().ink } else { loss }, "{look:?}");
            let calm = fill(&on_loss, losses[1]);
            let red = |rgb: u32| (rgb >> 16 & 0xFF) as i32 - (rgb & 0xFF) as i32;
            // Some themes show losses without red; those stay apart from the greys by how light they are.
            assert!(calm != loss && !is_grey(&m, calm) && (red(loss) < 80 || red(calm) > 20), "{look:?}: {calm:06X}");
            for other in ["c_fb_s0_c1", "c_fb_tot_c0"].into_iter().filter(|id| bars.iter().any(|b| b.0 == *id)) {
                let grey = fill(&on_loss, other);
                assert!(contrast_ratio(calm, grey) >= 1.2, "{look:?}: a loss {calm:06X} looks like the rest, {grey:06X}");
            }
            let on_gain = compile_sequence_chart(&lit(&m, Column(1)), &data, None);
            let gain = fill(&on_gain, "c_fb_s0_c1");
            let apart = |a: u32, b: u32| [16, 8, 0].iter().map(|s| (a >> s & 0xFF).abs_diff(b >> s & 0xFF)).sum::<u32>();
            assert!(apart(gain, loss) > 100, "{look:?}: a highlighted gain looks like a loss, {gain:06X}");
            assert!(look == Some(Look::CRIMSON) || gain == accent(&m), "{look:?}");
        }
    }

    #[test]
    fn colors_picked_by_hand_are_kept_and_come_back_and_a_new_pick_ends_the_highlight() {
        for look in LOOKS {
            let (mut m, data) = chart(StackedColumn, look);
            m.set_part_color(2, 0x123456);
            let before = compile_sequence_chart(&m, &data, None);
            let grey = lit(&m, Series(1));
            assert!(is_grey(&m, fill(&compile_sequence_chart(&grey, &data, None), "c_fb_s2_c0")));
            assert_eq!(compile_sequence_chart(&SequenceChartModel { highlight: None, ..grey.clone() }, &data, None), before);
            let mut picked = grey;
            picked.set_part_color(0, 0x654321);
            assert_eq!((picked.highlight, picked.part_color(2)), (None, 0x123456));
        }
    }

    #[test]
    fn the_name_of_a_highlighted_series_stands_at_the_side_in_the_accent_color() {
        for look in LOOKS {
            let (m, data) = chart(StackedColumn, look);
            let c = compile_sequence_chart(&lit(&m, Series(2)), &data, None);
            let names: Vec<_> = c.overlay_shapes.iter().filter(|s| s.role == "chart_series_label").collect();
            for name in names {
                let text = name.text_rgb.unwrap();
                let want = crate::palette::readable_on(accent(&m), m.ground());
                assert_eq!(text == want, name.series_idx == Some(2), "{look:?} {:?}", name.text);
            }
        }
    }

    #[test]
    fn a_highlight_is_saved_with_the_chart_and_a_chart_without_one_is_saved_as_before() {
        let (m, _) = chart(StackedColumn, None);
        assert!(serde_json::to_value(&m).unwrap().get("highlight").is_none());
        let m = lit(&m, Column(2));
        let written = serde_json::to_value(&m).unwrap();
        assert_eq!(written["highlight"], serde_json::json!({ "column": 2 }));
        assert_eq!(serde_json::from_value::<SequenceChartModel>(written).unwrap(), m);
    }

    /// Clicks Highlight on a shape again and again, and collects what is said.
    fn clicks(kind: SequenceChartKind, shape: &str, series: Option<usize>, times: usize) -> Vec<(Option<Highlight>, String)> {
        let (mut m, data) = chart(kind, Some(Look::HOUSE));
        (0..times)
            .map(|_| {
                let (next, said) = click(&m, &data, shape, series, series).unwrap();
                m.highlight = next;
                (next, said)
            })
            .collect()
    }

    fn states(kind: SequenceChartKind, shape: &str, series: Option<usize>, times: usize) -> Vec<Option<Highlight>> {
        clicks(kind, shape, series, times).into_iter().map(|c| c.0).collect()
    }

    #[test]
    fn clicking_again_goes_from_the_series_to_the_column_and_then_takes_the_highlight_away() {
        let said = clicks(StackedColumn, "c_fb_s1_c2", Some(1), 4);
        assert_eq!(said.iter().map(|c| c.0).collect::<Vec<_>>(), [Some(Series(1)), Some(Column(2)), None, Some(Series(1))]);
        assert_eq!(said[0].1, "Highlighted: EU5. Click Highlight again for FY26E instead.");
        assert_eq!(said[1].1, "Highlighted: FY26E. Click Highlight again to take it away.");
        assert_eq!(said[2].1, "Highlight removed.");
    }

    #[test]
    fn a_step_that_would_show_nothing_new_is_left_out() {
        assert_eq!(states(Pie, "c_fb_s1", Some(1), 2), [Some(Series(1)), None], "a slice has no column");
        assert_eq!(states(Line, "c_fb_mk_s1_2", Some(1), 2), [Some(Series(1)), None], "a line has no columns to light");
        assert_eq!(states(Waterfall, "c_fb_s0_c1", Some(PART_UP), 2), [Some(Column(1)), None], "a plain bar of a waterfall");
        assert_eq!(states(Waterfall, "c_fb_tot_c0", Some(PART_TOTAL), 2), [Some(Column(0)), None]);
        assert_eq!(states(Gantt, "c_deco_2_item", Some(ITEM + 2), 2), [Some(Series(ITEM + 2)), None]);
        assert_eq!(states(StackedColumn, "c_cat_1", None, 2), [Some(Column(1)), None], "the name under a column");
        assert_eq!(states(StackedColumn, "c_ser_2", Some(2), 2), [Some(Series(2)), None], "the name of a series");
    }

    #[test]
    fn a_color_in_the_legend_of_a_map_is_nothing_to_highlight() {
        let mut m = SequenceChartModel::new("c", Map, RectPtBaseline { left: 36.0, top: 96.0, width: 888.0, height: 400.0 });
        let data = extract_series_from_datasheet(&starter_datasheet("c", Map));
        assert_eq!(click(&m, &data, "c_fb_aFR", Some(1), None).unwrap().0, Some(Series(1)));
        for part in [crate::maps::STEP, crate::maps::STEP + 3, crate::maps::NO_NUMBER] {
            m.highlight = None;
            assert!(click(&m, &data, "c_legend_key_0", Some(part), None).unwrap_err().contains("map"));
            m.highlight = Some(Series(1));
            assert_eq!(click(&m, &data, "c_legend_key_0", Some(part), None).unwrap().0, None);
        }
    }

    #[test]
    fn a_click_on_the_whole_chart_takes_the_highlight_away_or_says_what_to_click() {
        let (m, data) = chart(StackedColumn, Some(Look::HOUSE));
        assert_eq!(click(&m, &data, "c_frame", None, None), Err("Click a column, a slice or a line in the chart first."));
        assert_eq!(click(&lit(&m, Series(1)), &data, "c_frame", None, None), Ok((None, "Highlight removed.".to_string())));
    }

    #[test]
    fn a_highlight_follows_its_series_and_column_when_the_sheet_is_sorted() {
        let (m, old) = chart(StackedColumn, Some(Look::HOUSE));
        let mut new = old.clone();
        new.categories.swap(0, 2);
        new.series.swap(1, 3);
        let follow = |h| {
            let mut m = lit(&m, h);
            crate::decorations::follow_sheet(&mut m, &old, &new);
            m.highlight
        };
        assert_eq!((follow(Series(1)), follow(Column(0))), (Some(Series(3)), Some(Column(2))));
        let mut gone = new.clone();
        gone.series.remove(3);
        let mut m = lit(&m, Series(3));
        crate::decorations::follow_sheet(&mut m, &new, &gone);
        assert_eq!(m.highlight, None, "its series was deleted");
    }

    #[test]
    fn a_name_that_is_gone_takes_the_highlight_with_it_and_a_renamed_one_keeps_it() {
        let data = |series: &str, categories: &str| SequenceData {
            series: series.split(' ').map(|n| SequenceSeriesData { name: n.into(), values: Vec::new() }).collect(),
            categories: categories.split(' ').map(String::from).collect(),
            ..Default::default()
        };
        let (m, _) = chart(StackedColumn, Some(Look::HOUSE));
        let follow = |h, old: &SequenceData, new: &SequenceData| {
            let mut m = lit(&m, h);
            crate::decorations::follow_sheet(&mut m, old, new);
            m.highlight
        };
        let old = data("US EU5 Japan", "FY24 FY25 FY26 FY27");
        let next_year = data("US EU5 Japan", "FY25 FY26 FY27 FY28");
        assert_eq!((follow(Column(0), &old, &next_year), follow(Column(1), &old, &next_year)), (None, Some(Column(0))));
        assert_eq!(follow(Series(1), &old, &data("US Japan China", "FY24 FY25 FY26 FY27")), None, "replaced");
        assert_eq!(follow(Series(1), &old, &data("US Europe Japan", "FY24 FY25 FY26 FY27")), Some(Series(1)), "renamed");
        let quarters = data("US", "Q1 Q2 Q1 Q2");
        assert_eq!(follow(Column(2), &quarters, &data("US", "Q0 Q1 Q2 Q1 Q2")), None);
        let turned = data("FY24 FY25 FY26 FY27", "US EU5 Japan");
        assert_eq!((follow(Series(1), &old, &turned), follow(Column(2), &old, &turned)), (Some(Column(1)), Some(Series(2))));
        let mut line = lit(&chart(Line, Some(Look::HOUSE)).0, Series(1));
        crate::decorations::follow_sheet(&mut line, &old, &turned);
        assert_eq!(line.highlight, None, "a line chart has no column to highlight");
    }

    #[test]
    fn the_key_shows_the_color_its_series_has_in_the_highlighted_column_and_a_line_that_of_the_line() {
        for look in LOOKS.into_iter().flatten() {
            for (kind, column) in [(StackedBar, 1), (ClusteredColumn, 1), (Waterfall, 1)] {
                let (m, data) = chart(kind, Some(look));
                let c = compile_sequence_chart(&lit(&m, Column(column)), &data, None);
                for s in [0, 1] {
                    assert_eq!(fill(&c, &format!("c_fb_key_{s}")), fill(&c, &format!("c_fb_s{s}_c{column}")), "{look:?} {kind:?}");
                }
            }
            let (m, data) = chart(Waterfall, Some(look));
            let c = compile_sequence_chart(&lit(&m, Column(2)), &data, None);
            assert!(is_grey(&m, fill(&c, "c_fb_key_0")), "{look:?}: a plain bar has no parts to explain");
            let (m, data) = chart(Combo, Some(look));
            for highlight in [Column(1), Series(0), Series(2)] {
                let c = compile_sequence_chart(&lit(&m, highlight), &data, None);
                let line = c.fallback_geometry_shapes.iter().find(|s| s.cc_shape_id == "c_fb_line_s2_0").unwrap();
                assert_eq!(Some(fill(&c, "c_fb_key_2")), line.line_rgb, "{look:?} {highlight:?}");
            }
        }
    }

    #[test]
    fn a_waterfall_goes_straight_to_the_column() {
        assert_eq!(states(Waterfall, "c_fb_s0_c1", Some(0), 2), [Some(Column(1)), None]);
        let (m, data) = chart(Waterfall, Some(Look::HOUSE));
        assert!(click(&m, &data, "c_ser_0", Some(0), None).is_err(), "a name in its key");
    }

    #[test]
    fn a_click_on_another_series_of_the_highlighted_column_starts_anew_with_it() {
        let (m, data) = chart(StackedColumn, Some(Look::HOUSE));
        let m = lit(&m, Column(2));
        let next = |series, before| click(&m, &data, &format!("c_fb_s{series}_c2"), Some(series), before).unwrap().0;
        assert_eq!((next(3, Some(1)), next(1, Some(1)), next(3, None)), (Some(Series(3)), None, None));
    }

    #[test]
    fn a_slice_that_vanishes_into_other_takes_the_highlight_with_it() {
        let (mut m, data) = chart(Pie, Some(Look::HOUSE));
        m.other_threshold_pct = 10;
        let kept = |h| {
            let mut m = lit(&m, h);
            m.drop_lost_highlight(&data);
            m.highlight
        };
        assert_eq!((kept(Series(4)), kept(Series(0)), kept(Series(PART_OTHER))), (None, Some(Series(0)), Some(Series(PART_OTHER))));
    }

    #[test]
    fn numbers_stay_readable_on_every_grey_whatever_the_ground() {
        for ground in ["#FFFFFF", "#E8E2D8", "#B9BEC6", "#3A3A3A", "#2B2F36", "#404652", "#4A4F57", "#0B1017", "#000000"] {
            let ink = if ground < "#8" { "#E0E0E0" } else { "#111111" };
            let json = format!(r##"{{"name":"On {ground}","ground":"{ground}","ink":"{ink}","accent":"#7A3EF0","series":["#7A3EF0"]}}"##);
            let look = serde_json::from_str::<crate::style::Theme>(&json).unwrap().add();
            let (m, data) = chart(StackedColumn, Some(look));
            for highlight in [Series(0), Series(1), Column(1)] {
                let c = compile_sequence_chart(&lit(&m, highlight), &data, None);
                for text in c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label" && s.fill_rgb.is_none()) {
                    let b = text.bounds_pt;
                    let (x, y) = (b.left + b.width / 2.0, b.top + b.height / 2.0);
                    let under = c.fallback_geometry_shapes.iter().find(|s| {
                        let r = s.bounds_pt;
                        s.role == "chart_fb_bar" && r.left < x && x < r.left + r.width && r.top < y && y < r.top + r.height
                    });
                    let Some(under) = under.and_then(|s| s.fill_rgb) else { continue };
                    let ratio = contrast_ratio(text.text_rgb.unwrap(), under);
                    assert!(ratio >= 4.5, "{ground} {highlight:?}: {:?} on {under:06X} has {ratio:.2}", text.text);
                }
            }
        }
    }

    #[test]
    fn small_marks_can_be_seen_and_a_highlighted_plan_has_no_louder_red_or_faint_ticks() {
        for look in LOOKS {
            let (m, data) = chart(Bubble, look);
            let c = compile_sequence_chart(&lit(&m, Column(2)), &data, None);
            for point in c.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_point") {
                let rgb = point.fill_rgb.unwrap();
                assert!(contrast_ratio(rgb, m.ground()) >= 1.7, "{look:?}: {rgb:06X}");
            }
            let (m, data) = chart(Gantt, look);
            let today = chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
            let c = crate::gantt::compile_on(&lit(&m, Series(ITEM + 2)), &data, today);
            let all: Vec<_> = c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes).collect();
            let soft = m.style().soft;
            assert_eq!(all.iter().find(|s| s.cc_shape_id == "c_today").unwrap().line_rgb, Some(soft), "{look:?}");
            assert_eq!(all.iter().find(|s| s.cc_shape_id == "c_today_txt").unwrap().text_rgb, Some(soft), "{look:?}");
            let ticks: Vec<_> = all.iter().filter(|s| s.role == "chart_cell" && s.fill_rgb.is_some() && s.text.is_some()).collect();
            assert!(!ticks.is_empty() && ticks.iter().all(|s| s.text_rgb == Some(soft)), "{look:?}");
        }
    }

    #[test]
    fn gantt_highlight_below_item_offset_does_not_underflow() {
        let (m, data) = chart(Gantt, Some(Look::HOUSE));
        assert_eq!(name_of(&m, &data, &[], Series(0)), "this item");
        assert!(click(&m, &data, "c_deco_0", Some(0), None).is_ok());
    }
}
