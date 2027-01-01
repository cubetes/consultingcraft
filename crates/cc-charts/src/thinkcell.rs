//! The numbers of a chart laid out as think-cell's sheet takes them, for a colleague who has it.

use crate::decorations::DecorationKind;
use crate::scatter::{Quadrants, Trend};
use crate::sequence::{extract_series_from_datasheet, ordered_series, SequenceChartKind as Kind, SequenceChartModel, SequenceData, SeriesPlotType};
use crate::{gantt, mekko, waterfall};
use cc_datasheet::{formula::format_number, Datasheet, EvalValue};
use chrono::{NaiveDate, TimeDelta};

type Table = Vec<Vec<EvalValue>>;

/// Rows of cells, or why there are none.
pub fn table(model: &SequenceChartModel, ds: &Datasheet) -> Result<Table, &'static str> {
    match model.kind {
        Kind::ForestPlot => return Err("think-cell has no forest plot, so there is nothing to copy for it."),
        Kind::Map => return Err("A map cannot be copied for think-cell. Copy the cells of its workbook instead."),
        Kind::KaplanMeier => return Err("think-cell has no Kaplan-Meier chart, so there is nothing to copy for it."),
        _ => {}
    }
    let data = extract_series_from_datasheet(ds);
    let table = match model.kind {
        Kind::Scatter | Kind::Bubble => points(model, &data),
        Kind::Gantt => plan(&data),
        _ => series(model, &data),
    };
    // A first row alone holds only names, or nothing.
    if table.len() < 2 { Err("This chart has no numbers to copy.") } else { Ok(table) }
}

/// Names of the categories in the first row, of the series in the first column.
fn series(model: &SequenceChartModel, data: &SequenceData) -> Table {
    let mut order = ordered_series(model, data);
    // The sheet reads like the stack, its top first.
    if model.kind.is_stacked() {
        order.reverse();
    }
    let columns = if model.kind.is_pie() { data.categories.len().min(1) } else { data.categories.len() };
    // A cell without a number stays empty, so that it is no zero there.
    let number = |i: usize, c: usize| match data.series_rows.get(i).and_then(|&row| data.rows.get(row)?.get(c + 1)) {
        Some(EvalValue::Number(v)) if v.is_finite() => EvalValue::Number(*v),
        _ => EvalValue::Empty,
    };
    let row = |name: EvalValue, cells: &dyn Fn(usize) -> EvalValue| std::iter::once(name).chain((0..columns).map(cells)).collect::<Vec<_>>();
    let mut table = vec![row(EvalValue::Empty, &|c| EvalValue::Text(data.categories[c].clone()))];
    if model.kind == Kind::MekkoAbsolute {
        let width = |c: usize| EvalValue::Number(data.series.iter().map(|s| s.values[c]).sum());
        table.push(row(EvalValue::Text("X extent".into()), &width));
    }
    let first = table.len();
    for (i, series) in order {
        table.push(row(EvalValue::Text(series.name), &|c| number(i, c)));
    }
    if model.kind.is_waterfall() {
        // `e` lets think-cell work the total out, once in a column. In the first column the number is its own total.
        for c in (1..columns).filter(|&c| data.totals[c]) {
            for (i, cells) in table.iter_mut().enumerate().skip(first) {
                cells[c + 1] = if i == first { EvalValue::Text("e".into()) } else { EvalValue::Empty };
            }
        }
    }
    table
}

/// One point in each row, under the names of the columns.
fn points(model: &SequenceChartModel, data: &SequenceData) -> Table {
    let width = if model.kind == Kind::Bubble { 5 } else { 4 };
    let is_number = |cell: Option<&EvalValue>| matches!(cell, Some(EvalValue::Number(v)) if v.is_finite());
    data.rows
        .iter()
        .enumerate()
        .filter(|(r, row)| *r == 0 || is_number(row.get(1)) && is_number(row.get(2)))
        .map(|(r, row)| {
            // A size that is no number leaves its cell empty, as it has no bubble.
            let cell = |c: usize| row.get(c).filter(|cell| r == 0 || width < 5 || c != 3 || is_number(Some(cell)));
            (0..width).map(|c| cell(c).cloned().unwrap_or(EvalValue::Empty)).collect()
        })
        .collect()
}

fn text_of(row: &[EvalValue], c: usize) -> String {
    row.get(c).map(|v| v.display_string(None).trim().to_string()).unwrap_or_default()
}

