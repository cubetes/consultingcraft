//! Small slide elements the ribbon inserts: arrow box, Harvey ball and checkbox.

use crate::arrange::tag;
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::host::MacPowerPointHost;
use crate::smart::{cell, symbol_rgb, TAG_CELL};
use crate::table::table_cell;
use crate::hint;
use cc_core::indicators::{clamp_segments, CheckboxState, IndicatorState};
use cc_core::smartgrid::{Cell, SYMBOL};
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionSnapshot, ShapeSnapshot, SymbolEdit};
use serde::Serialize;

const TAG_INDICATOR: &str = "CC_INDICATOR";
const WHITE_RGB: u32 = 0xFFFFFF;
const MSO_SHAPE_RECTANGLE: i32 = 1;
const MSO_SHAPE_OVAL: i32 = 9;
const MSO_SHAPE_PIE: i32 = 142;
const MSO_AUTO_SIZE_TEXT_TO_FIT_SHAPE: i32 = 2;

/// Centered on the slide, or beside what is there.
fn free_spot(width: f64, height: f64, slide: (f64, f64), taken: &[RectPt]) -> RectPt {
    clear_of(RectPt { left: (slide.0 - width) / 2.0, top: (slide.1 - height) / 2.0, width, height }, taken)
}

/// Stepped aside while another shape already has its middle or its corner there.
pub(crate) fn clear_of(mut spot: RectPt, taken: &[RectPt]) -> RectPt {
    let corner = |r: &RectPt| (r.left, r.top);
    let middle = |r: &RectPt| (r.left + r.width / 2.0, r.top + r.height / 2.0);
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0;
    while taken.iter().any(|r| near(middle(r), middle(&spot)) || near(corner(r), corner(&spot))) {
        spot.left += 16.0;
        spot.top += 16.0;
    }
    spot
}

/// Start and end angle of the filled part in degrees, clockwise from twelve o'clock.
/// `None` when the ball is empty or full and has no wedge.
fn wedge_angles(filled: u8, segments: u8) -> Option<(f32, f32)> {
    let segments = clamp_segments(segments);
    (filled > 0 && filled < segments).then(|| (-90.0, -90.0 + 360.0 * f32::from(filled) / f32::from(segments)))
}

/// The symbols among these shapes and inside these boxes.
pub(crate) fn symbols_of(shapes: &[ShapeSnapshot], ids: &[u32]) -> Vec<(u32, IndicatorState)> {
    let selected: Vec<Cell> = shapes.iter().filter(|s| ids.contains(&s.shape_id)).filter_map(cell).collect();
    let is_inside = |s: &ShapeSnapshot| cell(s).is_some_and(|c| selected.iter().any(|b| b.holds(&c)));
    let state = |s: &ShapeSnapshot| serde_json::from_str(tag(s, TAG_INDICATOR)?).ok();
    shapes.iter().filter(|s| ids.contains(&s.shape_id) || is_inside(s)).filter_map(|s| Some((s.shape_id, state(s)?))).collect()
}

/// The selected boxes, and those of the selected symbols.
pub(crate) fn boxes_of(shapes: &[ShapeSnapshot], ids: &[u32]) -> Vec<u32> {
    let selected: Vec<Cell> = shapes.iter().filter(|s| ids.contains(&s.shape_id)).filter_map(cell).collect();
    let is_meant = |c: Cell| c.slot.is_none() && selected.iter().any(|s| *s == c || c.holds(s));
    shapes.iter().filter(|s| cell(s).is_some_and(is_meant)).map(|s| s.shape_id).collect()
}

/// What the floating toolbar says about the symbols of the selection.
#[derive(Serialize)]
pub struct SymbolContext {
    /// Filled parts and all parts.
    ball: Option<(u8, u8)>,
    checkbox: Option<CheckboxState>,
    /// Whether a cell of a table is selected.
    table: bool,
}

/// `None` when neither a symbol nor a box that could hold one is selected.
pub fn symbol_context(snap: &SelectionSnapshot) -> Option<SymbolContext> {
    let ids = &snap.selected_shape_ids;
    let symbols = symbols_of(&snap.shapes, ids);
    let boxes = boxes_of(&snap.shapes, ids);
    if symbols.is_empty() && boxes.is_empty() {
        return None;
    }
    let states = || symbols.iter().map(|(_, state)| state);
    Some(SymbolContext {
        ball: states().find_map(|s| if let IndicatorState::HarveyBall { filled, segments } = *s { Some((filled, segments)) } else { None }),
        checkbox: states().find_map(|s| if let IndicatorState::Checkbox { state } = *s { Some(state) } else { None }),
        table: table_cell(&snap.shapes, &boxes).is_some(),
    })
}

