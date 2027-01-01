//! Ribbon actions on the current selection: align, distribute, same size, swap, color, and line.
//!
//! PowerPoint's own align and layer buttons see a chart as loose shapes and pull it apart; these move it whole.

use crate::chart_host::TAG_SERIES_IDX;
use crate::com::{ComDispatch, ComVariant};
use crate::hint;
use crate::host::MacPowerPointHost;
use crate::links::TAG_LINK;
use crate::smart::{cell, TAG_CELL};
use cc_core::smartgrid::Cell;
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionSnapshot, ShapeOp, ShapeSnapshot};
use cc_ooxml::reconcile::GEOMETRY_TOLERANCE_PT;
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ROLE};
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    SameWidth,
    SameHeight,
    SameSize,
    Swap,
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    DistributeHorizontally,
    DistributeVertically,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Front,
    Back,
    Forward,
    Backward,
}

pub(crate) const NOTHING_SELECTED: &str = "Select something on the slide first.";

/// What the ribbon needs to know to grey out buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RibbonState {
    /// Selected objects; a chart counts once however many of its parts are selected.
    pub objects: usize,
    /// Selected shapes that do not belong to a chart.
    pub plain: usize,
    /// At least one of them holds text.
    pub text: bool,
    /// The slide holds a chart or data object.
    pub has_data: bool,
    /// What the selected chart can carry: one bit for each of `decorations::KINDS`.
    pub decorations: u8,
    /// The level of the chapter that starts on this slide.
    pub chapter: Option<u8>,
    /// The agenda or the title slide, which no section can start on.
    pub is_fixed: bool,
    /// The selected shapes keep the same width, and the same height.
    pub same: [bool; 2],
    /// The slide holds a diagram with a list.
    pub figure: bool,
    /// What the submenu *Axes and Legend* can do: the bits of `axis`.
    pub axes: u8,
    /// Only shapes of think-cell are selected.
    pub thinkcell: bool,
}

pub(crate) fn tag<'a>(shape: &'a ShapeSnapshot, key: &str) -> Option<&'a str> {
    shape.tags.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// One shape per selected object, in the order the user clicked them.
fn selected_objects(snap: &SelectionSnapshot) -> Vec<&ShapeSnapshot> {
    let mut seen = BTreeSet::new();
    object_ids(snap)
        .into_iter()
        .filter_map(|id| snap.shapes.iter().find(|s| s.shape_id == id))
        .filter(|s| tag(s, TAG_ELEMENT_ID).is_none_or(|el| seen.insert(el.to_string())))
        .collect()
}

pub fn ribbon_state(snap: &SelectionSnapshot) -> RibbonState {
    let objects = selected_objects(snap);
    RibbonState {
        objects: objects.len(),
        plain: objects.iter().filter(|s| tag(s, TAG_ELEMENT_ID).is_none()).count(),
        text: !plain_text_ids(snap).is_empty(),
        has_data: snap.shapes.iter().any(|s| tag(s, TAG_ELEMENT_ID).is_some()),
        decorations: 0,
        chapter: crate::deck::chapter_level(snap.active_slide_id),
        is_fixed: crate::deck::is_fixed(snap.active_slide_id),
        same: crate::layout::locks_of(snap),
        figure: snap.shapes.iter().any(|s| tag(s, crate::figures::TAG_FIGURE).is_some()),
        axes: if selected_charts(snap).len() > 1 { crate::axis::TWO_CHARTS } else { 0 },
        thinkcell: only_thinkcell(snap),
    }
}

/// Whether something is selected and all of it is think-cell's.
pub(crate) fn only_thinkcell(snap: &SelectionSnapshot) -> bool {
    let is_theirs = |id: &u32| snap.shapes.iter().any(|shape| shape.shape_id == *id && tag(shape, cc_core::ooxml::THINKCELL_TAG).is_some());
    !snap.selected_shape_ids.is_empty() && snap.selected_shape_ids.iter().all(is_theirs)
}

/// The charts of a selection, each once, as they were clicked.
pub(crate) fn selected_charts(snap: &SelectionSnapshot) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in selected_objects(snap).into_iter().filter_map(|s| tag(s, TAG_ELEMENT_ID)) {
        if !ids.iter().any(|seen| seen == id) {
            ids.push(id.into());
        }
    }
    ids
}

pub(crate) const MSO_BRING_TO_FRONT: i32 = 0;

/// The selected shapes, without the symbols that belong to a selected box and the connectors between boxes.
pub(crate) fn object_ids(snap: &SelectionSnapshot) -> Vec<u32> {
    let shape = |id: u32| snap.shapes.iter().find(|s| s.shape_id == id);
    let ids = without_links(&snap.shapes, &snap.selected_shape_ids);
    let selected: Vec<(u32, Option<Cell>)> = ids.into_iter().map(|id| (id, shape(id).and_then(cell))).collect();
    let is_inside = |symbol: &Option<Cell>| symbol.as_ref().is_some_and(|s| selected.iter().flat_map(|(_, c)| c).any(|c| c.holds(s)));
    selected.iter().filter(|(_, cell)| !is_inside(cell)).map(|(id, _)| *id).collect()
}

/// Font and size of the first selected shape that has text; a picture has none.
pub(crate) fn font_of(snap: &SelectionSnapshot) -> (Option<String>, Option<f64>) {
    let mut selected = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id));
    selected.find(|s| s.font_name.is_some()).map_or((None, None), |s| (s.font_name.clone(), s.font_size_pt))
}

/// Without the connectors, unless there is nothing else.
pub(crate) fn without_links(shapes: &[ShapeSnapshot], ids: &[u32]) -> Vec<u32> {
    let is_link = |id: u32| shapes.iter().any(|s| s.shape_id == id && tag(s, TAG_LINK).is_some());
    let others: Vec<u32> = ids.iter().copied().filter(|id| !is_link(*id)).collect();
    if others.is_empty() { ids.to_vec() } else { others }
}

