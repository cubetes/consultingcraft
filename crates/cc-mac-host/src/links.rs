//! Connectors that go around what is in their way.
//!
//! They are PowerPoint's own elbow connectors: it draws them, keeps their ends on the boxes and saves them as `<p:cxnSp>`.
//! The plugin only picks the sides they start from and where they bend.

use crate::arrange::{plain_ids, tag};
use crate::com::{rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::hint;
use crate::host::MacPowerPointHost;
use crate::layout::mates;
use crate::smart::cell;
use cc_core::connectors::{elbow_handles, route_connector, ConnectorStyle, ElbowFrame, Point, PortSide, RoutedConnector};
use cc_core::geometry::Rect;
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ROLE};
use serde::Deserialize;
use std::cell::RefCell;

/// Marks a connector of the plugin. Those the user draws stay as they are.
pub(crate) const TAG_LINK: &str = "CC_LINK";
const MSO_CONNECTOR_ELBOW: i32 = 2;
const MSO_ARROWHEAD_TRIANGLE: i32 = 2;
pub(crate) const MSO_LINE: i32 = 9;
const LINE_RGB: u32 = 0x475569;
const CLEARANCE_PT: f64 = 12.0;

/// Number of the connection site in the middle of a side. PowerPoint counts them from the top to the left.
fn site(side: PortSide, count: i32) -> Option<i32> {
    let turn = match side {
        PortSide::North => 0,
        PortSide::West => 1,
        PortSide::South => 2,
        PortSide::East => 3,
    };
    (count > 0 && count % 4 == 0).then(|| 1 + turn * count / 4)
}

/// Whether a connector has to go around this shape, as far as its tags tell.
fn could_block(shape: &ShapeSnapshot) -> bool {
    let is_chart_part = tag(shape, TAG_ELEMENT_ID).is_some() && tag(shape, TAG_SHAPE_ROLE) != Some("chart_frame");
    tag(shape, TAG_LINK).is_none() && !is_chart_part && cell(shape).is_none_or(|c| c.slot.is_none())
}

/// Leaves out the panel behind a box and the label on it.
fn in_the_way(shapes: &[Rect], ends: [&Rect; 2]) -> Vec<Rect> {
    let is_in = |a: &Rect, b: &Rect| a.left >= b.left - 1.0 && a.top >= b.top - 1.0 && a.right() <= b.right() + 1.0 && a.bottom() <= b.bottom() + 1.0;
    shapes.iter().filter(|s| !ends.iter().any(|end| is_in(s, end) || is_in(end, s))).cloned().collect()
}

/// The shapes that have another place, when nothing else has changed.
fn moved(was: &[ShapeSnapshot], now: &[ShapeSnapshot]) -> Option<Vec<(u32, RectPt)>> {
    let place = |(was, now): (&ShapeSnapshot, &ShapeSnapshot)| (was.bounds_pt != now.bounds_pt).then_some((now.shape_id, now.bounds_pt));
    let is_same = |(was, now): (&ShapeSnapshot, &ShapeSnapshot)| ShapeSnapshot { bounds_pt: now.bounds_pt, ..was.clone() } == *now;
    let pairs = || was.iter().zip(now);
    let places: Vec<_> = pairs().filter_map(place).collect();
    (was.len() == now.len() && pairs().all(is_same) && !places.is_empty()).then_some(places)
}

/// The shapes on a slide that the connectors know about.
#[derive(Default)]
struct Scene {
    boxes: Vec<Rect>,
    /// Each connector, from which shape to which.
    links: Vec<(u32, [u32; 2])>,
}

impl Scene {
    /// What a connector is attached to, and at which sites. PowerPoint tears one off that is aligned together with its
    /// boxes, and undoing that only brings back its place, so then it is what it was attached to before. An end that was
    /// pulled off is where the user left it.
    fn ends(&self, link: u32, now: Option<[(u32, i32); 2]>, selected: &[u32], was_here: Option<[u32; 2]>) -> Option<[(u32, i32); 2]> {
        let is_among_others = selected.len() > 1 && selected.contains(&link);
        let before = || self.links.iter().find(|(id, _)| *id == link).map(|(_, ends)| *ends);
        now.or_else(|| Some(was_here.or_else(|| is_among_others.then(before).flatten())?.map(|id| (id, 0))))
    }

