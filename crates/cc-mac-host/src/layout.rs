//! Shapes that keep the same width or height, and scaling and painting a selection.
//!
//! Each shape carries the name of its lock, and what one of them gets, the others get too. PowerPoint resizes only what is
//! selected, so `links::follow_links` finds out and does both in one step.

use crate::arrange::{object_ids, tag, Arrange, NOTHING_SELECTED};
use crate::com::{ComDispatch, ComVariant};
use crate::dialog::{Answer, Dialog, DialogField};
use crate::elements::dispatch;
use crate::hint;
use crate::host::MacPowerPointHost;
use crate::links::TAG_LINK;
use crate::smart::{cell, new_grid_name};
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::TAG_ELEMENT_ID;

/// The locks of a shape: its width and its height.
const TAG_SAME: [&str; 2] = ["CC_SAME_WIDTH", "CC_SAME_HEIGHT"];
/// PowerPoint stores sizes as f32.
const TOLERANCE_PT: f64 = 0.01;
pub(crate) const MSO_GROUP: i32 = 6;
const PP_AUTO_SIZE_NONE: i32 = 0;
const PP_AUTO_SIZE_SHAPE_TO_FIT_TEXT: i32 = 1;

fn side(b: &RectPt, side: usize) -> f64 {
    [b.width, b.height][side]
}

fn lock(shape: &ShapeSnapshot, side: usize) -> Option<&str> {
    tag(shape, TAG_SAME[side]).filter(|name| !name.is_empty())
}

/// The new places of the shapes whose lock got another size since `was`. The first resized one of a lock counts.
pub(crate) fn mates(was: &[ShapeSnapshot], now: &[ShapeSnapshot]) -> Vec<(u32, RectPt)> {
    let differs = |a: &RectPt, b: &RectPt, i: usize| (side(a, i) - side(b, i)).abs() > TOLERANCE_PT;
    let is_resized = |s: &ShapeSnapshot, i: usize| was.iter().any(|w| w.shape_id == s.shape_id && differs(&w.bounds_pt, &s.bounds_pt, i));
    let wanted = |s: &ShapeSnapshot, i: usize| {
        let name = lock(s, i)?;
        now.iter().find(|leader| lock(leader, i) == Some(name) && is_resized(leader, i)).map(|leader| leader.bounds_pt)
    };
    let new_place = |s: &ShapeSnapshot| {
        let [width, height] = [0, 1].map(|i| wanted(s, i).filter(|to| differs(to, &s.bounds_pt, i)).map(|to| side(&to, i)));
        let to = RectPt { width: width.unwrap_or(s.bounds_pt.width), height: height.unwrap_or(s.bounds_pt.height), ..s.bounds_pt };
        (width.is_some() || height.is_some()).then_some((s.shape_id, to))
    };
    now.iter().filter_map(new_place).collect()
}

/// The selected shapes that can keep a size. A chart, a box of a grid and a connector have rules of their own.
fn lockable(snap: &SelectionSnapshot) -> Vec<&ShapeSnapshot> {
    let shape = |id: u32| snap.shapes.iter().find(|s| s.shape_id == id);
    let is_plain = |s: &&ShapeSnapshot| tag(s, TAG_ELEMENT_ID).is_none() && tag(s, TAG_LINK).is_none() && cell(s).is_none();
    object_ids(snap).into_iter().filter_map(shape).filter(is_plain).collect()
}

/// Whether the selected shapes keep the same width, and the same height.
pub(crate) fn locks_of(snap: &SelectionSnapshot) -> [bool; 2] {
    let shapes = lockable(snap);
    [0, 1].map(|i| shapes.first().and_then(|s| lock(s, i)).is_some_and(|name| shapes.iter().all(|s| lock(s, i) == Some(name))))
}

/// The same picture in another size, with the top left corner in place.
fn scaled(rects: &[RectPt], factor: f64) -> Vec<RectPt> {
    let area = crate::arrange::union(rects);
    let scale = |r: &RectPt| RectPt {
        left: area.left + (r.left - area.left) * factor,
        top: area.top + (r.top - area.top) * factor,
        width: r.width * factor,
        height: r.height * factor,
    };
    rects.iter().map(scale).collect()
}

/// "80", "80 %" and "112,5" as a factor. `None` outside of 10 to 400 percent.
fn percent(typed: &str) -> Option<f64> {
    let number: f64 = typed.trim().trim_end_matches('%').trim_end().replace(',', ".").parse().ok()?;
    (10.0..=400.0).contains(&number).then_some(number / 100.0)
}

