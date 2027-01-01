//! Pulling a bar of a chart to another number or a bar of a plan to other days, and the trace that this leaves on the chart.

use crate::arrange::tag;
use crate::chart_host::DATA_GONE;
use crate::hint;
use crate::host::MacPowerPointHost;
use crate::sheet::{parts_of, series_in, Cell};
use crate::sources::{changes, part_name, TAG_SOURCE};
use cc_charts::gantt;
use cc_charts::pull::{reach, Reach};
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, CompiledSequenceChart, SequenceChartModel, SequenceData};
use cc_datasheet::{Datasheet, EvalValue};
use cc_office_com::{HostError, SelectionSnapshot};
use cc_ooxml::persistence::SlideContainerPackage;
use cc_ooxml::xlsx::XlsxSheet;
use cc_ooxml::TAG_SHAPE_ID;
use serde::Serialize;

/// The number of the selected part, and how far it can be pulled.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pull {
    row: usize,
    col: usize,
    value: f64,
    text: String,
    /// Why this number stays as it is.
    lock: Option<String>,
    #[serde(flatten)]
    reach: Reach,
    total_of: Option<TotalOf>,
}

/// The number over a stack: its shape, and the sum of the other parts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TotalOf {
    shape_id: u32,
    rest: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trace {
    /// "EU5, FY27E" and "255 → 210", or "Pilot starts" and "19 Aug → 2 Sep".
    pub(crate) part: String,
    pub(crate) change: String,
    pub(crate) note: Option<String>,
    pub(crate) can_undo: bool,
}

/// The last pull or move in a chart.
pub(crate) struct Pulled {
    deck: String,
    slide_id: u32,
    element_id: String,
    part: String,
    change: String,
    note: Option<String>,
    /// The number of our edit.
    edit: usize,
    after: Stored,
}

/// A chart and its sheet, as the slide keeps them.
type Stored = (Option<serde_json::Value>, Option<XlsxSheet>);

fn stored(pkg: &SlideContainerPackage, element_id: &str) -> Option<Stored> {
    let chart = pkg.model.objects.iter().find(|o| o.element_id == element_id)?;
    Some((chart.chart_config.clone(), pkg.datasheet.sheet_by_name(chart.sheet_name.as_deref().unwrap_or(element_id)).cloned()))
}

impl Pulled {
    fn is_in(&self, slide_id: u32, element_id: &str) -> bool {
        self.slide_id == slide_id && self.element_id == element_id
    }
}

/// `None` for a cell that has no number, and for a part that has no clear way to go.
fn pull_of(model: &SequenceChartModel, ds: &Datasheet, data: &SequenceData, chart: &CompiledSequenceChart, is_linked: bool, (row, col): Cell) -> Option<Pull> {
    let value = match ds.get_eval(row, col) {
        EvalValue::Number(value) => value,
        EvalValue::Empty => 0.0,
        _ => return None,
    };
    let raw = ds.get_raw(row, col).trim();
    let lock = match raw.starts_with('=') {
        _ if is_linked => Some("This number comes from a workbook. Change it there.".into()),
        true => Some(format!("This number is worked out: {raw}. Change it in the sheet.")),
        false => None,
    };
    let reach = reach(model, data, chart, series_in(ds, data, row)?, col.checked_sub(1)?)?;
    Some(Pull { row, col, value, text: model.format_value(value), lock, reach, total_of: None })
}

/// What a hand can do with the selected part.
pub(crate) fn offered(model: &SequenceChartModel, ds: &Datasheet, data: &SequenceData, chart: &CompiledSequenceChart, snap: &SelectionSnapshot, element_id: &str) -> Option<Pull> {
    let [selected] = snap.selected_shape_ids[..] else { return None };
    let names = snap.shapes.iter().filter(|s| s.shape_id == selected).filter_map(|s| Some((tag(s, TAG_SHAPE_ID)?, selected)));
    let part = parts_of(element_id, ds, names).pop()?;
    let shape = |part: &str| snap.shapes.iter().find(|s| tag(s, TAG_SHAPE_ID).and_then(|id| part_name(id, element_id)) == Some(part));
    let is_linked = shape("frame").is_some_and(|frame| tag(frame, TAG_SOURCE).is_some());
    let mut pull = pull_of(model, ds, data, chart, is_linked, (part.row, part.col?))?;
    let column = pull.col - 1;
    let total = shape(&format!("tot_{column}")).filter(|_| !model.kind.is_waterfall());
    pull.total_of = total.map(|s| TotalOf { shape_id: s.shape_id, rest: data.series.iter().map(|s| s.values[column]).sum::<f64>() - pull.value });
    Some(pull)
}