    fn route(&self, ends: [u32; 2]) -> Option<RoutedConnector> {
        let find = |id: u32| self.boxes.iter().find(|b| b.id == id.to_string());
        let ends = [find(ends[0])?, find(ends[1])?];
        Some(route_connector(ends[0], ends[1], &in_the_way(&self.boxes, ends), ConnectorStyle::Orthogonal, CLEARANCE_PT))
    }

    /// The lines that change when these shapes move.
    fn dragged(&self, ids: &[u32], dx: f64, dy: f64) -> Vec<Vec<Point>> {
        let shift = |b: &Rect| match ids.iter().any(|id| b.id == id.to_string()) {
            true => Rect { left: b.left + dx, top: b.top + dy, ..b.clone() },
            false => b.clone(),
        };
        let then = Scene { boxes: self.boxes.iter().map(shift).collect(), links: Vec::new() };
        let changed = |ends: &[u32; 2]| then.route(*ends).filter(|route| self.route(*ends).as_ref() != Some(route));
        self.links.iter().map(|(_, ends)| ends).filter_map(changed).map(|route| route.waypoints).collect()
    }
}

/// Which slide it is and where everything on it lies.
type Places = (u32, Vec<(u32, RectPt)>);

#[derive(Default)]
struct Seen {
    slide: u32,
    last: Vec<ShapeSnapshot>,
    calm: Option<Vec<ShapeSnapshot>>,
    /// What was taken care of already. It comes back when that is undone, or when it failed.
    known: Vec<Places>,
    scene: Scene,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
    /// Every place where a connector was attached, and to what.
    static ATTACHED: RefCell<Vec<(u32, RectPt, [u32; 2])>> = const { RefCell::new(Vec::new()) };
}

/// A drag on the canvas that is still going on.
#[derive(Deserialize)]
pub(crate) struct Drag {
    ids: Vec<u32>,
    dx: f64,
    dy: f64,
}

pub(crate) fn preview(drag: &Drag) -> Vec<Vec<Point>> {
    SEEN.with_borrow(|seen| seen.scene.dragged(&drag.ids, drag.dx, drag.dy))
}

/// The shapes that connectors of ours are attached to. The canvas drags them, to show the lines on the way.
pub(crate) fn linked_ids() -> Vec<u32> {
    SEEN.with_borrow(|seen| seen.scene.links.iter().flat_map(|(_, ends)| *ends).collect())
}

/// The slide as it was is no longer one undo away.
pub(crate) fn forget_looks() {
    SEEN.with_borrow_mut(|seen| (seen.calm, seen.last) = (None, Vec::new()));
}

