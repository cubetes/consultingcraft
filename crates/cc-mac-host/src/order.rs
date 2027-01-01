//! Moving and sorting the rows and columns of a chart's sheet. Sorted once: a later number moves nothing.

use crate::sheet::Cell;
use cc_charts::gantt;
use cc_charts::sequence::{extract_series_from_datasheet, SequenceChartKind, SequenceChartModel};
use cc_core::smartgrid::SortKey;
use cc_datasheet::{is_missing, Datasheet, EvalValue};
use cc_ooxml::xlsx::col_to_letters;
use std::ops::Range;

/// Whether the order of the rows, and of the columns, has a meaning, so that they stay where they are.
pub(crate) fn fixed(kind: SequenceChartKind) -> (bool, bool) {
    use SequenceChartKind::*;
    match kind {
        StackedColumn | StackedBar | Stacked100Column | Stacked100Bar | ClusteredColumn | ClusteredBar | Line | Area | Combo | Waterfall | WaterfallBar
        | Mekko | MekkoAbsolute | Pie | Doughnut => (false, false),
        // The columns of these are read by their place.
        Scatter | Bubble | Gantt | Map => (false, true),
        // A subgroup belongs to the factor above it, and a survival curve is read along its times, the control arm last.
        ForestPlot | KaplanMeier => (true, true),
    }
}

pub(crate) enum Order {
    /// The line stands at `to` afterwards.
    Move { from: usize, to: usize },
    /// `by` is the column that decides for rows, and the row that decides for columns.
    Sort { by: usize, descending: bool },
}

/// Lines that change places together. What does not move is a border: lines are sorted among those between two borders.
struct Unit {
    lines: Range<usize>,
    moves: bool,
}

/// All lines but the header or the names.
fn units(model: &SequenceChartModel, ds: &Datasheet, is_cols: bool) -> Vec<Unit> {
    let data = extract_series_from_datasheet(ds);
    let (count, across) = if is_cols { (ds.cols, ds.rows) } else { (ds.rows, ds.cols) };
    let is_filled = |line: usize| (0..across).any(|other| !if is_cols { ds.get_raw(other, line) } else { ds.get_raw(line, other) }.trim().is_empty());
    let mut units: Vec<Unit> = Vec::new();
    for line in 1..count {
        let moves = if is_cols {
            let is_total = ds.get_label(0, line).trim().eq_ignore_ascii_case("total") || model.kind.is_waterfall() && data.totals.get(line - 1) == Some(&true);
            line <= data.categories.len() && is_filled(line) && !is_total
        } else if model.kind.is_xy() || model.kind == SequenceChartKind::Gantt {
            is_filled(line)
        } else {
            data.series_rows.contains(&line)
        };
        // In a plan a row without an activity belongs to the one above, and goes along with it.
        let goes_along = !is_cols && model.kind == SequenceChartKind::Gantt && moves && ds.get_raw(line, 0).trim().is_empty();
        match units.last_mut().filter(|unit| goes_along && unit.moves) {
            Some(unit) => unit.lines.end = line + 1,
            None => units.push(Unit { lines: line..line + 1, moves }),
        }
    }
    units
}