/// The shapes that move through the layers together have the same one.
fn object_key(id: u32, tags: &[(String, String)]) -> String {
    let of = |key: &str| tags.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let in_grid = || of(TAG_CELL).and_then(Cell::read).map(|c| format!("{}#{:?}", c.grid, c.place));
    of(TAG_ELEMENT_ID).map(str::to_string).or_else(in_grid).unwrap_or_else(|| format!("#{id}"))
}

/// The stacking order, back to front, after the selected objects changed layer as a whole.
/// `stack` names the object of every shape; `None` is a shape nobody can see, which is not a step of its own.
fn relayered(stack: &[(u32, Option<String>)], selected: &BTreeSet<String>, layer: Layer) -> Vec<u32> {
    let is_moved = |s: &(u32, Option<String>)| s.1.as_ref().is_some_and(|k| selected.contains(k));
    let (moved, rest): (Vec<_>, Vec<_>) = stack.iter().partition(|s| is_moved(s));
    let at = match layer {
        Layer::Front => rest.len(),
        Layer::Back => 0,
        Layer::Forward => {
            let top = stack.iter().rposition(is_moved).unwrap_or(0);
            let next = stack[top..].iter().filter(|s| !is_moved(s)).find_map(|s| s.1.as_ref());
            next.and_then(|key| rest.iter().rposition(|s| s.1.as_ref() == Some(key))).map_or(rest.len(), |i| i + 1)
        }
        Layer::Backward => {
            let bottom = stack.iter().position(is_moved).unwrap_or(0);
            let next = stack[..bottom].iter().rev().find_map(|s| s.1.as_ref());
            next.and_then(|key| rest.iter().position(|s| s.1.as_ref() == Some(key))).unwrap_or(0)
        }
    };
    rest[..at].iter().chain(&moved).chain(&rest[at..]).map(|s| s.0).collect()
}

/// True when the parts of a chart do not stand in the order they are drawn in now. Both are from back to front.
pub(crate) fn is_restacked(before: &[String], drawn: &[String]) -> bool {
    before.iter().filter(|name| drawn.contains(name)).ne(drawn)
}

/// The stacking order with the parts of a chart in the order they are drawn: those that were there change places among
/// themselves, and every new one goes right above the part drawn before it. Other shapes stay where they are.
/// `parts` is the chart from back to front, with `true` for the new ones.
fn with_parts_in_order(stack: &[u32], parts: &[(u32, bool)]) -> Vec<u32> {
    let mut kept = parts.iter().filter(|part| !part.1).map(|part| part.0);
    let others = stack.iter().copied().filter(|id| !parts.contains(&(*id, true)));
    let mut out: Vec<u32> = others.map(|id| if parts.contains(&(id, false)) { kept.next().unwrap_or(id) } else { id }).collect();
    let mut below: Option<u32> = None;
    for &(id, is_new) in parts {
        if is_new {
            let at = match below {
                Some(b) => out.iter().position(|o| *o == b).map(|i| i + 1),
                None => out.iter().position(|o| parts.contains(&(*o, false))),
            }
            .unwrap_or(out.len());
            out.insert(at, id);
        }
        below = Some(id);
    }
    out
}

/// The layer command that turned `before` into `now`, when only the selected shapes changed place.
fn layer_since(before: &[u32], now: &[u32], selected: &[u32]) -> Option<Layer> {
    let rest = |ids: &[u32]| -> Vec<u32> { ids.iter().copied().filter(|id| !selected.contains(id)).collect() };
    let below = |ids: &[u32]| ids.iter().take_while(|id| !selected.contains(id)).count();
    let others = rest(before);
    let (from, to) = (below(before), below(now));
    if before.len() != now.len() || others != rest(now) || from == to {
        return None;
    }
    Some(match to {
        _ if from.abs_diff(to) == 1 => if to > from { Layer::Forward } else { Layer::Backward },
        0 => Layer::Back,
        _ if to == others.len() => Layer::Front,
        _ => if to > from { Layer::Forward } else { Layer::Backward },
    })
}

/// Frames of the selected charts that lie somewhere else than their chart, with their place.
/// A chart with two frames has been copied, and nobody knows which one counts.
fn stray_frames(shapes: &[ShapeSnapshot], selected: &BTreeSet<&str>, charts: &[(String, RectPt)]) -> Vec<(String, RectPt)> {
    charts
        .iter()
        .filter(|(id, _)| selected.contains(id.as_str()))
        .filter_map(|(id, chart)| {
            let mut frames = shapes
                .iter()
                .filter(|s| tag(s, TAG_ELEMENT_ID) == Some(id) && tag(s, TAG_SHAPE_ROLE) == Some("chart_frame"));
            let frame = frames.next().filter(|_| frames.next().is_none())?;
            (!within(&frame.bounds_pt, chart, GEOMETRY_TOLERANCE_PT)).then(|| (id.clone(), frame.bounds_pt))
        })
        .collect()
}

/// What the last look at the slide showed. PowerPoint's menu bar, mouse and arrow keys change only the
/// selected part of a chart and tell nobody, so the next look has to find out.
#[derive(Clone, Default)]
struct Seen {
    slide: u32,
    selected: Vec<u32>,
    stack: Vec<u32>,
    shapes: Vec<ShapeSnapshot>,
    /// Where the charts are said to be, and the frames that are somewhere else.
    places: Vec<(String, RectPt)>,
    strays: Vec<(String, RectPt)>,
    /// Strays to leave alone: the charts already went after them, or an undo brought them back.
    ignored: Vec<(String, RectPt)>,
    /// The shapes at the last look without a new stray.
    calm: Option<Vec<ShapeSnapshot>>,
    /// Orders before and after each layer command seen so far, with their slide.
    known_stacks: Vec<(u32, Vec<u32>)>,
}