impl MacPowerPointHost {
    /// Connects the selected objects one after the other, in the order they were selected.
    pub fn insert_links(&self) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let slide = self.active_slide()?;
        let ops = self.app.ops();
        let mut boxes = Vec::new();
        for id in plain_ids(&snap) {
            let shape = self.find_shape_by_id(&slide, id)?;
            // Groups, charts and lines have none.
            if shape.get_i32("ConnectionSiteCount").unwrap_or(0) > 0 {
                boxes.push(shape);
            }
        }
        if boxes.len() < 2 {
            return Err(hint("Select two or more shapes to connect them. Charts, groups and lines have no sides to hold on to."));
        }
        self.edit_step(|| {
            for pair in boxes.windows(2) {
                let at = [MSO_CONNECTOR_ELBOW, 0, 0, 10, 10].map(|v| ComVariant::from_i32(v, ops));
                let line = dispatch(slide.get_dispatch("Shapes")?.call_method("AddConnector", &at)?, "Shapes.AddConnector")?;
                let ends = line.get_dispatch("ConnectorFormat")?;
                ends.call_method("BeginConnect", &[ComVariant::from_dispatch(&pair[0]), ComVariant::from_i32(1, ops)])?;
                ends.call_method("EndConnect", &[ComVariant::from_dispatch(&pair[1]), ComVariant::from_i32(1, ops)])?;
                // Stays that way between shapes whose sides the plugin cannot tell.
                line.call_method("RerouteConnections", &[])?;
                let look = line.get_dispatch("Line")?;
                look.get_dispatch("ForeColor")?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(LINE_RGB), ops))?;
                look.put_prop("Weight", ComVariant::from_f32(1.5, ops))?;
                look.put_prop("EndArrowheadStyle", ComVariant::from_i32(MSO_ARROWHEAD_TRIANGLE, ops))?;
                self.set_tag(&line, TAG_LINK, "1")?;
            }
            Ok(())
        })
    }

    /// At the end of every edit of ours, so that connectors and locked sizes follow in the same undo step.
    pub(crate) fn reroute(&self) -> Result<(), HostError> {
        let mut snap = self.selection_snapshot()?;
        let mates = SEEN.with_borrow(|seen| if seen.slide == snap.active_slide_id { mates(&seen.last, &snap.shapes) } else { Vec::new() });
        if !mates.is_empty() {
            self.put_places(&snap, &mates)?;
            snap = self.selection_snapshot()?;
        }
        self.route_links(&snap, true)?;
        forget_looks();
        Ok(())
    }

    /// Leads the connectors around everything. Without `writes` it only finds out: true when one would change.
    fn route_links(&self, snap: &SelectionSnapshot, writes: bool) -> Result<bool, HostError> {
        let before = SEEN.with_borrow_mut(|seen| std::mem::take(&mut seen.scene));
        if !snap.shapes.iter().any(|s| tag(s, TAG_LINK).is_some()) {
            return Ok(false);
        }
        let ops = self.app.ops();
        let stack = self.slide_stack(&self.active_slide()?)?;
        let find = |id: u32| stack.iter().find(|(i, _)| *i == id).map(|(_, shape)| shape);
        let is_solid = |shape: &ComDispatch| {
            let is = |name| shape.get_i32(name).is_ok_and(|v| v != 0);
            is("Visible") && !is("Connector") && shape.get_i32("Type").is_ok_and(|kind| kind != MSO_LINE)
        };
        let rect = |s: &ShapeSnapshot| {
            let b = s.bounds_pt;
            Rect { id: s.shape_id.to_string(), left: b.left, top: b.top, width: b.width, height: b.height }
        };
        let boxes = snap.shapes.iter().filter(|s| could_block(s) && find(s.shape_id).is_some_and(is_solid)).map(rect).collect();
        let mut scene = Scene { boxes, links: Vec::new() };
        let mut has_changed = false;
        for link in snap.shapes.iter().filter(|s| tag(s, TAG_LINK).is_some()) {
            let Some(line) = find(link.shape_id) else { continue };
            let now = link_ends(line);
            let was_here = ATTACHED.with_borrow_mut(|attached| {
                if let Some(ends) = now {
                    attached.retain(|(id, at, _)| (*id, *at) != (link.shape_id, link.bounds_pt));
                    attached.push((link.shape_id, link.bounds_pt, ends.map(|(id, _)| id)));
                }
                attached.iter().find(|(id, at, _)| (*id, *at) == (link.shape_id, link.bounds_pt)).map(|(_, _, ends)| *ends)
            });
            let Some(ends) = before.ends(link.shape_id, now, &snap.selected_shape_ids, was_here) else { continue };
            let Some(route) = scene.route(ends.map(|(id, _)| id)) else { continue };
            scene.links.push((link.shape_id, ends.map(|(id, _)| id)));
            let [Some(from), Some(to)] = ends.map(|(id, _)| find(id)) else { continue };
            let sites = [site(route.start_port, from.get_i32("ConnectionSiteCount")?), site(route.end_port, to.get_i32("ConnectionSiteCount")?)];
            let [Some(start), Some(end)] = sites else { continue };
            if ends.map(|(_, site)| site) != [start, end] {
                // One that only looks attached waits for the next edit, so that nothing comes between undo and redo.
                has_changed |= now.is_some() || was_here.is_none();
                if !writes {
                    continue;
                }
                let format = line.get_dispatch("ConnectorFormat")?;
                format.call_method("BeginConnect", &[ComVariant::from_dispatch(from), ComVariant::from_i32(start, ops)])?;
                format.call_method("EndConnect", &[ComVariant::from_dispatch(to), ComVariant::from_i32(end, ops)])?;
            }
            let adjustments = line.get_dispatch("Adjustments")?;
            let count = adjustments.get_i32("Count")?;
            // A straight line has nothing to adjust. With another number PowerPoint bends it its own way.
            if route.bends == 0 || count as usize + 1 != route.bends {
                continue;
            }
            let frame = elbow_frame(line)?;
            for (i, wanted) in (1..=count).zip(elbow_handles(&frame, &route.waypoints)) {
                let have = adjustments.call_get_with_args("Item", &[ComVariant::from_i32(i, ops)])?.as_f64().unwrap_or(f64::NAN);
                let extent = if i % 2 == 1 { frame.width } else { frame.height };
                if ((wanted - have) * extent).abs() < 0.5 {
                    continue;
                }
                has_changed = true;
                if writes {
                    adjustments.put_item(i, ComVariant::from_f32(wanted as f32, ops))?;
                }
            }
        }
        SEEN.with_borrow_mut(|seen| seen.scene = scene);
        Ok(has_changed)
    }

    /// Lets the connectors follow after PowerPoint moved a box, or something got in their way, and the other shapes of a
    /// size lock after it resized one.
    pub fn follow_links(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        if snap.selection_kind == SelectionKind::Text {
            // Undoing would first meet what is typed here.
            forget_looks();
            return Ok(());
        }
        let mut seen = SEEN.take();
        if seen.slide != snap.active_slide_id {
            seen = Seen { slide: snap.active_slide_id, known: seen.known, ..Seen::default() };
        }
        // Seen twice in the same place: the drag or the held arrow key is over.
        let is_resting = seen.last == snap.shapes;
        if !is_resting || seen.calm.as_ref() == Some(&snap.shapes) {
            seen.last = snap.shapes.clone();
            SEEN.set(seen);
            return Ok(());
        }
        SEEN.set(seen);
        let mates = SEEN.with_borrow(|seen| seen.calm.as_deref().map(|was| mates(was, &snap.shapes)).unwrap_or_default());
        let has_changed = self.route_links(snap, false)? || !mates.is_empty();
        let places: Places = (snap.active_slide_id, snap.shapes.iter().map(|s| (s.shape_id, s.bounds_pt)).collect());
        let was = SEEN.with_borrow_mut(|seen| {
            if !has_changed || seen.known.contains(&places) {
                seen.calm = Some(snap.shapes.clone());
                return None;
            }
            seen.known.push(places);
            Some(seen.calm.take())
        });
        let Some(was) = was else { return Ok(()) };
        let places = was.as_deref().and_then(|was| moved(was, &snap.shapes));
        let was = was.filter(|_| places.is_some());
        let places = places.unwrap_or_default();
        let owners = places.iter().map(|(id, _)| format!("#{id}")).collect();
        self.take_over(snap, was, owners, move |host| host.edit_step(|| host.move_again(&places, &mates)))
    }

    fn put_places(&self, snap: &SelectionSnapshot, places: &[(u32, RectPt)]) -> Result<(), HostError> {
        let slide = self.active_slide()?;
        // Connectors follow by themselves.
        for s in snap.shapes.iter().filter(|s| tag(s, TAG_LINK).is_none()) {
            for (id, to) in places.iter().filter(|(id, to)| *id == s.shape_id && *to != s.bounds_pt) {
                self.put_bounds(&self.find_shape_by_id(&slide, *id)?, to)?;
            }
        }
        Ok(())
    }

    /// Makes PowerPoint's move again, if it was undone, and gives the other shapes of a lock their size.
    fn move_again(&self, places: &[(u32, RectPt)], mates: &[(u32, RectPt)]) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        // Everything gets its size here. A picture that keeps its proportions would start over at the end of the edit.
        SEEN.with_borrow_mut(|seen| seen.last = Vec::new());
        self.put_places(&snap, places)?;
        self.put_places(&snap, mates)?;
        // Once undone, PowerPoint's own move cannot be met again by undoing. The user may still make it once more.
        if places.iter().any(|(id, to)| snap.shapes.iter().any(|s| s.shape_id == *id && s.bounds_pt != *to)) {
            SEEN.with_borrow_mut(|seen| seen.known.pop());
        }
        Ok(())
    }
}