/// One activity in each row: name, start and end. The first row is for milestones below the chart, which we do not have.
fn plan(data: &SequenceData) -> Table {
    let kind_col = gantt::label_col(data) - 3;
    let mut table = vec![vec![EvalValue::Empty; 3]];
    let mut activity = String::new();
    for row in data.rows.iter().skip(1) {
        let day = |c: usize| {
            let days = TimeDelta::try_days(gantt::date_number(row.get(c)?)? as i64)?;
            Some(NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_signed(days)?.to_string())
        };
        // A row without a name belongs to the activity above it.
        if !text_of(row, 0).is_empty() {
            activity = text_of(row, 0);
        }
        let Some(start) = day(kind_col + 1) else { continue };
        let is_milestone = matches!(text_of(row, kind_col).to_lowercase().as_str(), "diamond" | "triangle");
        let end = day(kind_col + 2).filter(|_| !is_milestone);
        table.push(vec![EvalValue::Text(activity.clone()), EvalValue::Text(start), end.map_or(EvalValue::Empty, EvalValue::Text)]);
    }
    table
}

/// The chart to insert in think-cell for these numbers.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::StackedColumn => "a stacked column chart",
        Kind::StackedBar => "a stacked bar chart",
        Kind::Stacked100Column => "a 100% stacked column chart",
        Kind::Stacked100Bar => "a 100% stacked bar chart",
        Kind::ClusteredColumn => "a clustered column chart",
        Kind::ClusteredBar => "a clustered bar chart",
        Kind::Line => "a line chart",
        Kind::Area => "an area chart",
        Kind::Combo => "a combination chart",
        Kind::Waterfall => "a waterfall chart",
        Kind::WaterfallBar => "a horizontal waterfall chart",
        Kind::Mekko => "a Mekko chart with a percent axis",
        Kind::MekkoAbsolute => "a Mekko chart with a unit axis",
        Kind::Pie => "a pie chart",
        Kind::Doughnut => "a doughnut chart",
        Kind::Scatter => "a scatter chart",
        Kind::Bubble => "a bubble chart",
        Kind::Gantt => "a Gantt chart",
        // `table` has no numbers for these.
        Kind::ForestPlot | Kind::KaplanMeier | Kind::Map => "a chart",
    }
}