/// The shape to paint from and those to paint. Charts and symbols draw themselves.
fn paint_plan(snap: &SelectionSnapshot) -> Option<(u32, Vec<u32>)> {
    let draws_itself = |s: &ShapeSnapshot| tag(s, TAG_ELEMENT_ID).is_some() || cell(s).is_some_and(|c| c.slot.is_some());
    let mut ids = object_ids(snap);
    ids.retain(|id| !snap.shapes.iter().any(|s| s.shape_id == *id && draws_itself(s)));
    (ids.len() > 1).then(|| (ids.remove(0), ids))
}

impl MacPowerPointHost {
    /// Gives the selected objects the size of the first one and keeps it that way, or lets them go when they have it.
    pub fn toggle_same(&self, action: Arrange) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let sides: Vec<usize> = [Arrange::SameHeight, Arrange::SameWidth].iter().enumerate().filter(|(_, other)| action != **other).map(|(i, _)| i).collect();
        let is_on = sides.iter().all(|i| locks_of(&snap)[*i]);
        let shapes = lockable(&snap);
        let slide = self.active_slide()?;
        self.edit_step(|| {
            for &i in &sides {
                let name = shapes.first().and_then(|s| lock(s, i)).map_or_else(new_grid_name, str::to_string);
                for s in shapes.iter().filter(|_| is_on || shapes.len() > 1) {
                    let shape = self.find_shape_by_id(&slide, s.shape_id)?;
                    if is_on {
                        shape.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(TAG_SAME[i], self.app.ops())])?;
                        continue;
                    }
                    self.set_tag(&shape, TAG_SAME[i], &name)?;
                    // A box that fits its text cannot keep a size. A picture has no text.
                    if let Some(frame) = shape.get_dispatch("TextFrame").ok().filter(|f| f.get_i32("AutoSize") == Ok(PP_AUTO_SIZE_SHAPE_TO_FIT_TEXT)) {
                        frame.put_prop("AutoSize", ComVariant::from_i32(PP_AUTO_SIZE_NONE, self.app.ops()))?;
                    }
                }
            }
            // A picture keeps its proportions and gets another size than asked. That is no reason to resize the others.
            crate::links::forget_looks();
            if is_on { Ok(()) } else { self.arrange_selection(action) }
        })
    }

    pub(crate) fn scale_dialog(&self) -> Dialog {
        Dialog {
            id: "scale",
            title: "Scale".into(),
            text: "Makes the selection larger or smaller as one picture. Enter 10 to 400 percent.".into(),
            ok: "Scale",
            ask: "Scale to {percent} % {text}",
            fields: vec![
                DialogField { key: "percent", kind: "percent", label: "Size in %", value: "80".into(), ..DialogField::default() },
                DialogField { key: "text", kind: "check", label: "Scale text, margins and lines too", value: "true".into(), ..DialogField::default() },
            ],
            ..Dialog::default()
        }
    }

    /// `false` when what was entered is no percentage.
    pub(crate) fn scale_selection(&self, answer: &Answer) -> Result<bool, HostError> {
        let entered = |key: &str| answer.values.get(key).map(String::as_str).unwrap_or_default();
        let Some(factor) = percent(entered("percent")) else { return Ok(false) };
        let snap = self.selection_snapshot()?;
        // The question stays open while the user goes to another slide.
        if object_ids(&snap).is_empty() {
            return Err(hint(NOTHING_SELECTED));
        }
        let slide = self.active_slide()?;
        self.edit_step(|| {
            // Before the size: a table or a box that fits its text cannot get smaller than the text.
            if entered("text") == "true" {
                for id in object_ids(&snap) {
                    let is_chart = snap.shapes.iter().any(|s| s.shape_id == id && tag(s, TAG_ELEMENT_ID).is_some());
                    if !is_chart {
                        self.scale_text(&self.find_shape_by_id(&slide, id)?, factor)?;
                    }
                }
            }
            self.place_selection(&snap, |before| Ok(scaled(before, factor)))
        })?;
        Ok(true)
    }

    /// The shapes in a group and the cells of a table; otherwise the shape itself.
    pub(crate) fn leaves(&self, shape: &ComDispatch) -> Result<Vec<ComDispatch>, HostError> {
        let ops = self.app.ops();
        let mut leaves = Vec::new();
        if shape.get_i32("Type") == Ok(MSO_GROUP) {
            for item in self.items(&shape.get_dispatch("GroupItems")?)? {
                leaves.extend(self.leaves(&item)?);
            }
        } else if shape.get_i32("HasTable").is_ok_and(|v| v != 0) {
            let table = shape.get_dispatch("Table")?;
            let count = |name: &str| table.get_dispatch(name)?.get_i32("Count");
            let columns = count("Columns")?;
            for (row, column) in (1..=count("Rows")?).flat_map(|r| (1..=columns).map(move |c| (r, c))) {
                let at = [row, column].map(|v| ComVariant::from_i32(v, ops));
                leaves.push(dispatch(table.call_get_with_args("Cell", &at)?, "Table.Cell")?.get_dispatch("Shape")?);
            }
        } else {
            leaves.push(shape.clone());
        }
        Ok(leaves)
    }

    fn scale_text(&self, shape: &ComDispatch, factor: f64) -> Result<(), HostError> {
        let ops = self.app.ops();
        let scale = |owner: &ComDispatch, name: &str| match owner.get_f64(name) {
            Ok(v) if v > 0.0 => owner.put_prop(name, ComVariant::from_f32((v * factor) as f32, ops)),
            _ => Ok(()),
        };
        for part in self.leaves(shape)? {
            if let Some(line) = part.get_dispatch("Line").ok().filter(|line| line.get_i32("Visible").is_ok_and(|v| v != 0)) {
                scale(&line, "Weight")?;
            }
            if !part.get_i32("HasTextFrame").is_ok_and(|v| v != 0) {
                continue;
            }
            let frame = part.get_dispatch("TextFrame")?;
            for margin in ["MarginLeft", "MarginRight", "MarginTop", "MarginBottom"] {
                scale(&frame, margin)?;
            }
            let text = frame.get_dispatch("TextRange")?;
            let runs = |args: &[ComVariant]| dispatch(text.call_get_with_args("Runs", args)?, "Runs");
            let count = runs(&[])?.get_i32("Count")?;
            // An empty box has no runs, but a font for what will be typed.
            for i in count.min(1)..=count {
                let run = if i == 0 { text.clone() } else { runs(&[ComVariant::from_i32(i, ops)])? };
                scale(&run.get_dispatch("Font")?, "Size")?;
            }
        }
        Ok(())
    }

    /// Paints the format of the first selected shape onto the others: fill, line, shadow, font and margins.
    pub fn paint_selection(&self) -> Result<(), HostError> {
        let Some((from, onto)) = paint_plan(&self.selection_snapshot()?) else {
            return Err(hint("Select the shape with the look you want first, then add the others with Shift."));
        };
        let slide = self.active_slide()?;
        self.edit_step(|| {
            self.find_shape_by_id(&slide, from)?.call_method("PickUp", &[])?;
            for id in onto {
                self.find_shape_by_id(&slide, id)?.call_method("Apply", &[])?;
            }
            // Another font size makes a box of a grid grow.
            self.tidy_boxes()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use crate::smart::TAG_CELL;
    use cc_office_com::SelectionKind;

    fn shape(shape_id: u32, width: f64, height: f64, tags: &[(&str, &str)]) -> ShapeSnapshot {
        ShapeSnapshot {
            shape_id,
            name: String::new(),
            bounds_pt: RectPt { left: 10.0 * shape_id as f64, top: 5.0, width, height },
            z_order: shape_id as i32,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: true,
            text: None,
            tags: tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    fn selected(shapes: Vec<ShapeSnapshot>, ids: &[u32]) -> SelectionSnapshot {
        SelectionSnapshot { active_slide_id: 1, active_slide_index: 1, zoom_percent: 100.0, selected_shape_ids: ids.to_vec(), selection_kind: SelectionKind::Shapes, shapes }
    }

    const W: &str = TAG_SAME[0];
    const H: &str = TAG_SAME[1];

    #[test]
    fn the_others_of_a_lock_get_the_new_size_and_stay_in_place() {
        let was = vec![shape(1, 100.0, 40.0, &[(W, "a")]), shape(2, 100.0, 60.0, &[(W, "a"), (H, "b")]), shape(3, 90.0, 60.0, &[(H, "b")]), shape(4, 100.0, 40.0, &[])];
        assert!(mates(&was, &was).is_empty());
        let mut now = was.clone();
        (now[0].bounds_pt.width, now[0].bounds_pt.height, now[0].bounds_pt.left) = (150.0, 80.0, 0.0);
        assert_eq!(mates(&was, &now), [(2, RectPt { left: 20.0, top: 5.0, width: 150.0, height: 60.0 })], "its height is not locked");
        now[1].bounds_pt = RectPt { left: 20.0, top: 5.0, width: 150.0, height: 70.0 };
        assert_eq!(mates(&was, &now), [(3, RectPt { left: 30.0, top: 5.0, width: 90.0, height: 70.0 })], "resized along with it");
    }

    #[test]
    fn a_lock_only_acts_when_one_of_its_shapes_gets_another_size() {
        let odd = vec![shape(1, 100.0, 40.0, &[(W, "a")]), shape(2, 70.0, 40.0, &[(W, "a")])];
        let mut now = odd.clone();
        now[0].bounds_pt.left = 500.0;
        now[1].bounds_pt.width += 0.004;
        assert!(mates(&odd, &now).is_empty(), "moved, and stored a little differently");
        assert!(mates(&[], &odd).is_empty(), "nobody knows which one was resized");
        assert!(mates(&odd[..1], &odd).is_empty(), "pasted");
    }

    #[test]
    fn a_lock_is_on_when_all_selected_shapes_share_it() {
        let shapes = vec![
            shape(1, 100.0, 40.0, &[(W, "a"), (H, "a")]),
            shape(2, 100.0, 40.0, &[(W, "a"), (H, "b")]),
            shape(3, 100.0, 40.0, &[(W, "")]),
            shape(4, 300.0, 200.0, &[(TAG_ELEMENT_ID, "cc_chart_1")]),
        ];
        let locks = |ids: &[u32]| locks_of(&selected(shapes.clone(), ids));
        assert_eq!(locks(&[1, 2]), [true, false]);
        assert_eq!(locks(&[1]), [true, true], "one of them alone can be let go");
        assert_eq!(locks(&[1, 3]), [false, false]);
        assert_eq!(locks(&[3]), [false, false]);
        assert_eq!(locks(&[4]), [false, false]);
        assert_eq!(locks(&[]), [false, false]);
    }

    #[test]
    fn a_chart_and_a_box_of_a_grid_have_sizes_of_their_own() {
        let cell = r#"{"grid":"g1","kind":"boxes","place":[0,0],"want":[1,1],"at":[[0,1],[0,1]]}"#;
        let shapes = vec![
            shape(1, 100.0, 40.0, &[]),
            shape(2, 100.0, 40.0, &[(TAG_CELL, cell)]),
            shape(3, 100.0, 40.0, &[(TAG_ELEMENT_ID, "cc_chart_1")]),
            shape(4, 100.0, 40.0, &[(TAG_LINK, "1")]),
            shape(5, 100.0, 40.0, &[]),
        ];
        assert_eq!(lockable(&selected(shapes, &[5, 1, 2, 3, 4])).iter().map(|s| s.shape_id).collect::<Vec<_>>(), [5, 1]);
    }

    #[test]
    fn a_scaled_selection_keeps_its_top_left_corner() {
        let rect = |left, top, width, height| RectPt { left, top, width, height };
        let half = scaled(&[rect(100.0, 100.0, 80.0, 40.0), rect(200.0, 60.0, 40.0, 40.0)], 0.5);
        assert_eq!(half, [rect(100.0, 80.0, 40.0, 20.0), rect(150.0, 60.0, 20.0, 20.0)]);
    }

    #[test]
    fn a_percentage_is_read_the_way_people_write_it() {
        assert_eq!(["80", " 80 %", "112,5", "112.5%"].map(percent), [Some(0.8), Some(0.8), Some(1.125), Some(1.125)]);
        assert_eq!(["", "abc", "0", "-50", "9", "401", "inf", "NaN"].map(percent), [None; 8]);
    }

    #[test]
    fn scale_says_when_nothing_is_selected() {
        let numbers = &[("Type", 0), ("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("ViewType", 9)];
        let answer = serde_json::from_str(r#"{"id": "scale", "values": {"percent": "80", "text": "true"}}"#).unwrap();
        let (calls, told) = with_fake(None, numbers, |app| {
            fake_says(numbers, &[("FullName", "/Plan.pptx")]);
            fake_host(app).scale_selection(&answer)
        });
        assert_eq!(told.map_err(|err| crate::reason(&err)), Err("Select something on the slide first.".into()));
        assert!(calls.iter().all(|call| call.0 != "Run" && !call.0.ends_with('=')), "and no step to undo that did nothing: {calls:?}");
    }

    #[test]
    fn the_first_selected_shape_is_painted_onto_the_others() {
        let symbol = r#"{"grid":"g1","kind":"boxes","place":[0,0],"slot":0,"want":[1,1],"at":[[0,1],[0,1]]}"#;
        let shapes = vec![
            shape(1, 1.0, 1.0, &[]),
            shape(2, 1.0, 1.0, &[]),
            shape(3, 1.0, 1.0, &[(TAG_ELEMENT_ID, "cc_chart_1")]),
            shape(4, 1.0, 1.0, &[(TAG_CELL, symbol)]),
        ];
        let plan = |ids: &[u32]| paint_plan(&selected(shapes.clone(), ids));
        assert_eq!(plan(&[2, 1]), Some((2, vec![1])));
        assert_eq!(plan(&[1, 3, 4, 2]), Some((1, vec![2])), "a chart and a symbol draw themselves");
        assert_eq!(plan(&[1]), None);
        assert_eq!(plan(&[3, 1]), None, "only one is left");
    }
}