/// Changes the order as one step to undo, and says in a few words what happened. `None` for a place that is not there.
pub(crate) fn reorder(model: &SequenceChartModel, ds: &mut Datasheet, is_cols: bool, how: Order) -> Result<Option<String>, String> {
    let (rows_fixed, cols_fixed) = fixed(model.kind);
    if if is_cols { cols_fixed } else { rows_fixed } {
        let lines = if is_cols { "columns" } else { "rows" };
        return Err(format!("The order of these {lines} has a meaning, so they stay where they are."));
    }
    let (count, across) = if is_cols { (ds.cols, ds.rows) } else { (ds.rows, ds.cols) };
    let (order, said) = match how {
        Order::Move { from, to } if (1..count).contains(&from) && (1..count).contains(&to) => moved(model, ds, is_cols, from, to),
        Order::Sort { by, descending } if by < across => sorted(model, ds, is_cols, by, descending),
        _ => return Ok(None),
    };
    let mut next = ds.clone();
    if !next.reorder(is_cols, &order) {
        return Ok(Some("It was in this order already".into()));
    }
    // A row that leaves a sum, or gets into one, would change it without a word.
    let old = |line: usize| order.get(line).copied().unwrap_or(line);
    let old_place = |&(row, col): &Cell| if is_cols { (row, old(col)) } else { (old(row), col) };
    let changed = |cell: &Cell| match (next.get_eval(cell.0, cell.1), ds.get_eval(old_place(cell).0, old_place(cell).1)) {
        (EvalValue::Number(a), EvalValue::Number(b)) => (a - b).abs() > 1e-9 * a.abs().max(b.abs()),
        (a, b) => a != b,
    };
    if let Some((row, col)) = next.evaluated.keys().filter(|cell| changed(cell)).map(old_place).min() {
        return Err(format!("{}{} would come to another number then, so nothing was changed.", col_to_letters(col), row + 1));
    }
    *ds = next;
    Ok(Some(said))
}

/// What a cell shows, or nothing.
fn shown(ds: &Datasheet, row: usize, col: usize) -> Option<String> {
    Some(ds.get_eval(row, col).display_string(None).trim().to_string()).filter(|text| !text.is_empty())
}

/// The name of a row or a column as the chart shows it.
fn name_of(model: &SequenceChartModel, ds: &Datasheet, is_cols: bool, line: usize) -> Option<String> {
    if is_cols {
        shown(ds, 0, line)
    } else if model.kind == SequenceChartKind::Gantt {
        gantt::name_of(&extract_series_from_datasheet(ds), line).or_else(|| shown(ds, line, 0))
    } else {
        shown(ds, line, 0)
    }
}

fn place(is_cols: bool, line: usize) -> String {
    if is_cols { format!("Column {}", col_to_letters(line)) } else { format!("Row {}", line + 1) }
}

/// The new order, as `order[new] = old`, and what to say about it.
fn moved(model: &SequenceChartModel, ds: &Datasheet, is_cols: bool, from: usize, to: usize) -> (Vec<usize>, String) {
    let units = units(model, ds, is_cols);
    let head = units.iter().find(|unit| unit.lines.start == from);
    let block = head.map_or(from..from + 1, |unit| unit.lines.clone());
    let count = if is_cols { ds.cols } else { ds.rows };
    let mut order: Vec<usize> = (0..count).filter(|line| !block.contains(line)).collect();
    let mut at = to.min(order.len());
    // A lane of a plan does not go between the rows of another, which would then be in this one.
    let is_inside = |line: &usize| units.iter().any(|unit| unit.lines.start < *line && unit.lines.contains(line));
    while head.is_some() && !ds.get_raw(from, 0).trim().is_empty() && order.get(at).is_some_and(is_inside) {
        at = if to > from { at + 1 } else { at - 1 };
    }
    let name = name_of(model, ds, is_cols, from).unwrap_or_else(|| place(is_cols, at));
    let next = order[at..].iter().find_map(|line| name_of(model, ds, is_cols, *line));
    let before = if is_cols { "before" } else { "above" };
    let said = next.map_or_else(|| format!("{name} is at the end now"), |next| format!("{name} is {before} {next} now"));
    order.splice(at..at, block);
    (order, said)
}