pub(crate) fn bounds(shape: &ComDispatch) -> Result<RectPt, HostError> {
    let at = |name| shape.get_f64(name);
    Ok(RectPt { left: at("Left")?, top: at("Top")?, width: at("Width")?, height: at("Height")? })
}

impl MacPowerPointHost {
    /// Changes the symbols among these shapes and inside these boxes. A new one goes into the box, if there is one.
    pub fn change_symbols(&self, ids: &[u32], edit: SymbolEdit) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let slide = self.active_slide()?;
        let first = match edit {
            SymbolEdit::Ball => Some(IndicatorState::harvey(1, 4)),
            SymbolEdit::Checkbox => Some(IndicatorState::Checkbox { state: CheckboxState::Checked }),
            SymbolEdit::Parts(_) | SymbolEdit::OtherKind => None,
        };
        let mut symbols = symbols_of(&snap.shapes, ids);
        if let Some(first) = &first {
            symbols.retain(|(_, state)| std::mem::discriminant(state) == std::mem::discriminant(first));
        }
        let mut selected = ids.to_vec();
        let style = self.deck_look().style();
        self.edit_step(|| {
            for (id, state) in &symbols {
                let next = match edit {
                    SymbolEdit::Ball | SymbolEdit::Checkbox => state.cycle(),
                    SymbolEdit::Parts(parts) => state.with_segments(parts),
                    SymbolEdit::OtherKind => state.swap_type(4),
                };
                let shape = self.find_shape_by_id(&slide, *id)?;
                let rgb = self.indicator_rgb(&shape, state)?;
                if edit != SymbolEdit::OtherKind {
                    self.paint_indicator(&shape, &next, rgb)?;
                    continue;
                }
                let new = self.add_indicator(&next, bounds(&shape)?, rgb)?;
                if let Some(cell) = snap.shapes.iter().find(|s| s.shape_id == *id).and_then(|s| tag(s, TAG_CELL)) {
                    self.set_tag(&new, TAG_CELL, cell)?;
                }
                shape.call_method("Delete", &[])?;
                let new = new.get_u32("Id")?;
                selected.iter_mut().filter(|old| *old == id).for_each(|old| *old = new);
            }
            if let Some(first) = first.filter(|_| symbols.is_empty()) {
                let boxes = boxes_of(&snap.shapes, ids);
                if boxes.is_empty() {
                    let size = if edit == SymbolEdit::Ball { 28.0 } else { 24.0 };
                    let new = self.add_indicator(&first, self.free_spot(size, size)?, symbol_rgb(style.ground, style))?;
                    selected = vec![new.get_u32("Id")?];
                }
                for owner in snap.shapes.iter().filter(|s| boxes.contains(&s.shape_id)) {
                    let b = owner.bounds_pt;
                    let at = RectPt { left: b.left + b.width, top: b.top, width: SYMBOL, height: SYMBOL };
                    let rgb = symbol_rgb(owner.fill_rgb.unwrap_or(style.ground), style);
                    self.put_into_box(&self.add_indicator(&first, at, rgb)?, owner, &snap.shapes)?;
                }
            }
            // Building a ball needs the selection.
            self.select_shapes(&selected)?;
            self.tidy_boxes()
        })
    }

    /// Returns `false` when the shape is not an indicator. A plain fill would hide how full a ball is.
    pub(crate) fn recolor_indicator(&self, shape: &ComDispatch, rgb: u32) -> Result<bool, HostError> {
        match self.indicator_state(shape) {
            Some(state) => self.paint_indicator(shape, &state, rgb).map(|()| true),
            None => Ok(false),
        }
    }

    /// Shrinks the text of the selected shapes until it fits; chart labels keep their own size.
    pub fn fit_selected_text(&self) -> Result<(), HostError> {
        let ids = crate::arrange::plain_text_ids(&self.selection_snapshot()?);
        if ids.is_empty() {
            return Err(hint("Select a shape with text first."));
        }
        let slide = self.active_slide()?;
        self.edit_step(|| {
            for id in ids {
                self.find_shape_by_id(&slide, id)?
                    .get_dispatch("TextFrame2")?
                    .put_prop("AutoSize", ComVariant::from_i32(MSO_AUTO_SIZE_TEXT_TO_FIT_SHAPE, self.app.ops()))?;
            }
            Ok(())
        })
    }

    pub(crate) fn edit_step(&self, f: impl FnOnce() -> Result<(), HostError>) -> Result<(), HostError> {
        self.with_undo_transaction("ConsultingCraft Element", || f().and_then(|_| self.reroute()))
    }

    pub(crate) fn free_spot(&self, width: f64, height: f64) -> Result<RectPt, HostError> {
        let taken: Vec<RectPt> = self.selection_snapshot()?.shapes.iter().map(|s| s.bounds_pt).collect();
        Ok(free_spot(width, height, self.active_slide_transform()?.slide_size_pt, &taken))
    }

    fn add_indicator(&self, state: &IndicatorState, at: RectPt, rgb: u32) -> Result<ComDispatch, HostError> {
        let shape = match state {
            IndicatorState::HarveyBall { .. } => self.add_harvey_ball(at)?,
            IndicatorState::Checkbox { .. } => self.add_shape_at(MSO_SHAPE_RECTANGLE, at)?,
        };
        self.paint_indicator(&shape, state, rgb)?;
        Ok(shape)
    }

    pub(crate) fn add_shape_at(&self, kind: i32, at: RectPt) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        let args = [at.left, at.top, at.width, at.height].map(|v| ComVariant::from_f32(v as f32, ops));
        let args: Vec<ComVariant> = std::iter::once(ComVariant::from_i32(kind, ops)).chain(args).collect();
        dispatch(self.active_slide()?.get_dispatch("Shapes")?.call_method("AddShape", &args)?, "Shapes.AddShape")
    }

    /// A disc and a wedge in one group; `paint_indicator` relies on that order.
    fn add_harvey_ball(&self, at: RectPt) -> Result<ComDispatch, HostError> {
        let ops = self.app.ops();
        let disc = self.add_shape_at(MSO_SHAPE_OVAL, at)?;
        let wedge = self.add_shape_at(MSO_SHAPE_PIE, at)?;
        disc.call_method("Select", &[])?;
        wedge.call_method("Select", &[ComVariant::from_i32(0, ops)])?;
        let range = self.app.get_dispatch("ActiveWindow")?.get_dispatch("Selection")?.get_dispatch("ShapeRange")?;
        let group = dispatch(range.call_method("Group", &[])?, "ShapeRange.Group")?;
        group.put_prop("LockAspectRatio", ComVariant::from_i32(-1, ops))?;
        Ok(group)
    }

    pub(crate) fn indicator_state(&self, shape: &ComDispatch) -> Option<IndicatorState> {
        let tags = self.read_tags_from_dispatch(shape);
        let (_, json) = tags.iter().find(|(key, _)| key == TAG_INDICATOR)?;
        serde_json::from_str(json).ok()
    }

    /// The outline carries the color, because the inside is white or a wedge.
    pub(crate) fn indicator_rgb(&self, shape: &ComDispatch, state: &IndicatorState) -> Result<u32, HostError> {
        let outlined = match state {
            IndicatorState::HarveyBall { .. } => self.group_item(shape, 1)?,
            IndicatorState::Checkbox { .. } => shape.clone(),
        };
        Ok(ole_color_to_rgb(outlined.get_dispatch("Line")?.get_dispatch("ForeColor")?.get_u32("RGB")?))
    }

    fn paint_indicator(&self, shape: &ComDispatch, state: &IndicatorState, rgb: u32) -> Result<(), HostError> {
        let ops = self.app.ops();
        match *state {
            IndicatorState::HarveyBall { filled, segments } => {
                let (disc, wedge) = (self.group_item(shape, 1)?, self.group_item(shape, 2)?);
                let full = filled >= clamp_segments(segments);
                self.set_fill_and_line(&disc, Some(if full { rgb } else { WHITE_RGB }), Some(rgb))?;
                let angles = wedge_angles(filled, segments);
                self.set_fill_and_line(&wedge, angles.map(|_| rgb), None)?;
                if let Some((start, end)) = angles {
                    let adjustments = wedge.get_dispatch("Adjustments")?;
                    adjustments.put_item(1, ComVariant::from_f32(start, ops))?;
                    adjustments.put_item(2, ComVariant::from_f32(end, ops))?;
                }
            }
            IndicatorState::Checkbox { state } => {
                self.set_fill_and_line(shape, Some(WHITE_RGB), Some(rgb))?;
                self.set_shape_text(shape, state.mark())?;
                let frame = shape.get_dispatch("TextFrame")?;
                for margin in ["MarginLeft", "MarginRight", "MarginTop", "MarginBottom"] {
                    frame.put_prop(margin, ComVariant::from_f32(0.0, ops))?;
                }
                let font = frame.get_dispatch("TextRange")?.get_dispatch("Font")?;
                font.put_prop("Size", ComVariant::from_f32(shape.get_f64("Height")? as f32 * 0.7, ops))?;
                font.get_dispatch("Color")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
            }
        }
        let json = serde_json::to_string(state).map_err(|e| HostError::Internal(e.to_string()))?;
        self.set_tag(shape, TAG_INDICATOR, &json)
    }

    fn group_item(&self, group: &ComDispatch, idx: i32) -> Result<ComDispatch, HostError> {
        let item = group.get_dispatch("GroupItems")?.call_get_with_args("Item", &[ComVariant::from_i32(idx, self.app.ops())])?;
        dispatch(item, "GroupItems.Item")
    }

    /// `None` switches the fill or the line off.
    pub(crate) fn set_fill_and_line(&self, shape: &ComDispatch, fill: Option<u32>, line: Option<u32>) -> Result<(), HostError> {
        let ops = self.app.ops();
        for (part, rgb) in [("Fill", fill), ("Line", line)] {
            let part = shape.get_dispatch(part)?;
            part.put_prop("Visible", ComVariant::from_i32(if rgb.is_some() { -1 } else { 0 }, ops))?;
            if let Some(rgb) = rgb {
                part.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
            }
        }
        Ok(())
    }
}