impl Seen {
    /// Whether the charts should now go after their frames. Notes it when they should.
    fn follows(&mut self, before: &Seen) -> bool {
        let is_same_slide = before.slide == self.slide;
        // An undo changes where a chart is said to be along with its frame.
        let is_undo = is_same_slide && !before.places.is_empty() && before.places != self.places;
        let is_known = is_undo || is_same_slide && before.ignored == self.strays;
        let is_new = !self.strays.is_empty() && !is_known;
        // Seen twice in the same place: the drag or the held arrow key is over.
        let follows = is_new && is_same_slide && before.strays == self.strays;
        if is_new {
            self.calm = before.calm.clone().filter(|_| is_same_slide);
        } else {
            self.calm = Some(self.shapes.clone());
        }
        if follows || !is_new {
            self.ignored = self.strays.clone();
        }
        follows
    }

    /// The layer command given since the last look. An undo or redo brings back a known order and is none.
    fn layer_command(&self, before: &Seen) -> Option<Layer> {
        let is_known = self.known_stacks.iter().any(|(slide, stack)| (*slide, stack) == (self.slide, &self.stack));
        if !is_known && (before.slide, &before.selected) == (self.slide, &self.selected) { layer_since(&before.stack, &self.stack, &self.selected) } else { None }
    }
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
}

/// The smallest box around all `rects`.
pub(crate) fn union(rects: &[RectPt]) -> RectPt {
    let left = rects.iter().map(|r| r.left).fold(f64::INFINITY, f64::min);
    let top = rects.iter().map(|r| r.top).fold(f64::INFINITY, f64::min);
    let right = rects.iter().map(|r| r.left + r.width).fold(f64::NEG_INFINITY, f64::max);
    let bottom = rects.iter().map(|r| r.top + r.height).fold(f64::NEG_INFINITY, f64::max);
    RectPt { left, top, width: right - left, height: bottom - top }
}

/// Start positions that leave the same gap between items, over the span they cover now.
/// `None` below three items, where there is nothing to spread.
fn distributed(spans: &[(f64, f64)]) -> Option<Vec<f64>> {
    if spans.len() < 3 {
        return None;
    }
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&a, &b| spans[a].0.total_cmp(&spans[b].0));
    let start = spans.iter().map(|s| s.0).fold(f64::INFINITY, f64::min);
    let end = spans.iter().map(|s| s.0 + s.1).fold(f64::NEG_INFINITY, f64::max);
    let gap = (end - start - spans.iter().map(|s| s.1).sum::<f64>()) / (spans.len() - 1) as f64;
    let mut out = vec![0.0; spans.len()];
    let mut at = start;
    for i in order {
        out[i] = at;
        at += spans[i].1 + gap;
    }
    Some(out)
}

/// New bounds for the selection, or `None` when it does not fit the action.
/// For size, the first selected object is the reference. A single object aligns to the slide,
/// several to the box around them, like PowerPoint's own buttons.
fn arranged(action: Arrange, rects: &[RectPt], slide: RectPt) -> Option<Vec<RectPt>> {
    let area = match rects {
        [] => return None,
        [_] => slide,
        _ => union(rects),
    };
    let each = |f: &dyn Fn(&RectPt) -> RectPt| Some(rects.iter().map(f).collect());
    match action {
        Arrange::Left => return each(&|r| RectPt { left: area.left, ..*r }),
        Arrange::Center => return each(&|r| RectPt { left: area.left + (area.width - r.width) / 2.0, ..*r }),
        Arrange::Right => return each(&|r| RectPt { left: area.left + area.width - r.width, ..*r }),
        Arrange::Top => return each(&|r| RectPt { top: area.top, ..*r }),
        Arrange::Middle => return each(&|r| RectPt { top: area.top + (area.height - r.height) / 2.0, ..*r }),
        Arrange::Bottom => return each(&|r| RectPt { top: area.top + area.height - r.height, ..*r }),
        Arrange::DistributeHorizontally => {
            let lefts = distributed(&rects.iter().map(|r| (r.left, r.width)).collect::<Vec<_>>())?;
            return Some(rects.iter().zip(lefts).map(|(r, left)| RectPt { left, ..*r }).collect());
        }
        Arrange::DistributeVertically => {
            let tops = distributed(&rects.iter().map(|r| (r.top, r.height)).collect::<Vec<_>>())?;
            return Some(rects.iter().zip(tops).map(|(r, top)| RectPt { top, ..*r }).collect());
        }
        Arrange::SameWidth | Arrange::SameHeight | Arrange::SameSize | Arrange::Swap => {}
    }
    if action == Arrange::Swap {
        let [a, b] = rects else { return None };
        let centered_on = |r: &RectPt, target: &RectPt| RectPt {
            left: target.left + (target.width - r.width) / 2.0,
            top: target.top + (target.height - r.height) / 2.0,
            ..*r
        };
        return Some(vec![centered_on(a, b), centered_on(b, a)]);
    }
    if rects.len() < 2 {
        return None;
    }
    let first = rects[0];
    Some(
        rects
            .iter()
            .map(|r| RectPt {
                width: if action == Arrange::SameHeight { r.width } else { first.width },
                height: if action == Arrange::SameWidth { r.height } else { first.height },
                ..*r
            })
            .collect(),
    )
}

/// The slide as it was is no longer one undo away.
pub(crate) fn forget_looks() {
    SEEN.with_borrow_mut(|seen| {
        seen.calm = None;
        seen.strays.clear();
        seen.stack.clear();
    });
}