/// The shapes at both ends and the sites the connector is attached to.
fn link_ends(line: &ComDispatch) -> Option<[(u32, i32); 2]> {
    let format = line.get_dispatch("ConnectorFormat").ok()?;
    let end = |name: &str| {
        let is_attached = format.get_i32(&format!("{name}Connected")).is_ok_and(|v| v != 0);
        let shape = is_attached.then(|| format.get_dispatch(&format!("{name}ConnectedShape")).ok()).flatten()?;
        Some((shape.get_u32("Id").ok()?, format.get_i32(&format!("{name}ConnectionSite")).ok()?))
    };
    Some([end("Begin")?, end("End")?])
}

fn elbow_frame(line: &ComDispatch) -> Result<ElbowFrame, HostError> {
    Ok(ElbowFrame {
        left: line.get_f64("Left")?,
        top: line.get_f64("Top")?,
        width: line.get_f64("Width")?,
        height: line.get_f64("Height")?,
        rotation: line.get_f64("Rotation")?,
        flip_h: line.get_i32("HorizontalFlip")? != 0,
        flip_v: line.get_i32("VerticalFlip")? != 0,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn see_a_calm_slide() {
        SEEN.with_borrow_mut(|seen| seen.calm = Some(Vec::new()));
    }

    pub(crate) fn knows_a_way_back() -> bool {
        SEEN.with_borrow(|seen| seen.calm.is_some())
    }
    use crate::smart::TAG_CELL;
    use cc_core::connectors::elbow_path;

    fn shape(shape_id: u32, left: f64, tags: &[(&str, &str)]) -> ShapeSnapshot {
        ShapeSnapshot {
            shape_id,
            name: String::new(),
            bounds_pt: RectPt { left, top: 0.0, width: 10.0, height: 10.0 },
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

    #[test]
    fn sites_are_counted_from_the_top_to_the_left() {
        let sites = |count| [PortSide::North, PortSide::West, PortSide::South, PortSide::East].map(|side| site(side, count));
        assert_eq!(sites(4), [1, 2, 3, 4].map(Some), "a rectangle");
        assert_eq!(sites(8), [1, 3, 5, 7].map(Some), "a circle has the corners in between");
        assert_eq!((sites(6), sites(0)), ([None; 4], [None; 4]), "a triangle, a group");
    }

    #[test]
    fn only_what_the_line_would_cross_is_in_the_way() {
        let symbol = r#"{"grid":"g1","kind":"boxes","place":[0,0],"slot":0,"want":[1,1],"at":[[0,1],[0,1]]}"#;
        assert!(could_block(&shape(1, 0.0, &[])));
        assert!(!could_block(&shape(1, 0.0, &[(TAG_LINK, "1")])), "another connector");
        assert!(!could_block(&shape(1, 0.0, &[(TAG_CELL, symbol)])), "its box is there already");
        assert!(could_block(&shape(1, 0.0, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SHAPE_ROLE, "chart_frame")])));
        assert!(!could_block(&shape(1, 0.0, &[(TAG_ELEMENT_ID, "cc_chart_1"), (TAG_SHAPE_ROLE, "chart_fb_bar")])), "the frame stands for the chart");

        let rect = |id: &str, left: f64, width: f64| Rect { id: id.into(), left, top: 100.0 - width / 4.0, width, height: width / 2.0 };
        let (a, b) = (rect("a", 100.0, 100.0), rect("b", 500.0, 100.0));
        let all = [rect("panel", 0.0, 960.0), a.clone(), rect("label", 120.0, 40.0), rect("wall", 300.0, 80.0), b.clone()];
        let ids: Vec<String> = in_the_way(&all, [&a, &b]).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["wall"], "not the panel behind the boxes, nor a label on one of them");
    }

    #[test]
    fn a_line_comes_off_only_when_it_is_moved_on_its_own() {
        let scene = Scene { boxes: Vec::new(), links: vec![(9, [1, 2])] };
        assert_eq!(scene.ends(9, Some([(1, 3), (2, 1)]), &[9], None), Some([(1, 3), (2, 1)]), "it is attached");
        assert_eq!(scene.ends(9, None, &[1, 2, 9], None), Some([(1, 0), (2, 0)]), "torn off by aligning it with its boxes");
        assert_eq!(scene.ends(9, None, &[9], None), None, "pulled off");
        assert_eq!(scene.ends(9, None, &[1, 2], None), None);
        assert_eq!(scene.ends(8, None, &[1, 2, 8], None), None, "it was never attached");
        assert_eq!(scene.ends(8, None, &[1], Some([1, 2])), Some([(1, 0), (2, 0)]), "PowerPoint's undo put it back, but only its place");
    }

    #[test]
    fn a_drag_shows_only_the_lines_that_change() {
        let rect = |id: &str, left: f64, top: f64| Rect { id: id.into(), left, top, width: 100.0, height: 50.0 };
        let boxes = vec![rect("1", 0.0, 0.0), rect("2", 300.0, 0.0), rect("3", 0.0, 300.0), rect("4", 300.0, 300.0)];
        let scene = Scene { boxes, links: vec![(8, [1, 2]), (9, [3, 4])] };
        let ends = |lines: Vec<Vec<Point>>| lines.iter().map(|l| (l[0], l[l.len() - 1])).collect::<Vec<_>>();
        let at = |x: f64, y: f64| Point { x, y };
        assert_eq!(ends(scene.dragged(&[2], 50.0, 40.0)), [(at(100.0, 25.0), at(350.0, 65.0))]);
        let around = scene.dragged(&[2], -150.0, 300.0);
        assert_eq!(around.len(), 2, "it gets in the way of the other one too: {around:?}");
        assert!(around.iter().any(|line| line.len() > 3));
        assert!(scene.dragged(&[2], 0.0, 0.0).is_empty());
    }

    /// `<p:cxnSp>` is written by PowerPoint, so this reads a slide it saved after the plugin placed the connectors.
    #[test]
    fn a_saved_connector_is_attached_and_runs_as_it_was_led() {
        const PT: f64 = 12700.0;
        let slide = include_str!("../tests/fixtures/connectors-saved-by-powerpoint.xml");
        let parts = |xml: &str, tag: &str| -> Vec<String> {
            let ends = format!("</{tag}>");
            xml.split(&format!("<{tag}>")).skip(1).map(|s| s.split(&ends).next().unwrap().to_string()).collect()
        };
        let after = |xml: &str, tag: &str| xml.split_once(&format!("<{tag} ")).map(|(_, rest)| rest.split('>').next().unwrap().to_string());
        let attr = |tag: &str, name: &str| Some(tag.split_once(&format!("{name}=\""))?.1.split('"').next().unwrap().to_string());
        let number = |xml: &str, tag: &str, name: &str| attr(&after(xml, tag)?, name)?.parse::<f64>().ok();
        let place = |xml: &str| [("a:off", "x"), ("a:off", "y"), ("a:ext", "cx"), ("a:ext", "cy")].map(|(tag, name)| number(&parts_after_properties(xml), tag, name).unwrap() / PT);

        // The symbols are groups, or lie inside a box.
        let outside_groups: String = slide.split("<p:grpSp>").enumerate().map(|(i, s)| if i == 0 { s } else { s.split_once("</p:grpSp>").unwrap().1 }).collect();
        let shapes: Vec<Rect> = (parts(&outside_groups, "p:sp").iter())
            .map(|sp| {
                let [left, top, width, height] = place(sp);
                Rect { id: number(sp, "p:cNvPr", "id").unwrap().to_string(), left, top, width, height }
            })
            .collect();
        let links = parts(slide, "p:cxnSp");
        assert_eq!((shapes.len(), links.len()), (13, 2));
        for link in &links {
            let sides = [PortSide::North, PortSide::West, PortSide::South, PortSide::East];
            let end = |tag: &str| {
                let id = number(link, tag, "id").unwrap().to_string();
                let shape = shapes.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{tag} leads to no shape"));
                (shape, sides[number(link, tag, "idx").unwrap() as usize])
            };
            let ((from, start), (to, end)) = (end("a:stCxn"), end("a:endCxn"));

            let xfrm = after(link, "a:xfrm").unwrap();
            let [left, top, width, height] = place(link);
            let is = |name: &str| attr(&xfrm, name).as_deref() == Some("1");
            let rotation = attr(&xfrm, "rot").map_or(0.0, |r| r.parse::<f64>().unwrap() / 60000.0);
            let frame = ElbowFrame { left, top, width, height, rotation, flip_h: is("flipH"), flip_v: is("flipV") };
            let handles: Vec<f64> = link.split("fmla=\"val ").skip(1).map(|v| v.split('"').next().unwrap().parse::<f64>().unwrap() / 100_000.0).collect();
            assert!(link.contains(&format!("prst=\"bentConnector{}\"", handles.len() + 2)), "{link}");

            let wanted = route_connector(from, to, &in_the_way(&shapes, [from, to]), ConnectorStyle::Orthogonal, CLEARANCE_PT);
            assert_eq!((wanted.start_port, wanted.end_port), (start, end));
            let drawn = elbow_path(&frame, &handles);
            // The site on the long side of an arrow is a bit behind its middle, so there only the bends are the same.
            let far = |a: &Point, b: &Point| (a.x - b.x).hypot(a.y - b.y);
            assert!(drawn.len() == wanted.waypoints.len() && drawn.iter().zip(&wanted.waypoints).all(|(a, b)| far(a, b) < 9.0), "{drawn:?} instead of {wanted:?}");
            for ((is, wanted), extent) in handles.iter().zip(elbow_handles(&frame, &wanted.waypoints)).zip([width, height, width]) {
                assert!(((is - wanted) * extent).abs() < 0.5, "{handles:?}: {is} instead of {wanted}");
            }
        }
    }

    fn parts_after_properties(xml: &str) -> String {
        xml.split_once("<p:spPr").unwrap().1.to_string()
    }

    #[test]
    fn a_move_is_told_from_any_other_change() {
        let was = vec![shape(1, 0.0, &[]), shape(2, 50.0, &[]), shape(3, 5.0, &[(TAG_LINK, "1")])];
        let mut now = was.clone();
        (now[1].bounds_pt.left, now[2].bounds_pt.width) = (90.0, 80.0);
        assert_eq!(moved(&was, &now), Some(vec![(2, now[1].bounds_pt), (3, now[2].bounds_pt)]));
        let torn_off = [&was[..2], &now[2..]].concat();
        assert_eq!(moved(&was, &torn_off), Some(vec![(3, now[2].bounds_pt)]), "the boxes were in line already");
        now[0].text = Some("New".into());
        assert_eq!(moved(&was, &now), None, "undoing would lose the text");
        assert_eq!(moved(&was, &was[..2]), None, "a connector was deleted");
        assert_eq!(moved(&was, &was), None);
    }
}