impl MacPowerPointHost {
    pub(crate) fn pull_value(&self, element_id: &str, cell: Cell, value: f64) -> Result<(), HostError> {
        let slide_id = self.active_slide()?.get_u32("SlideID")?;
        let mut pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        let is_linked = self.frame_of(slide_id, element_id).is_ok_and(|frame| self.tag_on(&frame, TAG_SOURCE).is_some());
        self.pull_in(slide_id, &mut pkg, element_id, is_linked, cell, value)
    }

    fn pull_in(&self, slide_id: u32, pkg: &mut SlideContainerPackage, element_id: &str, is_linked: bool, cell: Cell, value: f64) -> Result<(), HostError> {
        let (mut model, mut ds) = self.open_chart(slide_id, pkg, element_id)?;
        let was = extract_series_from_datasheet(&ds);
        let chart = compile_sequence_chart(&model, &was, None);
        let pull = pull_of(&model, &ds, &was, &chart, is_linked, cell).ok_or_else(|| hint("This number cannot be pulled. Type it in the sheet."))?;
        if let Some(why) = &pull.lock {
            return Err(hint(why));
        }
        let slack = pull.reach.step * 1e-6;
        if !(pull.reach.least - slack..=pull.reach.most + slack).contains(&value) {
            return Err(hint("This number does not fit on the scale of the chart. Type it in the sheet."));
        }
        let series = series_in(&ds, &was, cell.0);
        ds.set_cell(cell.0, cell.1, EvalValue::Number(value).display_string(None));
        let now = extract_series_from_datasheet(&ds);
        // A number that looks the same keeps the decimals behind it.
        let Some(new) = changes(&model, &was, &now).into_iter().find(|c| (Some(c.series), c.column + 1) == (series, cell.1)) else { return Ok(()) };
        model.held_axis = chart.map.held;
        self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, pkg)?;
        let (part, change) = (format!("{}, {}", was.series[new.series].name, was.categories[new.column]), format!("{} → {}", new.old, new.new));
        self.leave_trace(slide_id, pkg, element_id, part, change, None);
        Ok(())
    }

    /// `days` are the first one and the one after the last, counted from `first_day`.
    pub(crate) fn move_plan_item(&self, element_id: &str, first_day: &str, row: u32, days: (i64, i64), lane: Option<usize>) -> Result<(), HostError> {
        let slide_id = self.active_slide()?.get_u32("SlideID")?;
        let mut pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        self.move_in(slide_id, &mut pkg, element_id, first_day, row, days, lane)
    }

    #[allow(clippy::too_many_arguments)]
    fn move_in(&self, slide_id: u32, pkg: &mut SlideContainerPackage, element_id: &str, first_day: &str, row: u32, days: (i64, i64), lane: Option<usize>) -> Result<(), HostError> {
        let (mut model, mut ds) = self.open_chart(slide_id, pkg, element_id)?;
        let Some(moved) = gantt::move_item(&mut model, &mut ds, row, first_day, days, lane).map_err(hint)? else { return Ok(()) };
        self.recompile_chart_on_slide(slide_id, element_id, &mut model, &ds, pkg)?;
        self.leave_trace(slide_id, pkg, element_id, moved.part, moved.change, moved.lost_formula.then(|| "formula replaced".into()));
        if let Some(row) = moved.new_row {
            self.select_decoration(&self.active_slide()?, element_id, row);
        }
        Ok(())
    }

    /// Right after the edit that it is about.
    pub(crate) fn leave_trace(&self, slide_id: u32, pkg: &SlideContainerPackage, element_id: &str, part: String, change: String, note: Option<String>) {
        self.remember_step();
        let deck = self.deck_path();
        // The slide can give a number back with another last digit.
        let after = pkg.encode_cfb().and_then(|bytes| SlideContainerPackage::decode_auto(&bytes)).ok().and_then(|pkg| stored(&pkg, element_id));
        let mut all = self.pulled.borrow_mut();
        all.retain(|p| !p.is_in(slide_id, element_id));
        if let (Ok(deck), Some(after)) = (deck, after) {
            all.push(Pulled { deck, slide_id, element_id: element_id.into(), part, change, note, edit: self.edits.get(), after });
        }
    }

    /// Gone after the next change of the chart. A change somewhere else leaves it there, but Undo would mean that one.
    pub(crate) fn trace_of(&self, pkg: &SlideContainerPackage, slide_id: u32, element_id: &str) -> Option<Trace> {
        if self.pulled.borrow().is_empty() {
            return None;
        }
        let deck = self.deck_path().ok()?;
        let mut all = self.pulled.borrow_mut();
        let at = all.iter().position(|p| p.is_in(slide_id, element_id) && p.deck == deck)?;
        if stored(pkg, element_id).as_ref() != Some(&all[at].after) {
            all.remove(at);
            return None;
        }
        let Pulled { part, change, note, edit, .. } = &all[at];
        Some(Trace { part: part.clone(), change: change.clone(), note: note.clone(), can_undo: self.is_last_step(*edit) })
    }

    pub(crate) fn close_trace(&self, element_id: &str) {
        let slide_id = self.active_slide_id().unwrap_or(0);
        self.pulled.borrow_mut().retain(|p| !p.is_in(slide_id, element_id));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::sheet::tests::{chart, package, sheet, ID};
    use cc_charts::sequence::{starter_datasheet, LabelContentMode, SequenceChartKind};
    use cc_charts::style::Look;
    use cc_office_com::{RectPt, SelectionKind, ShapeOp, ShapeSnapshot};
    use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ROLE};
    use serde_json::{json, Value};
    use SequenceChartKind::*;

    pub(crate) const SLIDE: &[(&str, i32)] = &[("Count", 0), ("SlideID", 256), ("Id", 2), ("ViewType", 9)];
    const NEXT: &[(&str, i32)] = &[("Count", 0), ("SlideID", 257), ("Id", 2), ("ViewType", 9)];
    pub(crate) const PLAN: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("GetLabelMso", "Undo Run Macro")];
    const OTHER: &[(&str, &str)] = &[("FullName", "/Other.pptx"), ("GetLabelMso", "Undo Run Macro")];
    const LINK: &str = r#"{"path":"/Data/Sales.xlsx","sheet":"Data","cells":"Data!A1:E5","is_turned":false,"hash":1}"#;

    pub(crate) fn sales() -> Datasheet {
        sheet(&[
            &["$M", "FY24", "FY25", "FY26E", "FY27E"],
            &["US", "290", "360", "430", "510"],
            &["EU5", "185", "200", "225", "255"],
            &["Japan", "70", "$85", "n/a", ""],
            &["Rest of world", "40", "=B5+5", "60", "80"],
            &["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=SUM(D2:D5)", "=SUM(E2:E5)"],
        ])
    }

    /// What the canvas hears about this chart when these of its parts are selected.
    pub(crate) fn context(model: &SequenceChartModel, ds: &Datasheet, selected: &[&str], source: Option<&str>) -> Value {
        let pkg = package(model, ds);
        let snap = slide_with(model, ds, selected, source);
        let first = snap.shapes.iter().find(|s| Some(&s.shape_id) == snap.selected_shape_ids.first()).unwrap();
        serde_json::to_value(MacPowerPointHost::context_in(&pkg, &snap, first, ID.into()).unwrap()).unwrap()
    }

    #[test]
    fn a_chart_offers_no_tool_that_does_nothing() {
        let offers = |kind| {
            let ds = starter_datasheet(ID, kind);
            let context = context(&chart(kind), &ds, &["frame"], None);
            ["has_numbers", "can_reorder"].map(|tool| context[tool].as_bool().unwrap())
        };
        assert_eq!([StackedColumn, Scatter].map(offers), [[true, true], [true, false]]);
        assert_eq!([Gantt, ForestPlot, KaplanMeier].map(offers), [[false; 2]; 3]);
    }

    pub(crate) fn slide_with(model: &SequenceChartModel, ds: &Datasheet, selected: &[&str], source: Option<&str>) -> SelectionSnapshot {
        let drawn = compile_sequence_chart(model, &extract_series_from_datasheet(ds), None);
        let bounds = model.bounds_pt;
        let frame = [(format!("{ID}_frame"), "chart_frame", bounds)];
        let parts = drawn.fallback_geometry_shapes.iter().chain(&drawn.overlay_shapes).map(|s| (s.cc_shape_id.clone(), s.role.as_str(), s.bounds_pt));
        let shapes: Vec<ShapeSnapshot> = frame.into_iter().chain(parts).zip(1..).map(|((name, role, at), shape_id)| {
            let mut tags = vec![(TAG_ELEMENT_ID, ID), (TAG_SHAPE_ID, name.as_str()), (TAG_SHAPE_ROLE, role)];
            tags.extend(source.filter(|_| role == "chart_frame").map(|link| (TAG_SOURCE, link)));
            serde_json::from_value(json!({
                "shape_id": shape_id, "name": name, "bounds_pt": RectPt { left: at.left, top: at.top, width: at.width, height: at.height },
                "z_order": shape_id, "has_text": false, "tags": tags,
            })).unwrap()
        }).collect();
        let id_of = |part: &&str| shapes.iter().find(|s| tag(s, TAG_SHAPE_ID).and_then(|id| part_name(id, ID)) == Some(part)).unwrap_or_else(|| panic!("no {part}")).shape_id;
        let selected_shape_ids = selected.iter().map(id_of).collect();
        SelectionSnapshot { active_slide_id: 256, active_slide_index: 3, zoom_percent: 80.0, selection_kind: SelectionKind::Shapes, selected_shape_ids, shapes }
    }

    fn pull(model: &SequenceChartModel, ds: &Datasheet, part: &str) -> Value {
        context(model, ds, &[part], None)["pull"].clone()
    }

    #[test]
    fn a_point_of_a_scatter_and_a_number_of_an_area_offer_no_pull() {
        for (kind, part) in [(Scatter, "fb_p0"), (Bubble, "fb_p0"), (Area, "lbl_s0_c1")] {
            assert_eq!(pull(&chart(kind), &starter_datasheet(ID, kind), part), Value::Null, "{kind:?}");
        }
    }

    #[test]
    fn a_selected_part_says_its_number_and_how_far_it_goes() {
        let model = chart(StackedColumn);
        let eu5 = pull(&model, &sales(), "fb_s1_c3");
        assert_eq!([&eu5["row"], &eu5["col"], &eu5["value"], &eu5["text"], &eu5["lock"]], [&json!(2), &json!(4), &json!(255.0), &json!("$255M"), &json!(null)]);
        assert_eq!([&eu5["step"], &eu5["decimals"], &eu5["is_h"]], [&json!(1.0), &json!(0), &json!(false)]);
        let per_pt = eu5["per_pt"].as_f64().unwrap();
        assert!(per_pt < 0.0 && eu5["top"].as_f64() < eu5["zero"].as_f64(), "up is a smaller place on the slide");
        // The parts beside it are 510 and 80.
        let slide = slide_with(&model, &sales(), &["tot_3"], None);
        assert_eq!(eu5["total_of"], json!({ "shape_id": slide.selected_shape_ids[0], "rest": 590.0 }));
        assert_eq!(eu5["ticks"][1][1], json!("$50M"));
        // Typed with its unit, and with nothing in the cell.
        assert_eq!(pull(&model, &sales(), "fb_s2_c1")["value"], json!(85.0));
        let side_by_side = pull(&chart(ClusteredColumn), &sales(), "fb_s2_c3");
        assert_eq!([&side_by_side["value"], &side_by_side["total_of"]], [&json!(0.0), &json!(null)]);
        assert_eq!(pull(&chart(ClusteredColumn), &sales(), "fb_s2_c2"), json!(null), "a word is not written over");
        // Without the numbers over the stacks there is nothing to change with it.
        assert_eq!(pull(&SequenceChartModel { show_totals: false, ..model }, &sales(), "fb_s1_c3")["total_of"], json!(null));
        assert_eq!(pull(&chart(Waterfall), &starter_datasheet(ID, Waterfall), "fb_s0_c2")["total_of"], json!(null), "it says the number of the step itself");
    }

    #[test]
    fn a_linked_or_computed_number_is_locked() {
        let model = chart(StackedColumn);
        let worked_out = "This number is worked out: =B5+5. Change it in the sheet.";
        let from_excel = "This number comes from a workbook. Change it there.";
        assert_eq!(pull(&model, &sales(), "fb_s3_c1")["lock"], json!(worked_out));
        // Also when the workbook or its cells are lost, and with a link that a newer version wrote.
        for link in [LINK, "{}"] {
            assert_eq!(context(&model, &sales(), &["fb_s1_c3"], Some(link))["pull"]["lock"], json!(from_excel));
        }
        // The canvas keeps to that, and so does whoever writes.
        let refused = |is_linked: bool, cell: Cell| {
            let mut pkg = package(&model, &sales());
            let before = pkg.clone();
            let (calls, answer) = with_fake(None, SLIDE, |app| {
                fake_says(SLIDE, PLAN);
                fake_host(app).pull_in(256, &mut pkg, ID, is_linked, cell, 100.0).map_err(|err| err.to_string())
            });
            assert_eq!((pkg, times(&calls, "Run")), (before, 0));
            answer.unwrap_err()
        };
        assert_eq!([refused(false, (4, 2)), refused(true, (2, 4))], [worked_out, from_excel]);
    }

    #[test]
    fn a_pull_needs_one_part_with_a_number() {
        let model = chart(StackedColumn);
        for selected in [&["fb_s1_c3", "fb_s0_c3"][..], &["lbl_s1_c3"], &["tot_3"], &["frame"], &["cat_1"]] {
            assert_eq!(context(&model, &sales(), selected, None)["pull"], json!(null), "{selected:?}");
        }
        assert_eq!(pull(&chart(Waterfall), &starter_datasheet(ID, Waterfall), "fb_tot_c5"), json!(null), "a total that is worked out");
        assert_eq!(pull(&chart(Stacked100Column), &sales(), "fb_s1_c3"), json!(null));
    }

    /// Pulls in a deck, and gives back the calls, the package and what was said.
    fn pulled_to(model: &SequenceChartModel, ds: &Datasheet, cell: Cell, value: f64, then: impl FnOnce(&MacPowerPointHost, &SlideContainerPackage)) -> (usize, SlideContainerPackage, Result<(), String>) {
        let mut pkg = package(model, ds);
        let (calls, answer) = with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            let answer = host.pull_in(256, &mut pkg, ID, false, cell, value);
            then(&host, &pkg);
            answer.map_err(|err| err.to_string())
        });
        (times(&calls, "Run"), pkg, answer)
    }

    pub(crate) fn opened(pkg: &SlideContainerPackage) -> (SequenceChartModel, Datasheet) {
        (serde_json::from_value(pkg.model.objects[0].chart_config.clone().unwrap()).unwrap(), Datasheet::from_xlsx_sheet(pkg.datasheet.sheet_by_name(ID).unwrap()))
    }

    #[test]
    fn a_pull_is_one_undo_step() {
        let model = chart(StackedColumn);
        let (steps, pkg, answer) = pulled_to(&model, &sales(), (2, 4), 210.0, |_, _| ());
        assert_eq!((steps, answer), (1, Ok(())));
        let (after, ds) = opened(&pkg);
        let scale = compile_sequence_chart(&model, &extract_series_from_datasheet(&sales()), None).map.held;
        assert_eq!(after, SequenceChartModel { held_axis: scale, ..model.clone() });
        assert!(scale.is_some());
        let mut wanted = sales();
        wanted.set_cell(2, 4, "210");
        assert_eq!(ds.cells, opened(&package(&model, &wanted)).1.cells, "no other cell is another one, and the formulas are still there");
        assert_eq!(ds.get_raw(5, 4), "=SUM(E2:E5)");
    }

    #[test]
    fn a_number_out_of_reach_is_not_written() {
        let model = chart(StackedColumn);
        let reach = pull(&model, &sales(), "fb_s1_c3");
        let most = (reach["top"].as_f64().unwrap() - reach["zero"].as_f64().unwrap()) * reach["per_pt"].as_f64().unwrap();
        for (cell, value, is_written) in [((2, 4), most, true), ((2, 4), 0.0, true), ((2, 4), most + 1.0, false), ((2, 4), -1.0, false), ((5, 4), 1.0, false), ((2, 0), 1.0, false), ((0, 1), 1.0, false), ((9, 9), 1.0, false)] {
            let (steps, pkg, answer) = pulled_to(&model, &sales(), cell, value, |_, _| ());
            assert_eq!((steps, answer.is_ok()), (usize::from(is_written), is_written), "{cell:?} {value}: {answer:?}");
            assert_eq!(pkg == package(&model, &sales()), !is_written);
        }
    }

    /// The hand can come back to where it started.
    #[test]
    fn the_same_number_as_shown_keeps_the_decimals_behind_it() {
        let mut ds = sales();
        ds.set_cell(2, 4, "254.6");
        let (steps, pkg, answer) = pulled_to(&chart(StackedColumn), &ds, (2, 4), 255.0, |host, pkg| assert_eq!(host.trace_of(pkg, 256, ID), None));
        assert_eq!((steps, answer), (0, Ok(())));
        assert_eq!(opened(&pkg).1.get_raw(2, 4), "254.6");
    }

    /// What the slide gives back later.
    fn read(pkg: &SlideContainerPackage) -> SlideContainerPackage {
        SlideContainerPackage::decode_auto(&pkg.encode_cfb().unwrap()).unwrap()
    }

    #[test]
    fn a_pull_that_was_undone_before_anybody_looked_leaves_no_trace() {
        pulled_to(&chart(StackedColumn), &sales(), (2, 4), 210.0, |host, _| {
            assert_eq!(host.trace_of(&read(&package(&chart(StackedColumn), &sales())), 256, ID), None);
        }).2.unwrap();
    }

    #[test]
    fn a_trace_stays_until_the_next_change_of_its_chart() {
        let trace = |can_undo: bool| Some(Trace { part: "EU5, FY27E".into(), change: "$255M → $210M".into(), note: None, can_undo });
        let mut ran = 0;
        pulled_to(&chart(StackedColumn), &sales(), (2, 4), 210.0, |host, pkg| {
            let look = |pkg: &SlideContainerPackage| host.trace_of(&read(pkg), 256, ID);
            assert_eq!(look(pkg), trace(true));
            assert_eq!([host.trace_of(pkg, 257, ID), host.trace_of(pkg, 256, "cc_chart_2")], [None, None], "another slide, another chart");
            fake_says(SLIDE, OTHER);
            assert_eq!(look(pkg), None, "another deck");
            fake_says(SLIDE, PLAN);
            assert_eq!(look(pkg), trace(true), "back again");
            host.with_undo_transaction("", || ());
            assert_eq!(look(pkg), trace(false), "Undo would take back something else");
            // ⌘Z, another number, another color.
            let before = package(&chart(StackedColumn), &sales());
            assert_eq!([look(&before), look(pkg)], [None, None], "gone for good");
            ran += 1;
        }).2.unwrap();
        pulled_to(&chart(StackedColumn), &sales(), (2, 4), 210.0, |host, pkg| {
            assert_eq!(host.trace_of(&read(pkg), 256, ID), trace(true));
            let mut colored = read(pkg);
            colored.model.objects[0].chart_config.as_mut().unwrap()["title"] = json!("Sales");
            assert_eq!(host.trace_of(&colored, 256, ID), None);
            ran += 1;
        }).2.unwrap();
        pulled_to(&chart(StackedColumn), &sales(), (2, 4), 210.0, |host, pkg| {
            host.close_trace(ID);
            assert_eq!(host.trace_of(&read(pkg), 256, ID), None, "the × was clicked");
            ran += 1;
        }).2.unwrap();
        assert_eq!(ran, 3);
    }

    #[test]
    fn each_chart_keeps_the_trace_of_its_last_pull() {
        pulled_to(&chart(StackedColumn), &sales(), (2, 4), 210.0, |host, pkg| {
            let pkg = &read(pkg);
            assert!(host.trace_of(pkg, 256, ID).is_some());
            let mut other = package(&chart(ClusteredColumn), &sales());
            fake_says(NEXT, PLAN);
            host.pull_in(257, &mut other, ID, false, (1, 1), 300.0).unwrap();
            host.pull_in(257, &mut other, ID, false, (1, 1), 310.0).unwrap();
            let text = |trace: Option<Trace>| trace.map(|trace| (trace.part, trace.change, trace.can_undo));
            assert_eq!(text(host.trace_of(pkg, 256, ID)), Some(("EU5, FY27E".into(), "$255M → $210M".into(), false)));
            assert_eq!(text(host.trace_of(&read(&other), 257, ID)), Some(("US, FY24".into(), "$300M → $310M".into(), true)));
        }).2.unwrap();
    }

    #[test]
    fn another_change_of_the_chart_works_out_the_room_beside_it_again() {
        let mut model = chart(StackedColumn);
        model.held_axis = compile_sequence_chart(&model, &extract_series_from_datasheet(&sales()), None).map.held;
        let beside = |model: &SequenceChartModel| model.held_axis.unwrap().beside;
        assert!(beside(&model).is_some());
        let redrawn = |ds: &Datasheet| {
            let (mut model, mut pkg) = (model.clone(), package(&model, &sales()));
            with_fake(None, SLIDE, |app| fake_host(app).recompile_chart_on_slide(256, ID, &mut model, ds, &mut pkg).unwrap());
            model
        };
        assert_eq!(beside(&redrawn(&sales())), None, "a larger text needs more room there");
        let mut other = sales();
        other.set_cell(2, 4, "210");
        assert_eq!(redrawn(&other).held_axis, model.held_axis, "a pull");
    }

    #[test]
    fn the_message_of_the_canvas_is_understood() {
        let op: ShapeOp = serde_json::from_str(r#"{"op":"pull_value","element_id":"cc_chart_1","row":2,"col":4,"value":210}"#).unwrap();
        assert_eq!(op, ShapeOp::PullValue { element_id: "cc_chart_1".into(), row: 2, col: 4, value: 210.0 });
    }

    /// For the pictures of the Swift side.
    fn written(name: &str, context: Value) -> Value {
        if let Ok(folder) = std::env::var("CC_PULL_JSON") {
            std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string_pretty(&context).unwrap()).unwrap();
        }
        context
    }

    fn house(kind: SequenceChartKind) -> SequenceChartModel {
        let mut model = chart(kind);
        model.start_in(Look::HOUSE);
        model
    }

    #[test]
    fn a_chart_has_all_that_the_canvas_draws_of_a_pull() {
        let bridge = starter_datasheet(ID, Waterfall);
        for (name, model, ds, part) in [
            ("stacked_column", house(StackedColumn), sales(), "fb_s1_c3"),
            ("stacked_bar", house(StackedBar), sales(), "fb_s1_c3"),
            ("clustered_column", house(ClusteredColumn), sales(), "fb_s1_c3"),
            ("clustered_bar", house(ClusteredBar), sales(), "fb_s1_c3"),
            ("line", house(Line), sales(), "fb_mk_s1_3"),
            ("combo_line", house(Combo), sales(), "fb_mk_s3_3"),
            ("waterfall_gain", house(Waterfall), bridge.clone(), "fb_s0_c2"),
            ("waterfall_loss", house(Waterfall), bridge.clone(), "fb_s0_c4"),
            ("waterfall_turned_over", SequenceChartModel { upside_down: true, ..house(Waterfall) }, bridge.clone(), "fb_s0_c2"),
            ("waterfall_bar", house(WaterfallBar), bridge.clone(), "fb_s0_c2"),
            ("one_decimal", SequenceChartModel { decimals: 1, label_content: LabelContentMode::Value, ..house(StackedColumn) }, sales(), "fb_s1_c3"),
        ] {
            let context = written(name, context(&model, &ds, &[part], None));
            let pull = &context["pull"];
            assert!(pull["lock"].is_null() && !pull["ticks"].as_array().unwrap().is_empty(), "{name}: {pull}");
        }
        let model = house(StackedColumn);
        assert!(written("locked_from_excel", context(&model, &sales(), &["fb_s1_c3"], Some(LINK)))["pull"]["lock"].is_string());
        assert!(written("locked_formula", context(&model, &sales(), &["fb_s3_c1"], None))["pull"]["lock"].is_string());
        assert!(written("no_pull_share", context(&house(Stacked100Column), &sales(), &["fb_s1_c3"], None))["pull"].is_null());
        for (name, can_undo) in [("trace", true), ("trace_later", false)] {
            let mut after = context(&model, &sales(), &["fb_s1_c3"], None);
            after["trace"] = serde_json::to_value(Trace { part: "EU5, FY27E".into(), change: "255 → 210".into(), note: None, can_undo }).unwrap();
            written(name, after);
        }
    }

    /// The pilot is in row 5, from September 1 to January 31, on a calendar that starts on April 1.
    fn starter_plan() -> (SequenceChartModel, Datasheet) {
        (house(Gantt), starter_datasheet(ID, Gantt))
    }

    fn set_by_hand(model: &mut SequenceChartModel) {
        let range = json!({ "range": ["2026-04-01", "2027-04-01"], "is_range_fixed": true });
        model.gantt = serde_json::from_value(range).unwrap();
    }

    #[test]
    fn a_selected_item_of_a_plan_says_where_its_days_are() {
        let (model, ds) = starter_plan();
        let plan = |selected: &[&str]| context(&model, &ds, selected, None)["plan"].clone();
        let pilot = plan(&["deco_5_item"]);
        assert_eq!([&pilot["row"], &pilot["name"], &pilot["first_day"], &pilot["start"], &pilot["end"]], [&json!(5), &json!("Pilot"), &json!("2026-04-01"), &json!(153), &json!(306)]);
        assert_eq!(plan(&["deco_5_txt"]), pilot, "its text means the same");
        for selected in [&["deco_5_item", "deco_1_item"][..], &["deco_5_item", "deco_5_txt"], &["frame"], &["cell_0_0"], &["today"]] {
            assert_eq!(plan(selected), json!(null), "{selected:?}");
        }
        assert_eq!(context(&model, &ds, &["deco_5_item"], None)["pull"], json!(null));
        assert_eq!(context(&chart(StackedColumn), &sales(), &["fb_s1_c3"], None)["plan"], json!(null));
    }

    type Days = (i64, i64);

    /// Moves an item in a deck, and gives back the calls, the package and what was said.
    fn moved_to(model: &SequenceChartModel, ds: &Datasheet, row: u32, days: Days, lane: Option<usize>, then: impl FnOnce(&MacPowerPointHost, &SlideContainerPackage)) -> (Vec<String>, SlideContainerPackage, Result<(), String>) {
        let mut pkg = package(model, ds);
        let (calls, answer) = with_fake(None, SLIDE, |app| {
            fake_says(SLIDE, PLAN);
            let host = fake_host(app);
            let answer = host.move_in(256, &mut pkg, ID, "2026-04-01", row, days, lane);
            then(&host, &pkg);
            answer.map_err(|err| err.to_string())
        });
        (calls.into_iter().map(|call| call.0).filter(|name| name == "Run" || name == "Select").collect(), pkg, answer)
    }

    fn trace(part: &str, change: &str, note: Option<&str>) -> Option<Trace> {
        Some(Trace { part: part.into(), change: change.into(), note: note.map(String::from), can_undo: true })
    }

    #[test]
    fn a_move_in_a_plan_is_one_undo_step_and_leaves_a_trace() {
        let (model, mut ds) = starter_plan();
        // January 31 of 2027 is 46418 in Excel.
        for (end, days, lane, left) in [
            ("2027-01-31", (160, 306), None, trace("Pilot starts", "1 Sep → 8 Sep", None)),
            ("=46400+18", (167, 320), None, trace("Pilot starts", "1 Sep → 15 Sep", Some("formula replaced"))),
            ("=46400+18", (153, 306), Some(1), trace("Pilot", "Build → Design", Some("formula replaced"))),
        ] {
            ds.set_cell(5, 4, end);
            let (calls, _, answer) = moved_to(&model, &ds, 5, days, lane, |host, pkg| {
                assert_eq!(host.trace_of(&read(pkg), 256, ID), left);
                assert_eq!(host.trace_of(&read(&package(&model, &ds)), 256, ID), None, "undone");
            });
            assert_eq!((calls, answer), (vec!["Run".to_string()], Ok(())));
        }
    }

    #[test]
    fn a_move_that_changes_nothing_or_cannot_be_leaves_the_deck_alone() {
        let (mut model, ds) = starter_plan();
        set_by_hand(&mut model);
        for (days, lane, says) in [((153, 306), None, None), ((153, 306), Some(2), None), ((400, 500), None, Some("set by hand")), ((153, 306), Some(9), Some("lane"))] {
            let (calls, pkg, answer) = moved_to(&model, &ds, 5, days, lane, |host, pkg| assert_eq!(host.trace_of(pkg, 256, ID), None));
            assert_eq!((calls, pkg), (vec![], package(&model, &ds)), "{days:?} {lane:?}");
            assert_eq!(answer.err().map(|why| why.contains(says.unwrap())), says.map(|_| true));
        }
    }

    #[test]
    fn an_item_that_changed_its_lane_is_still_selected() {
        const FOUND: &[(&str, i32)] = &[("Count", 1), ("SlideID", 256), ("Id", 2), ("ViewType", 9)];
        const NAMED: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", "cc_chart_1_deco_8_txt")];
        let (model, ds) = starter_plan();
        let mut pkg = package(&model, &ds);
        let selects = |pkg: &mut SlideContainerPackage, days: Days, lane| {
            let (calls, _) = with_fake(None, FOUND, |app| {
                fake_says(FOUND, NAMED);
                fake_host(app).move_in(256, pkg, ID, "2026-04-01", 5, days, lane).unwrap();
            });
            times(&calls, "Select")
        };
        // Row 5 keeps its lane, and the item goes to row 8.
        assert_eq!([selects(&mut pkg, (160, 313), None), selects(&mut pkg, (160, 313), Some(1))], [0, 1]);
    }

    #[test]
    fn the_message_about_a_plan_is_understood() {
        let op = |lane: &str| serde_json::from_str::<ShapeOp>(&format!(r#"{{"op":"move_plan_item","element_id":"cc_chart_1","first_day":"2026-04-01","row":3,"start":-12,"end":131{lane}}}"#)).unwrap();
        let wanted = |lane| ShapeOp::MovePlanItem { element_id: "cc_chart_1".into(), first_day: "2026-04-01".into(), row: 3, start: -12, end: 131, lane };
        assert_eq!([op(""), op(r#","lane":null"#), op(r#","lane":2"#)], [wanted(None), wanted(None), wanted(Some(2))]);
    }

    #[test]
    fn a_plan_has_all_that_the_canvas_draws_of_a_move() {
        let (model, ds) = starter_plan();
        let mut fixed = model.clone();
        set_by_hand(&mut fixed);
        for (name, model, part) in [("plan_bar", &model, "deco_5_item"), ("plan_milestone", &model, "deco_2_item"), ("plan_fixed", &fixed, "deco_5_item")] {
            let context = written(name, context(model, &ds, &[part], None));
            assert_eq!([&context["plan"]["has_end"], &context["plan"]["is_fixed"]], [&json!(name != "plan_milestone"), &json!(name == "plan_fixed")]);
        }
        moved_to(&model, &ds, 5, (167, 320), None, |host, pkg| {
            let (model, ds) = opened(pkg);
            let mut after = context(&model, &ds, &["deco_5_item"], None);
            after["trace"] = serde_json::to_value(host.trace_of(&read(pkg), 256, ID)).unwrap();
            assert_eq!(written("plan_trace", after)["trace"], json!({ "part": "Pilot starts", "change": "1 Sep → 15 Sep", "note": null, "can_undo": true }));
        }).2.unwrap();
    }
}