impl MacPowerPointHost {
    pub fn arrange_selection(&self, action: Arrange) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        if action == Arrange::Swap && self.swap_boxes(&snap)? {
            return Ok(());
        }
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let slide = RectPt { left: 0.0, top: 0.0, width, height };
        let missing = match action {
            Arrange::Swap => "Select exactly two objects to swap them.",
            Arrange::DistributeHorizontally | Arrange::DistributeVertically => "Select at least three objects to even out their gaps.",
            Arrange::SameWidth | Arrange::SameHeight | Arrange::SameSize => "Select at least two objects. The first one sets the size.",
            _ => NOTHING_SELECTED,
        };
        self.place_selection(&snap, |before| arranged(action, before, slide).ok_or_else(|| hint(missing)))
    }

    /// Puts the selected objects where `to` says, charts as a whole.
    pub(crate) fn place_selection(&self, snap: &SelectionSnapshot, to: impl FnOnce(&[RectPt]) -> Result<Vec<RectPt>, HostError>) -> Result<(), HostError> {
        // A chart's own bounds, not those of the bar or label that happens to be selected.
        let charts = self.chart_bounds_on_slide(snap.active_slide_id)?;
        let targets: Vec<(Option<&str>, u32, RectPt)> = selected_objects(snap)
            .into_iter()
            .map(|s| {
                let chart = tag(s, TAG_ELEMENT_ID).and_then(|el| charts.iter().find(|(id, _)| id == el));
                match chart {
                    Some((id, bounds)) => (Some(id.as_str()), s.shape_id, *bounds),
                    None => (None, s.shape_id, s.bounds_pt),
                }
            })
            .collect();
        let before: Vec<RectPt> = targets.iter().map(|t| t.2).collect();
        let after = to(&before)?;
        let ops: Vec<ShapeOp> = targets
            .iter()
            .zip(after)
            // PowerPoint stores positions as f32, so "already there" comes back slightly off.
            .filter(|((_, _, old), new)| !same_place(old, new))
            .map(|(&(chart, shape_id, _), bounds_pt)| match chart {
                Some(id) => ShapeOp::ResizeChartBounds { element_id: id.to_string(), bounds_pt },
                None => ShapeOp::SetBoundsPt { shape_id, bounds_pt },
            })
            .collect();
        self.apply_if_any(&ops)
    }

    /// The shapes of a slide from back to front.
    pub(crate) fn slide_stack(&self, slide: &ComDispatch) -> Result<Vec<(u32, ComDispatch)>, HostError> {
        let shapes = slide.get_dispatch("Shapes")?;
        (1..=shapes.get_i32("Count")?)
            .map(|i| {
                let item = shapes.call_get_with_args("Item", &[ComVariant::from_i32(i, self.app.ops())])?;
                let shape = item.into_dispatch().ok_or_else(|| HostError::ComFailure {
                    operation: "Shapes.Item".into(),
                    hresult: -2147352571,
                })?;
                Ok((shape.get_u32("Id")?, shape))
            })
            .collect()
    }

    /// Lifts shapes to the front one by one, starting at the first one that is out of place.
    fn restack(&self, stack: &[(u32, ComDispatch)], wanted: &[u32]) -> Result<(), HostError> {
        let same = stack.iter().zip(wanted).take_while(|(have, want)| have.0 == **want).count();
        for id in &wanted[same..] {
            if let Some((_, shape)) = stack.iter().find(|(have, _)| have == id) {
                shape.call_method("ZOrder", &[ComVariant::from_i32(MSO_BRING_TO_FRONT, self.app.ops())])?;
            }
        }
        Ok(())
    }

    pub(crate) fn order_parts(&self, slide: &ComDispatch, parts: &[(u32, bool)]) -> Result<(), HostError> {
        let stack = self.slide_stack(slide)?;
        let ids: Vec<u32> = stack.iter().map(|s| s.0).collect();
        self.restack(&stack, &with_parts_in_order(&ids, parts))
    }

    /// `false` when no chart is selected, and PowerPoint's own command does the right thing.
    pub fn chart_is_selected(&self) -> Result<bool, HostError> {
        Ok(selected_objects(&self.selection_snapshot()?).iter().any(|s| tag(s, TAG_ELEMENT_ID).is_some()))
    }

    pub fn layer_selection(&self, layer: Layer) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let selected: BTreeSet<String> = selected_objects(&snap).iter().map(|s| object_key(s.shape_id, &s.tags)).collect();
        let slide = self.active_slide()?;
        let stack = self.slide_stack(&slide)?;
        let key = |id: u32| snap.shapes.iter().find(|s| s.shape_id == id).map(|s| object_key(id, &s.tags));
        let named: Vec<(u32, Option<String>)> = stack.iter().map(|(id, _)| (*id, key(*id))).collect();
        self.with_undo_transaction("ConsultingCraft Layer", || self.restack(&stack, &relayered(&named, &selected, layer)))
    }

    /// Lets the whole chart follow when PowerPoint itself moved, resized or restacked one part of it.
    pub fn adopt_native_arrange(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        let element = |id: &u32| snap.shapes.iter().find(|s| s.shape_id == *id).and_then(|s| tag(s, TAG_ELEMENT_ID));
        let selected: BTreeSet<&str> = snap.selected_shape_ids.iter().filter_map(element).collect();
        let before = SEEN.take();
        let mut now = Seen {
            slide: snap.active_slide_id,
            shapes: snap.shapes.clone(),
            calm: Some(snap.shapes.clone()), // of a chart that is not selected, nothing is followed
            known_stacks: before.known_stacks.clone(),
            ..Seen::default()
        };
        if selected.is_empty() {
            SEEN.set(now);
            return Ok(());
        }
        now.selected = snap.selected_shape_ids.clone();
        now.stack = snap.shapes.iter().map(|s| s.shape_id).collect();
        now.places = self.chart_bounds_on_slide(snap.active_slide_id).unwrap_or_default();
        now.strays = stray_frames(&snap.shapes, &selected, &now.places);
        let layer = now.layer_command(&before);
        let follow = now.follows(&before);
        let native = now.stack.clone();
        if let Some(layer) = layer {
            let object = |id: &u32| element(id).map_or_else(|| format!("#{id}"), str::to_string);
            let named: Vec<(u32, Option<String>)> = before.stack.iter().map(|id| (*id, Some(object(id)))).collect();
            now.stack = relayered(&named, &now.selected.iter().map(object).collect(), layer);
            now.known_stacks.extend([before.stack, now.stack.clone()].map(|stack| (now.slide, stack)));
        }
        let mut wanted = Vec::new();
        if now.stack != native {
            // Hidden shapes are not in the snapshot and keep their place.
            let mut visible = now.stack.iter().copied();
            let stack = self.slide_stack(&self.active_slide()?)?;
            wanted = stack.iter().filter_map(|(id, _)| if native.contains(id) { visible.next() } else { Some(*id) }).collect();
        }
        let was = if follow { now.calm.clone() } else { Some(before.shapes) };
        let follow = if follow { now.strays.clone() } else { Vec::new() };
        if wanted.is_empty() && follow.is_empty() {
            SEEN.set(now);
            return Ok(());
        }
        // What is still moving has no way back past the step that follows here.
        now.calm = None;
        SEEN.set(now);
        let ops: Vec<ShapeOp> =
            follow.into_iter().map(|(element_id, bounds_pt)| ShapeOp::ResizeChartBounds { element_id, bounds_pt }).collect();
        let charts = selected.into_iter().map(str::to_string).collect();
        self.take_over(snap, was, charts, move |host| {
            host.with_undo_transaction("ConsultingCraft Arrange", || {
                if !wanted.is_empty() {
                    let stack = host.slide_stack(&host.active_slide()?)?;
                    host.restack(&stack, &wanted)?;
                }
                host.apply_if_any(&ops)
            })
        })
    }

    /// Fills plain shapes. On a chart it recolors the whole series, so the chart stays in sync with its data.
    pub fn color_selection(&self, rgb: u32) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let ops = color_ops(&snap, rgb);
        if ops.is_empty() {
            return Err(hint("Select a shape first, or one bar, line or slice of a chart."));
        }
        self.apply_if_any(&ops)
    }

    pub fn set_selection_line(&self, weight_pt: Option<f64>, dash_style: Option<i32>) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let shape_ids = plain_ids(&snap);
        if shape_ids.is_empty() {
            return Err(hint("Select a shape or a line first. Charts draw their own lines."));
        }
        self.apply_if_any(&[ShapeOp::SetLineStyle { shape_ids, rgb: None, weight_pt, dash_style }])
    }

    fn apply_if_any(&self, ops: &[ShapeOp]) -> Result<(), HostError> {
        if ops.is_empty() {
            return Ok(());
        }
        self.apply_shape_batch(ops).map(|_| ())
    }
}