fn sorted(model: &SequenceChartModel, ds: &Datasheet, is_cols: bool, by: usize, descending: bool) -> (Vec<usize>, String) {
    let is_plan = model.kind == SequenceChartKind::Gantt;
    let mut has_dates = false;
    let mut key = |line: usize| {
        let (row, col) = if is_cols { (by, line) } else { (line, by) };
        match ds.get_eval(row, col) {
            EvalValue::Number(number) => SortKey::Number(number),
            EvalValue::Bool(is) => SortKey::Number(f64::from(u8::from(is))),
            EvalValue::Text(text) if !is_missing(&text) => match gantt::date_number(&ds.get_eval(row, col)).filter(|_| is_plan) {
                Some(day) => {
                    has_dates = true;
                    SortKey::Number(day)
                }
                None => SortKey::Text(text.trim().to_lowercase()),
            },
            _ => SortKey::Empty,
        }
    };
    let (mut order, mut run, mut keys) = (vec![0], Vec::new(), Vec::new());
    let flush = |order: &mut Vec<usize>, run: &mut Vec<(SortKey, Range<usize>)>| {
        run.sort_by(|(a, _), (b, _)| a.order(b, descending));
        order.extend(run.drain(..).flat_map(|(_, lines)| lines));
    };
    for unit in units(model, ds, is_cols) {
        if unit.moves {
            // As the chart shows a lane: the first of its rows with something in it counts.
            let own = unit.lines.clone().map(&mut key).find(|k| *k != SortKey::Empty).unwrap_or(SortKey::Empty);
            keys.push(own.clone());
            run.push((own, unit.lines));
        } else {
            flush(&mut order, &mut run);
            order.extend(unit.lines);
        }
    }
    flush(&mut order, &mut run);
    let head = match by {
        0 => "name".to_string(),
        by if is_cols => shown(ds, by, 0).unwrap_or_else(|| place(false, by)),
        by => shown(ds, 0, by).unwrap_or_else(|| place(true, by)),
    };
    let is_words = keys.iter().any(|k| matches!(k, SortKey::Text(_))) && !keys.iter().any(|k| matches!(k, SortKey::Number(_)));
    let [up, down] = match () {
        () if is_words => ["A to Z", "Z to A"],
        () if has_dates => ["earliest first", "latest first"],
        () => ["smallest first", "largest first"],
    };
    (order, format!("Sorted by {head}, {}", if descending { down } else { up }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::tests::{after, chart, sheet, with_session};
    use serde_json::{json, Value};
    use SequenceChartKind::*;

    fn move_row(from: usize, to: usize) -> Value {
        json!({ "action": "move_row", "from": from, "to": to })
    }

    fn move_col(from: usize, to: usize) -> Value {
        json!({ "action": "move_col", "from": from, "to": to })
    }

    fn sort_rows(by: usize, descending: bool) -> Value {
        json!({ "action": "sort_rows", "by": by, "descending": descending })
    }

    fn sort_cols(by: usize, descending: bool) -> Value {
        json!({ "action": "sort_cols", "by": by, "descending": descending })
    }

    fn column(state: &Value, col: usize) -> Vec<String> {
        state["grid"]["raw_grid"].as_array().unwrap().iter().map(|row| row[col].as_str().unwrap().to_string()).collect()
    }

    fn row(state: &Value, row: usize) -> Vec<String> {
        state["grid"]["raw_grid"][row].as_array().unwrap().iter().map(|cell| cell.as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn a_row_or_column_moves_and_the_line_says_where_it_is_now() {
        let ds = sheet(&[&["", "2024", "2025", "2026"], &["North", "1", "2", "3"], &["South", "4", "5", "6"], &["East", "7", "8", "9"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let state = after(&mut session, move_row(2, 1));
            assert_eq!(column(&state, 0)[..4], ["", "South", "North", "East"]);
            assert_eq!((&state["last"], &state["fixed_rows"], &state["fixed_cols"]), (&json!("South is above North now"), &json!(false), &json!(false)));
            assert_eq!(after(&mut session, move_row(1, 3))["last"], "South is at the end now");
            assert_eq!(after(&mut session, json!({ "action": "undo" }))["last"], json!(null), "no numbers changed");
            assert_eq!(after(&mut session, json!({ "action": "redo" }))["last"], json!(null));
            let state = after(&mut session, move_col(3, 1));
            assert_eq!((row(&state, 0), &state["last"]), (vec!["".into(), "2026".into(), "2024".into(), "2025".into()], &json!("2026 is before 2024 now")));
            // Names and the header stay where they are, and what is not there cannot move.
            let before = session.datasheet.cells.clone();
            for action in [move_row(0, 2), move_row(2, 0), move_row(2, 99), move_row(99, 1), move_col(0, 1), move_col(1, 0), move_col(1, 99), sort_rows(99, false), sort_cols(99, true)] {
                assert_eq!(after(&mut session, action.clone())["error"], json!(null), "{action}");
                assert_eq!(session.datasheet.cells, before, "{action}");
            }
        });
    }

    #[test]
    fn a_move_never_changes_what_a_formula_comes_to() {
        let ds = sheet(&[&["", "FY25"], &["US", "10"], &["EU", "30"], &["Sub", "=SUM(B2:B3)"], &["JP", "5"], &["Total", "=B4+B5"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let before = session.datasheet.cells.clone();
            // Out of the sum, into it, and the sum into its own rows.
            for action in [move_row(1, 5), move_row(1, 3), move_row(4, 2), move_row(3, 2)] {
                let state = after(&mut session, action.clone());
                assert_eq!((&state["error"], &state["last"]), (&json!("B4 would come to another number then, so nothing was changed."), &json!(null)), "{action}");
                assert_eq!(session.datasheet.cells, before, "{action}");
            }
            assert_eq!(after(&mut session, json!({ "action": "undo" }))["error"], json!(null));
            assert_eq!(session.datasheet.cells, before, "no step to undo");
            let state = after(&mut session, move_row(5, 1));
            assert_eq!((&state["last"], &state["grid"]["raw_grid"][1][1]), (&json!("Total is above US now"), &json!("=B5+B6")));
        });
    }

    #[test]
    fn rows_of_one_name_change_places_without_a_word_about_numbers() {
        let ds = sheet(&[&["", "FY25"], &["US", "1"], &["US", "2"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let state = after(&mut session, move_row(2, 1));
            assert_eq!((&column(&state, 1)[1..3], &state["last"]), (&["2", "1"].map(String::from)[..], &json!("US is above US now")));
            assert_eq!(after(&mut session, json!({ "action": "undo" }))["last"], json!(null));
        });
    }

    #[test]
    fn sorting_leaves_totals_and_empty_rows_where_they_are() {
        let ds = sheet(&[&["", "FY25", "FY26"], &["US", "10", "20"], &["EU", "30", "=B3+5"], &["Total", "=SUM(B2:B3)", "=SUM(C2:C3)"], &["JP", "5", "n/a"], &["CN", "50", "7"], &[], &["IN", "1", "2"]]);
        with_session(&chart(StackedColumn), &ds, |mut session| {
            let state = after(&mut session, sort_rows(1, true));
            assert_eq!(column(&state, 0)[1..8], ["EU", "US", "Total", "CN", "JP", "", "IN"]);
            assert_eq!(state["last"], "Sorted by FY25, largest first");
            assert_eq!([&state["grid"]["display_grid"][1][2], &state["grid"]["raw_grid"][1][2]], [&json!("35"), &json!("=B2+5")]);
            // By what formulas come to, and empty cells at the end in both directions.
            let state = after(&mut session, sort_rows(2, false));
            assert_eq!(column(&state, 0)[1..6], ["US", "EU", "Total", "CN", "JP"]);
            let state = after(&mut session, sort_rows(0, false));
            assert_eq!((&column(&state, 0)[1..6], &state["last"]), (&["EU", "US", "Total", "CN", "JP"].map(String::from)[..], &json!("Sorted by name, A to Z")));
            let undo_steps = session.datasheet.cells.clone();
            assert_eq!(after(&mut session, sort_rows(0, false))["last"], "It was in this order already");
            assert_eq!(session.datasheet.cells, undo_steps);
            after(&mut session, json!({ "action": "undo" }));
            assert_eq!(column(&serde_json::to_value(session.state(false, None)).unwrap(), 0)[1..3], ["US", "EU"], "no step for nothing");
            let state = after(&mut session, sort_cols(1, false));
            assert_eq!((row(&state, 0)[1..3].to_vec(), &state["last"]), (vec!["FY25".to_string(), "FY26".into()], &json!("It was in this order already")));
            let state = after(&mut session, sort_cols(1, true));
            assert_eq!((row(&state, 0)[1..3].to_vec(), &state["last"]), (vec!["FY26".to_string(), "FY25".into()], &json!("Sorted by US, largest first")));
        });
    }

    #[test]
    fn the_totals_of_a_waterfall_stay_and_the_steps_between_them_are_sorted() {
        let ds = sheet(&[&["", "FY24", "Price", "Volume", "FY25", "Cost", "Mix", "FY26"], &["Sales", "100", "5", "20", "=", "-30", "-10", "="]]);
        with_session(&chart(Waterfall), &ds, |mut session| {
            let state = after(&mut session, sort_cols(1, true));
            assert_eq!(row(&state, 0), ["", "FY24", "Volume", "Price", "FY25", "Mix", "Cost", "FY26"]);
        });
    }

    #[test]
    fn the_lanes_of_a_plan_move_whole_and_sort_by_their_dates() {
        let ds = sheet(&[
            &["Activity", "Type", "Start", "End", "Label"],
            &["Build", "Bar", "2026-09-01", "2026-12-31", "Code"],
            &["", "Diamond", "2026-12-01", "", "Pilot"],
            &["Design", "Bar", "46120", "2026-06-30", "Model"],
            &["Check", "Bar", "2026-05-01", "2026-05-31", "Test"],
        ]);
        with_session(&chart(Gantt), &ds, |mut session| {
            let state = after(&mut session, sort_rows(2, false));
            assert_eq!((&column(&state, 4)[1..5], &state["last"]), (&["Model", "Test", "Code", "Pilot"].map(String::from)[..], &json!("Sorted by Start, earliest first")));
            // A lane takes its rows along, and does not go between the rows of another.
            let state = after(&mut session, move_row(3, 1));
            assert_eq!((&column(&state, 4)[1..5], &state["last"]), (&["Code", "Pilot", "Model", "Test"].map(String::from)[..], &json!("Code is above Model now")));
            let state = after(&mut session, move_row(3, 2));
            assert_eq!(column(&state, 4)[1..5], ["Model", "Code", "Pilot", "Test"], "not between Code and Pilot, so above the lane");
            // A row without an activity moves alone, which puts it in another lane.
            let state = after(&mut session, move_row(3, 4));
            assert_eq!(column(&state, 4)[1..5], ["Model", "Code", "Test", "Pilot"]);
            let before = session.datasheet.cells.clone();
            for action in [move_col(2, 3), sort_cols(1, false)] {
                let state = after(&mut session, action);
                assert_eq!([&state["error"], &state["fixed_cols"], &state["fixed_rows"]], [&json!("The order of these columns has a meaning, so they stay where they are."), &json!(true), &json!(false)]);
                assert_eq!(session.datasheet.cells, before);
            }
        });
    }

    #[test]
    fn what_has_a_meaning_in_its_order_stays() {
        for (kind, wanted) in [(Scatter, [false, true]), (Bubble, [false, true]), (ForestPlot, [true, true]), (KaplanMeier, [true, true]), (Mekko, [false, false]), (Pie, [false, false])] {
            with_session(&chart(kind), &cc_charts::sequence::starter_datasheet(crate::sheet::tests::ID, kind), |mut session| {
                let before = session.datasheet.cells.clone();
                let state = after(&mut session, move_col(1, 2));
                assert_eq!([&state["fixed_rows"], &state["fixed_cols"]], wanted.map(|is| json!(is)).each_ref(), "{kind:?}");
                assert_eq!(session.datasheet.cells == before, wanted[1], "{kind:?}");
                if wanted[0] {
                    assert_eq!(after(&mut session, sort_rows(0, false))["error"], "The order of these rows has a meaning, so they stay where they are.");
                }
            });
        }
        // Points without a name are points too.
        let ds = sheet(&[&["", "X", "Y", "Group"], &["B", "1", "2", ""], &["", "3", "4", ""], &["A", "5", "6", ""]]);
        with_session(&chart(Scatter), &ds, |mut session| {
            let state = after(&mut session, sort_rows(1, true));
            assert_eq!(column(&state, 1)[1..4], ["5", "3", "1"]);
        });
    }
}