pub(crate) fn dispatch(value: ComVariant, operation: &str) -> Result<ComDispatch, HostError> {
    value.into_dispatch().ok_or_else(|| HostError::ComFailure { operation: operation.to_string(), hresult: -2147352571 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_is_found_through_its_box_and_the_box_through_its_symbol() {
        let shape = |shape_id: u32, cell: Option<(usize, Option<usize>)>, state: Option<IndicatorState>| {
            let cell = cell.map(|(col, slot)| {
                let slot = slot.map_or(String::new(), |slot| format!(r#""slot":{slot},"#));
                let json = format!(r#"{{"grid":"g1","kind":"boxes","place":[{col},0],{slot}"want":[1,1],"at":[[0,1],[0,1]]}}"#);
                (TAG_CELL.to_string(), json)
            });
            let state = state.map(|state| (TAG_INDICATOR.to_string(), serde_json::to_string(&state).unwrap()));
            ShapeSnapshot {
                shape_id,
                name: String::new(),
                bounds_pt: RectPt { left: 0.0, top: 0.0, width: 1.0, height: 1.0 },
                z_order: 0,
                fill_rgb: None,
                line_rgb: None,
                line_weight_pt: None,
                line_dash_style: None,
                font_name: None,
                font_size_pt: None,
                has_text: false,
                text: None,
                tags: cell.into_iter().chain(state).collect(),
            }
        };
        let (ball, tick) = (IndicatorState::harvey(1, 4), IndicatorState::Checkbox { state: CheckboxState::Checked });
        let shapes = [
            shape(1, Some((0, None)), None),
            shape(2, Some((0, Some(0))), Some(ball.clone())),
            shape(3, Some((0, Some(1))), Some(tick.clone())),
            shape(4, Some((1, None)), None),
            shape(5, None, Some(ball.clone())),
            shape(6, None, None),
        ];
        assert_eq!(symbols_of(&shapes, &[1]), [(2, ball.clone()), (3, tick.clone())]);
        assert_eq!(symbols_of(&shapes, &[1, 2]).len(), 2, "each one once");
        assert_eq!(symbols_of(&shapes, &[5, 4, 6]), [(5, ball)], "a ball on its own, an empty box and a plain shape");
        assert_eq!((boxes_of(&shapes, &[1]), boxes_of(&shapes, &[3, 4])), (vec![1], vec![1, 4]));
        assert!(boxes_of(&shapes, &[5, 6]).is_empty());
    }

    #[test]
    fn a_new_element_never_hides_the_one_before() {
        let slide = (960.0, 540.0);
        let first = free_spot(24.0, 24.0, slide, &[]);
        assert_eq!((first.left, first.top), (468.0, 258.0));
        let second = free_spot(24.0, 24.0, slide, &[first]);
        let larger = free_spot(28.0, 28.0, slide, &[second, first]);
        assert_eq!((second.left, larger.top), (484.0, 288.0), "shapes of different sizes share a middle, not a corner");
        let table = RectPt { left: 44.0, top: 140.0, width: 872.0, height: 346.0 };
        let its_first_cell = RectPt { width: 300.0, height: 28.0, ..table };
        assert_eq!(clear_of(table, &[its_first_cell]).left, 60.0, "no cell has the middle of the table");
    }

    #[test]
    fn a_harvey_ball_fills_clockwise_from_the_top_and_survives_its_tag() {
        assert_eq!(wedge_angles(1, 4), Some((-90.0, 0.0)));
        assert_eq!(wedge_angles(3, 4), Some((-90.0, 180.0)));
        assert_eq!((wedge_angles(0, 4), wedge_angles(4, 4)), (None, None));

        let mut state = IndicatorState::harvey(1, 4);
        for _ in 0..5 {
            let json = serde_json::to_string(&state).unwrap();
            assert_eq!(serde_json::from_str::<IndicatorState>(&json).unwrap(), state);
            state = state.cycle();
        }
        assert_eq!(state, IndicatorState::harvey(1, 4), "five clicks lead back to the start");
    }
}