fn same_place(a: &RectPt, b: &RectPt) -> bool {
    within(a, b, 0.01)
}

fn within(a: &RectPt, b: &RectPt, tolerance: f64) -> bool {
    [a.left - b.left, a.top - b.top, a.width - b.width, a.height - b.height].iter().all(|d| d.abs() < tolerance)
}

pub(crate) fn plain_ids(snap: &SelectionSnapshot) -> Vec<u32> {
    selected_objects(snap)
        .iter()
        .filter(|s| tag(s, TAG_ELEMENT_ID).is_none())
        .map(|s| s.shape_id)
        .collect()
}

pub(crate) fn plain_text_ids(snap: &SelectionSnapshot) -> Vec<u32> {
    let ids = plain_ids(snap);
    snap.shapes.iter().filter(|s| s.has_text && ids.contains(&s.shape_id)).map(|s| s.shape_id).collect()
}

fn color_ops(snap: &SelectionSnapshot, rgb: u32) -> Vec<ShapeOp> {
    let mut ops: Vec<ShapeOp> = selected_objects(snap)
        .iter()
        .filter_map(|s| {
            Some(ShapeOp::UpdateChartStyle {
                element_id: tag(s, TAG_ELEMENT_ID)?.to_string(),
                series_idx: Some(tag(s, TAG_SERIES_IDX)?.parse().ok()?),
                fill_rgb: Some(rgb),
                slot: None,
                pct: None,
                number_format: None,
                decimals: None,
                label_content: None,
                gap_width_pct: None,
                font_name: None,
                flip: None,
                reverse_series: None,
                upside_down: None,
                mekko_absolute: None,
                other_pct: None,
            })
        })
        .collect();
    let shape_ids = plain_ids(snap);
    if !shape_ids.is_empty() {
        ops.push(ShapeOp::SetFillRgb { shape_ids, rgb });
    }
    ops
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cc_office_com::SelectionKind;

    const SLIDE: RectPt = RectPt { left: 0.0, top: 0.0, width: 960.0, height: 540.0 };

    fn rect(left: f64, top: f64, width: f64, height: f64) -> RectPt {
        RectPt { left, top, width, height }
    }

    #[test]
    fn same_size_follows_the_first_selected_and_swap_trades_centers() {
        let (a, b, c) = (rect(0.0, 0.0, 100.0, 40.0), rect(200.0, 50.0, 60.0, 80.0), rect(300.0, 0.0, 10.0, 10.0));
        assert_eq!(arranged(Arrange::SameWidth, &[a, b], SLIDE).unwrap(), [a, rect(200.0, 50.0, 100.0, 80.0)]);
        assert_eq!(arranged(Arrange::SameHeight, &[a, b], SLIDE).unwrap(), [a, rect(200.0, 50.0, 60.0, 40.0)]);
        assert_eq!(arranged(Arrange::SameSize, &[b, a, c], SLIDE).unwrap()[2], rect(300.0, 0.0, 60.0, 80.0));

        let swapped = arranged(Arrange::Swap, &[a, b], SLIDE).unwrap();
        assert_eq!(swapped, [rect(180.0, 70.0, 100.0, 40.0), rect(20.0, -20.0, 60.0, 80.0)]);
        assert_eq!(arranged(Arrange::Swap, &swapped, SLIDE).unwrap(), [a, b], "swapping twice changes nothing");

        assert!(arranged(Arrange::SameSize, &[a], SLIDE).is_none());
        assert!(arranged(Arrange::Swap, &[a, b, c], SLIDE).is_none());
        assert!(arranged(Arrange::Swap, &[], SLIDE).is_none());
    }

    #[test]
    fn align_uses_the_slide_for_one_object_and_the_selection_for_several() {
        let (a, b, c) = (rect(10.0, 0.0, 100.0, 40.0), rect(200.0, 50.0, 60.0, 80.0), rect(300.0, 10.0, 20.0, 10.0));
        let lefts = |action, rects: &[RectPt]| -> Vec<f64> { arranged(action, rects, SLIDE).unwrap().iter().map(|r| r.left).collect() };
        let tops = |action, rects: &[RectPt]| -> Vec<f64> { arranged(action, rects, SLIDE).unwrap().iter().map(|r| r.top).collect() };
        assert_eq!(lefts(Arrange::Left, &[a]), [0.0]);
        assert_eq!(lefts(Arrange::Center, &[a]), [430.0]);
        assert_eq!(tops(Arrange::Bottom, &[a]), [500.0]);
        assert_eq!(lefts(Arrange::Left, &[b, a, c]), [10.0, 10.0, 10.0]);
        assert_eq!(lefts(Arrange::Right, &[b, a, c]), [260.0, 220.0, 300.0]);
        assert_eq!(tops(Arrange::Middle, &[a, b]), [45.0, 25.0]);

        // 310 wide, 180 filled: two gaps of 65. The outer two do not move, whatever the click order.
        assert_eq!(lefts(Arrange::DistributeHorizontally, &[c, a, b]), [300.0, 10.0, 175.0]);
        assert_eq!(tops(Arrange::DistributeVertically, &[a, b, c]), [0.0, 50.0, 40.0]);
        assert!(arranged(Arrange::DistributeHorizontally, &[a, b], SLIDE).is_none());
        assert!(arranged(Arrange::Left, &[], SLIDE).is_none());
    }

    #[test]
    fn a_chart_changes_layer_as_one_object() {
        // Back to front: a plain shape, the chart with a hidden container inside, a plain shape, another chart.
        let named: Vec<(u32, Option<String>)> = [(1, "#1"), (2, "a"), (3, ""), (4, "a"), (5, "#5"), (6, "b"), (7, "b")]
            .map(|(id, key)| (id, (!key.is_empty()).then(|| key.to_string())))
            .to_vec();
        let order = |key: &str, layer| relayered(&named, &BTreeSet::from([key.to_string()]), layer);
        assert_eq!(order("a", Layer::Front), [1, 3, 5, 6, 7, 2, 4]);
        assert_eq!(order("a", Layer::Back), [2, 4, 1, 3, 5, 6, 7]);
        assert_eq!(order("a", Layer::Forward), [1, 3, 5, 2, 4, 6, 7]);
        assert_eq!(order("a", Layer::Backward), [2, 4, 1, 3, 5, 6, 7]);
        assert_eq!(order("#5", Layer::Forward), [1, 2, 3, 4, 6, 7, 5], "over the whole chart, not into it");
        assert_eq!(order("#5", Layer::Backward), [1, 5, 2, 3, 4, 6, 7]);
        assert_eq!(order("b", Layer::Forward), [1, 2, 3, 4, 5, 6, 7], "already in front");
        assert_eq!(order("#1", Layer::Backward), [1, 2, 3, 4, 5, 6, 7], "already at the back");
    }

    #[test]
    fn the_font_boxes_follow_the_text_in_the_selection() {
        let picture = shape(1, &[]);
        let text = ShapeSnapshot { font_name: Some("Arial".into()), font_size_pt: Some(12.0), ..shape(2, &[]) };
        let mut snap = SelectionSnapshot {
            active_slide_id: 256,
            active_slide_index: 1,
            zoom_percent: 100.0,
            selection_kind: SelectionKind::Shapes,
            selected_shape_ids: vec![1, 2],
            shapes: vec![picture, text],
        };
        assert_eq!(font_of(&snap), (Some("Arial".into()), Some(12.0)), "a picture below the text hides nothing");
        snap.selected_shape_ids = vec![1];
        assert_eq!(font_of(&snap), (None, None));
    }

    #[test]
    fn a_symbol_and_its_box_are_one_object() {
        let cell = |place: usize, slot: &str| format!(r#"{{"grid":"g1","kind":"boxes","place":[{place},0],{slot}"want":[1,1],"at":[[0,1],[0,1]]}}"#);
        let (one, two, symbol) = (cell(0, ""), cell(1, ""), cell(0, r#""slot":0,"#));
        let snap = SelectionSnapshot {
            active_slide_id: 256,
            active_slide_index: 1,
            zoom_percent: 100.0,
            selection_kind: SelectionKind::Shapes,
            selected_shape_ids: vec![3, 1, 2],
            shapes: vec![shape(1, &[(TAG_CELL, &one)]), shape(2, &[(TAG_CELL, &two)]), shape(3, &[(TAG_CELL, &symbol)])],
        };
        assert_eq!(object_ids(&snap), [1, 2], "a lasso around two boxes selects two objects");
        assert_eq!(object_ids(&SelectionSnapshot { selected_shape_ids: vec![3, 2], ..snap.clone() }), [3, 2], "its own box is not selected");
        let mut linked = SelectionSnapshot { selected_shape_ids: vec![9, 1, 2], ..snap.clone() };
        linked.shapes.push(shape(9, &[(TAG_LINK, "1")]));
        assert_eq!(object_ids(&linked), [1, 2], "nor is the connector between them");
        assert_eq!(without_links(&linked.shapes, &[9, 3, 2]), [3, 2], "it follows the boxes that are dragged");
        linked.selected_shape_ids = vec![9];
        assert_eq!(object_ids(&linked), [9], "on its own it can be painted");
        let key = |i: usize| object_key(snap.shapes[i].shape_id, &snap.shapes[i].tags);
        assert_eq!(key(0), key(2), "or the box would cover its symbol when it comes to the front");
        assert_ne!(key(0), key(1));
        assert_ne!(object_key(7, &[]), object_key(8, &[]));
    }

    #[test]
    fn a_new_part_goes_right_above_the_part_drawn_before_it() {
        // Frame 1, bar 2, label 3 under a shape 9 of the user. Then a line 7 between bar and label, and a label 8.
        let parts = [(1, false), (2, false), (7, true), (3, false), (8, true)];
        assert_eq!(with_parts_in_order(&[1, 2, 3, 9, 7, 8], &parts), [1, 2, 7, 3, 8, 9]);
        assert_eq!(with_parts_in_order(&[9, 2, 3, 1], &[(1, true), (2, false), (3, false)]), [9, 1, 2, 3], "a new card goes under the chart");
        let new_chart = [(4, true), (5, true)];
        assert_eq!(with_parts_in_order(&[9, 4, 5], &new_chart), [9, 4, 5]);
    }

    #[test]
    fn a_part_that_is_drawn_higher_than_it_stands_goes_up() {
        // A band 2, low in the stack, is a bar now and is drawn after the month line 3 and the bar 4. The user's 9 stays.
        assert_eq!(with_parts_in_order(&[1, 2, 7, 3, 4, 9], &[(1, false), (3, false), (4, false), (2, false)]), [1, 3, 7, 4, 2, 9]);
        // With a new line 5 between them, which else would go up from under the band.
        assert_eq!(with_parts_in_order(&[1, 2, 3, 4, 5], &[(1, false), (3, false), (5, true), (4, false), (2, false)]), [1, 3, 5, 4, 2]);
        // Only then is the slide read again. A part that is gone does not count.
        let names = |names: &str| names.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(!is_restacked(&names("frame band month"), &names("frame month")));
        assert!(is_restacked(&names("frame band month"), &names("frame month band")), "a band that is a bar now");
        assert!(is_restacked(&names("frame month"), &names("frame band month")), "a new one");
    }

    pub(crate) fn shape(shape_id: u32, tags: &[(&str, &str)]) -> ShapeSnapshot {
        ShapeSnapshot {
            shape_id,
            name: String::new(),
            bounds_pt: rect(0.0, 0.0, 10.0, 10.0),
            z_order: 0,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: false,
            text: None,
            tags: tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    #[test]
    fn a_layer_command_on_one_part_is_recognized_from_the_new_order() {
        // Shape 8, a chart with frame 1 and parts 2 and 3, shape 9.
        let before = [8, 1, 2, 3, 9];
        assert_eq!(layer_since(&before, &[8, 2, 3, 9, 1], &[1]), Some(Layer::Front));
        assert_eq!(layer_since(&before, &[8, 2, 1, 3, 9], &[1]), Some(Layer::Forward));
        assert_eq!(layer_since(&before, &[3, 8, 1, 2, 9], &[3]), Some(Layer::Back));
        assert_eq!(layer_since(&before, &[8, 1, 3, 2, 9], &[3]), Some(Layer::Backward));
        assert_eq!(layer_since(&before, &before, &[1]), None);
        assert_eq!(layer_since(&before, &[1, 2, 3, 8, 9], &[1]), None, "the whole chart moved already");
        assert_eq!(layer_since(&before, &[8, 2, 3, 9, 7], &[1]), None, "a part was redrawn");
    }

    #[test]
    fn a_chart_follows_its_frame_once_and_not_after_an_undo() {
        let mut seen = Seen::default();
        // One look at the slide: where the frame is, and where the chart is said to be.
        let mut look = |frame: f64, chart: f64| {
            let at = |left| vec![("a".to_string(), rect(left, 0.0, 200.0, 200.0))];
            let strays = if frame == chart { Vec::new() } else { at(frame) };
            let mut now = Seen { slide: 1, strays, places: at(chart), shapes: vec![shape(frame as u32, &[])], ..Seen::default() };
            let follows = now.follows(&seen);
            let way_back = now.calm.as_ref().map(|shapes| shapes[0].shape_id);
            seen = now;
            (follows, way_back)
        };
        assert_eq!(look(0.0, 0.0), (false, Some(0)));
        assert_eq!([look(5.0, 0.0), look(9.0, 0.0)], [(false, Some(0)); 2], "still moving");
        assert_eq!(look(9.0, 0.0), (true, Some(0)), "at rest, and this is what to go back to");
        assert_eq!([look(9.0, 0.0), look(9.0, 0.0)], [(false, Some(9)); 2], "the chart could not follow: no second try");
        assert_eq!(look(9.0, 9.0), (false, Some(9)));
        assert_eq!([look(9.0, 0.0), look(9.0, 0.0)], [(false, Some(9)); 2], "an undo brought both back");
        assert_eq!([look(0.0, 0.0).0, look(9.0, 0.0).0, look(9.0, 0.0).0], [false, false, true], "the same command again");
    }

    #[test]
    fn an_undone_layer_command_is_not_taken_for_a_new_one() {
        let seen = |stack: &[u32], known: &[&[u32]]| Seen {
            slide: 1,
            selected: vec![9],
            stack: stack.to_vec(),
            known_stacks: known.iter().map(|s| (1, s.to_vec())).collect(),
            ..Seen::default()
        };
        let (was, sent_back) = (&[1, 2, 9, 3][..], &[9, 1, 2, 3][..]);
        assert_eq!(seen(sent_back, &[]).layer_command(&seen(was, &[])), Some(Layer::Back));
        assert_eq!(seen(was, &[was, sent_back]).layer_command(&seen(sent_back, &[])), None, "undone");
        assert_eq!(seen(sent_back, &[was, sent_back]).layer_command(&seen(was, &[])), None, "and done again");
        let other = Seen { selected: vec![1], ..seen(was, &[]) };
        assert_eq!(seen(sent_back, &[]).layer_command(&other), None, "something else was selected");
        let elsewhere = Seen { slide: 2, ..seen(was, &[]) };
        assert!(Seen { slide: 2, ..seen(sent_back, &[was, sent_back]) }.layer_command(&elsewhere).is_some(), "ids repeat on every slide");
    }

    #[test]
    fn a_frame_moved_by_powerpoint_is_a_stray() {
        let frame = |shape_id, left| ShapeSnapshot { bounds_pt: rect(left, 0.0, 200.0, 150.0), ..shape(shape_id, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SHAPE_ROLE, "chart_frame")]) };
        let bar = shape(2, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SHAPE_ROLE, "chart_fb_bar")]);
        let charts = [("cc_chart_1".to_string(), rect(40.0, 0.0, 200.0, 150.0))];
        let selected = BTreeSet::from(["cc_chart_1"]);
        let strays = |shapes: &[ShapeSnapshot], selected: &BTreeSet<&str>| stray_frames(shapes, selected, &charts);
        assert_eq!(strays(&[frame(1, 40.2), bar.clone()], &selected), [], "PowerPoint rounds a little");
        assert_eq!(strays(&[frame(1, 90.0), bar.clone()], &selected), [("cc_chart_1".to_string(), rect(90.0, 0.0, 200.0, 150.0))]);
        assert_eq!(strays(&[frame(1, 90.0), bar.clone()], &BTreeSet::new()), []);
        assert_eq!(strays(&[frame(1, 40.0), frame(5, 90.0), bar], &selected), [], "a pasted copy must not drag the original along");
    }

    #[test]
    fn a_chart_counts_once_and_is_colored_by_series() {
        let snap = SelectionSnapshot {
            active_slide_id: 256,
            active_slide_index: 1,
            zoom_percent: 100.0,
            selection_kind: SelectionKind::Shapes,
            selected_shape_ids: vec![9, 3, 2],
            shapes: vec![
                shape(2, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SERIES_IDX, "0")]),
                shape(3, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SERIES_IDX, "2")]),
                shape(9, &[]),
            ],
        };
        let two = SelectionSnapshot { selected_shape_ids: vec![4, 5, 6], shapes: vec![shape(4, &[(TAG_ELEMENT_ID, "cc_chart_2")]), shape(5, &[(TAG_ELEMENT_ID, "cc_chart_1")]), shape(6, &[(TAG_ELEMENT_ID, "cc_chart_2")])], ..snap.clone() };
        assert_eq!(selected_charts(&two), ["cc_chart_2", "cc_chart_1"], "each once, as clicked");
        assert_eq!(ribbon_state(&two).axes, crate::axis::TWO_CHARTS);
        let order: Vec<u32> = selected_objects(&snap).iter().map(|s| s.shape_id).collect();
        assert_eq!(order, [9, 3], "click order, chart once");
        assert_eq!(ribbon_state(&snap), RibbonState { objects: 2, plain: 1, text: false, has_data: true, decorations: 0, chapter: None, is_fixed: false, same: [false; 2], figure: false, axes: 0, thinkcell: false });
        let frame_only = SelectionSnapshot { selected_shape_ids: vec![4], shapes: vec![shape(4, &[(TAG_ELEMENT_ID, "cc_chart_1")])], ..snap.clone() };
        assert_eq!(ribbon_state(&frame_only), RibbonState { objects: 1, plain: 0, text: false, has_data: true, decorations: 0, chapter: None, is_fixed: false, same: [false; 2], figure: false, axes: 0, thinkcell: false });
        let theirs = |ids: Vec<u32>| SelectionSnapshot { selected_shape_ids: ids, shapes: vec![shape(2, &[(cc_core::ooxml::THINKCELL_TAG, "x")]), shape(9, &[])], ..snap.clone() };
        let is_theirs = |ids| ribbon_state(&theirs(ids)).thinkcell;
        assert_eq!((is_theirs(vec![2]), is_theirs(vec![2, 9]), is_theirs(vec![])), (true, false, false));

        let mut with_diagram = frame_only.clone();
        with_diagram.shapes.push(shape(6, &[(crate::figures::TAG_FIGURE, "{}")]));
        assert!(ribbon_state(&with_diagram).figure, "it can be clicked");

        let mut with_text = snap.clone();
        with_text.shapes.iter_mut().for_each(|s| s.has_text = true);
        assert_eq!(plain_text_ids(&with_text), [9], "chart labels keep their own size");

        let ops = color_ops(&snap, 0x00A896);
        assert!(matches!(&ops[0], ShapeOp::UpdateChartStyle { element_id, series_idx: Some(2), fill_rgb: Some(0x00A896), .. } if element_id == "cc_chart_1"));
        assert_eq!(ops[1], ShapeOp::SetFillRgb { shape_ids: vec![9], rgb: 0x00A896 });
        assert_eq!(ops.len(), 2);
    }
}