/// What is copied: cells with tabs, rows with line ends.
pub fn text(table: &[Vec<EvalValue>], decimal_comma: bool) -> String {
    let cell = |value: &EvalValue| match value {
        EvalValue::Number(v) => {
            let number = format_number(*v, None);
            if decimal_comma { number.replace('.', ",") } else { number }
        }
        other => other.display_string(None).replace(['\t', '\r', '\n'], " "),
    };
    table.iter().map(|row| row.iter().map(cell).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
}

/// What the chart has that the numbers do not carry, in one sentence. Empty when there is nothing.
pub fn left_behind(model: &SequenceChartModel, ds: &Datasheet) -> String {
    let data = extract_series_from_datasheet(ds);
    let drawn = |is: fn(&DecorationKind) -> bool| model.decorations.iter().any(|d| is(&d.kind));
    let folds = || mekko::fold_small(ordered_series(model, &data), model.other_threshold_pct).len() < data.series.len();
    let is_plan = model.kind == Kind::Gantt;
    let kind_col = gantt::label_col(&data) - 3;
    let header = data.rows.first().map_or(&[][..], Vec::as_slice);
    let has = [
        (!model.part_colors.is_empty() || !model.tints.is_empty(), "your colors"),
        (model.highlight.is_some(), "the highlight"),
        (drawn(|k| matches!(k, DecorationKind::Cagr { .. } | DecorationKind::Difference { .. })), "the arrows"),
        (drawn(|k| matches!(k, DecorationKind::Bracket { .. } | DecorationKind::SeriesBracket { .. })), "the brackets"),
        (drawn(|k| matches!(k, DecorationKind::ValueLine { .. })), "the line at a value"),
        (drawn(|k| matches!(k, DecorationKind::AxisBreak { .. })), "the break in the axis"),
        (!model.value_axis.is_default() || !model.category_axis.is_default() || model.kind.is_waterfall() && model.upside_down, "your axis settings"),
        (!model.manual_label_offsets.is_empty(), "the labels you moved"),
        (model.kind == Kind::Combo && model.series_plot_types.contains(&SeriesPlotType::Line), "the choice of lines"),
        (model.kind.is_waterfall() && has_own_totals(&data), "your own totals"),
        ((model.kind.is_mekko() || model.kind.is_pie()) && folds(), "the “Other” group"),
        (model.kind.is_xy() && model.scatter.trend != Trend::Off, "the trendline"),
        (model.kind.is_xy() && model.scatter.quadrants != Quadrants::Off, "the quadrants"),
        (is_plan && data.rows.iter().skip(1).any(|row| !text_of(row, kind_col + 3).is_empty()), "the labels of the bars"),
        (is_plan && (kind_col > 1 || header.iter().skip(kind_col + 4).any(|c| *c != EvalValue::Empty)), "the other columns"),
    ];
    let named: Vec<&str> = has.iter().filter(|h| h.0).map(|h| h.1).collect();
    let Some((last, first)) = named.split_last() else { return String::new() };
    let mut list = if first.is_empty() { last.to_string() } else { format!("{} and {last}", first.join(", ")) };
    list[..1].make_ascii_uppercase();
    let is_one = matches!(named[..], ["the highlight" | "the line at a value" | "the break in the axis" | "the “Other” group" | "the trendline" | "the choice of lines"]);
    format!("{list} {} not travel.", if is_one { "does" } else { "do" })
}

/// A total that was typed and is not the sum of the steps before it: `e` gives the sum.
fn has_own_totals(data: &SequenceData) -> bool {
    let parts: Vec<Vec<f64>> = (0..data.categories.len()).map(|c| data.series.iter().map(|s| s.values[c]).collect()).collect();
    let columns = waterfall::solve(&parts, &data.totals, None);
    columns.windows(2).any(|w| w[1].is_total && !w[1].is_computed_total() && (w[1].end - w[0].end).abs() > 1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decorations::{BreakStyle, Decoration};
    use crate::highlight::Highlight;
    use cc_ooxml::persistence::RectPtBaseline;

    fn chart(kind: Kind) -> SequenceChartModel {
        SequenceChartModel::new("c1", kind, RectPtBaseline { left: 0.0, top: 0.0, width: 600.0, height: 400.0 })
    }

    /// Cells of one row with `|` between them, each typed as a person does it.
    fn sheet(rows: &[&str]) -> Datasheet {
        let mut ds = Datasheet::new("t", rows.len(), 1);
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.split('|').enumerate().filter(|(_, cell)| !cell.is_empty()) {
                ds.set_cell(r, c, cell);
            }
        }
        ds
    }

    fn copied(model: &SequenceChartModel, rows: &[&str]) -> String {
        text(&table(model, &sheet(rows)).unwrap(), false).replace('\t', "|")
    }

    const SALES: [&str; 4] = ["|2024|2025", "Products|1|=B2+1", "Services|3|", "Total|4|2"];

    #[test]
    fn a_stack_starts_with_its_top_and_formulas_give_their_value() {
        assert_eq!(copied(&chart(Kind::StackedColumn), &SALES), "|2024|2025\nServices|3|\nProducts|1|2");
        assert_eq!(copied(&chart(Kind::Stacked100Bar), &SALES), "|2024|2025\nServices|3|\nProducts|1|2");
    }

    #[test]
    fn columns_side_by_side_and_lines_keep_the_order_of_the_sheet() {
        for kind in [Kind::ClusteredColumn, Kind::Line, Kind::Combo] {
            assert_eq!(copied(&chart(kind), &SALES), "|2024|2025\nProducts|1|2\nServices|3|", "{kind:?}");
        }
    }

    #[test]
    fn series_that_changed_places_are_copied_as_they_stand_on_the_chart() {
        let model = SequenceChartModel { series_order: vec![1, 0], ..chart(Kind::ClusteredBar) };
        assert_eq!(copied(&model, &SALES), "|2024|2025\nServices|3|\nProducts|1|2");
    }

    #[test]
    fn a_total_of_a_waterfall_is_the_letter_e() {
        let rows = ["|Start|Price|Cost|End", "Value|420|60|-28|"];
        assert_eq!(copied(&chart(Kind::Waterfall), &rows), "|Start|Price|Cost|End\nValue|420|60|-28|e");
        // One that was typed and is not the sum of the steps comes as `e` too, and the sentence says so.
        let typed = ["|Start|Price|End", "Value|420|60|500", "Total|||="];
        assert!(!copied(&chart(Kind::WaterfallBar), &typed).contains("500"));
        assert_eq!(left_behind(&chart(Kind::WaterfallBar), &sheet(&typed)), "Your own totals do not travel.");
    }

    #[test]
    fn a_marimekko_in_values_has_a_row_of_widths() {
        assert_eq!(copied(&chart(Kind::Mekko), &SALES), "|2024|2025\nServices|3|\nProducts|1|2");
        assert_eq!(copied(&chart(Kind::MekkoAbsolute), &SALES), "|2024|2025\nX extent|4|2\nServices|3|\nProducts|1|2");
    }

    #[test]
    fn a_pie_has_its_names_and_the_first_column_of_numbers() {
        for kind in [Kind::Pie, Kind::Doughnut] {
            assert_eq!(copied(&chart(kind), &SALES), "|2024\nProducts|1\nServices|3", "{kind:?}");
        }
    }

    #[test]
    fn a_scatter_has_one_point_in_each_row() {
        let rows = ["Label|X|Y|Group", "Alpha|1|2.5|North", "No numbers|||North", "Beta|=B2*2|4|"];
        assert_eq!(copied(&chart(Kind::Scatter), &rows), "Label|X|Y|Group\nAlpha|1|2.5|North\nBeta|2|4|");
        let rows = ["Label|X|Y|Size|Group", "Alpha|1|2|30|North", "Beta|2|3|n/a|"];
        assert_eq!(copied(&chart(Kind::Bubble), &rows), "Label|X|Y|Size|Group\nAlpha|1|2|30|North\nBeta|2|3||");
    }

    #[test]
    fn a_project_plan_has_an_empty_first_row_and_one_activity_in_each() {
        let rows = [
            "Activity|Owner|Type|Start|End|Label",
            "Design|Ana|bar|2026-07-01|2026-07-31|Draft",
            "|Ana|diamond|46249||Kick-off",
            "Build|Ben||2026-08-01|2026-09-30|",
        ];
        assert_eq!(copied(&chart(Kind::Gantt), &rows), "||\nDesign|2026-07-01|2026-07-31\nDesign|2026-08-15|\nBuild|2026-08-01|2026-09-30");
    }

    #[test]
    fn a_kind_think_cell_does_not_have_gets_a_sentence() {
        for kind in [Kind::ForestPlot, Kind::KaplanMeier] {
            let why = table(&chart(kind), &sheet(&SALES)).unwrap_err();
            assert!(why.starts_with("think-cell has no ") && why.ends_with('.'), "{why}");
        }
        assert_eq!(table(&chart(Kind::StackedColumn), &sheet(&["|2024"])).unwrap_err(), "This chart has no numbers to copy.");
    }

    #[test]
    fn numbers_are_written_the_way_this_mac_writes_them() {
        let rows = ["|A\tB|C", "Line\nbreak|1234567.5|-0.25"];
        let made = table(&chart(Kind::StackedColumn), &sheet(&rows)).unwrap();
        assert_eq!(text(&made, true), "\tA B\tC\nLine break\t1234567,5\t-0,25");
        assert_eq!(text(&made, false), "\tA B\tC\nLine break\t1234567.5\t-0.25");
    }

    #[test]
    fn a_kind_is_named_as_it_is_asked_for_there() {
        assert_eq!(kind_name(Kind::StackedColumn), "a stacked column chart");
        assert_eq!(kind_name(Kind::Area), "an area chart");
        assert_eq!(kind_name(Kind::MekkoAbsolute), "a Mekko chart with a unit axis");
    }

    #[test]
    fn the_sentence_names_only_what_the_chart_has() {
        assert_eq!(left_behind(&chart(Kind::StackedColumn), &sheet(&SALES)), "");
        let mut model = chart(Kind::Combo);
        model.series_plot_types = vec![SeriesPlotType::Column, SeriesPlotType::Line];
        model.part_colors.insert(0, 0xFF0000);
        model.decorations = vec![
            Decoration { id: 1, kind: DecorationKind::Cagr { from: 0, to: 1, series: None } },
            Decoration { id: 2, kind: DecorationKind::AxisBreak { lo: 1.0, hi: 2.0, keep: 0.1, style: BreakStyle::Wavy } },
        ];
        let one = SequenceChartModel { highlight: Some(Highlight::Series(0)), ..chart(Kind::StackedColumn) };
        assert_eq!(left_behind(&one, &sheet(&SALES)), "The highlight does not travel.");
        assert_eq!(left_behind(&model, &sheet(&SALES)), "Your colors, the arrows, the break in the axis and the choice of lines do not travel.");
    }
}
