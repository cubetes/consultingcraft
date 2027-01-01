//! Copy, cut, delete and paste of whole charts. A chart is many loose shapes and a click selects its frame alone, so that
//! is all PowerPoint copies. Each frame carries its own chart, and a pasted one is drawn from that under a free id.

use crate::arrange::tag;
use crate::chart_host::{can_draw, sheet_of, stored_chart, DATA_GONE};
use crate::com::ComDispatch;
use crate::host::MacPowerPointHost;
use crate::ole_storage::create_ole_container_bytes;
use crate::sources::TAG_SOURCE;
use crate::take_over::{forget_looks, is_taking_over};
use crate::write_log_line;
use cc_charts::sequence::SequenceChartModel;
use cc_datasheet::Datasheet;
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeSnapshot};
use cc_ooxml::persistence::{decode_payload_chunks, RectPtBaseline, SlideContainerPackage, SlideModel, TrackedObject, FORMAT_VERSION};
use cc_ooxml::xlsx::{XlsxSheet, XlsxWorkbook};
use cc_ooxml::{TAG_ELEMENT_ID, TAG_PAYLOAD_CHUNKS, TAG_SHAPE_ROLE};
use std::cell::RefCell;
use std::collections::BTreeSet;

const FRAME: &str = "chart_frame";

/// A slide at the last look.
struct Look {
    deck: String,
    slide: u32,
    /// How many edits of ours there were by then. After another one, Undo would take that back.
    edits: usize,
    selected: Vec<u32>,
    shapes: Vec<ShapeSnapshot>,
}

thread_local! {
    static LOOK: RefCell<Option<Look>> = const { RefCell::new(None) };
}

/// A chart to draw once more.
struct Copy {
    model: SequenceChartModel,
    sheet: Datasheet,
    source: Option<String>,
    is_selected: bool,
}

/// The copies of one chart, and the shapes that were pasted for them.
struct Pasted {
    chart: String,
    shapes: Vec<u32>,
    copies: Vec<Copy>,
}

/// The frames of a slide, each with the id of its chart.
fn frames(shapes: &[ShapeSnapshot]) -> impl Iterator<Item = (&ShapeSnapshot, &str)> {
    shapes.iter().filter(|s| tag(s, TAG_SHAPE_ROLE) == Some(FRAME)).filter_map(|s| Some((s, tag(s, TAG_ELEMENT_ID)?)))
}

/// The charts whose frames are among these shapes. With two frames of one id nobody knows which parts are whose, and a
/// frame stands for itself.
fn whole_charts(shapes: &[ShapeSnapshot], ids: &[u32]) -> BTreeSet<String> {
    let is_alone = |chart: &str| frames(shapes).filter(|f| f.1 == chart).count() == 1;
    frames(shapes).filter(|(frame, chart)| ids.contains(&frame.shape_id) && is_alone(chart)).map(|(_, chart)| chart.into()).collect()
}

/// What a frame carries: its chart and the sheet of it, without what only counts on one slide.
fn one_chart(pkg: &SlideContainerPackage, chart: &TrackedObject) -> Option<SlideContainerPackage> {
    let sheet = sheet_of(pkg, chart)?.clone();
    let chart = TrackedObject { linked_shapes: Vec::new(), shape_ids: Vec::new(), ..chart.clone() };
    Some(SlideContainerPackage {
        model: SlideModel { format_version: FORMAT_VERSION, container_id: chart.element_id.clone(), objects: vec![chart] },
        datasheet: XlsxWorkbook::single_sheet(sheet),
        meta: Default::default(),
    })
}

impl MacPowerPointHost {
    /// Gives each frame its chart as `pkg` has it. One that is out of date would give a copy old numbers.
    pub(crate) fn keep_frames(&self, slide_id: u32, pkg: &SlideContainerPackage) -> Result<(), HostError> {
        let mut found: Vec<(String, u32, ComDispatch)> = Vec::new();
        for shape in self.items(&self.find_slide_by_id(slide_id)?.get_dispatch("Shapes")?)? {
            if self.tag_on(&shape, TAG_SHAPE_ROLE).as_deref() == Some(FRAME) {
                found.extend(self.tag_on(&shape, TAG_ELEMENT_ID).map(|chart| Ok((chart, shape.get_u32("Id")?, shape))).transpose()?);
            }
        }
        for (chart, id, frame) in &found {
            let Some(object) = pkg.model.objects.iter().find(|o| o.element_id == *chart) else { continue };
            // A pasted frame brings numbers of its own. In a deck from before, no chart knows its shapes yet.
            let is_alone = found.iter().filter(|f| f.0 == *chart).count() == 1;
            if !object.shape_ids.contains(id) && !(object.shape_ids.is_empty() && is_alone) {
                continue;
            }
            let Some(own) = one_chart(pkg, object) else { continue };
            let blob = create_ole_container_bytes(&self.frameworks, &own).map_err(HostError::Internal)?;
            if self.carried(frame).as_ref() == Some(&blob) {
                continue;
            }
            if let Err(err) = self.write_payload(frame, &blob) {
                // Half of it, or the one from before, is worse than none.
                let _ = self.delete_tag(frame, TAG_PAYLOAD_CHUNKS);
                return Err(err);
            }
        }
        Ok(())
    }

    fn carried(&self, frame: &ComDispatch) -> Option<Vec<u8>> {
        decode_payload_chunks(&self.read_tags_from_dispatch(frame)).ok().flatten()
    }

    /// Makes charts of their own out of the frames that PowerPoint copied since the last look. `true` when the slide is no
    /// longer what `snap` shows.
    pub(crate) fn adopt_copies(&self, snap: &SelectionSnapshot) -> Result<bool, HostError> {
        let (deck, slide_id) = (self.deck_path()?, snap.active_slide_id);
        let now = Look { deck: deck.clone(), slide: slide_id, edits: self.edits.get(), selected: snap.selected_shape_ids.clone(), shapes: snap.shapes.clone() };
        let before = LOOK.replace(Some(now)).filter(|look| look.deck == deck && look.slide == slide_id);
        let was_there = |id: u32| before.iter().flat_map(|look| &look.shapes).any(|s| s.shape_id == id);
        let new: BTreeSet<&str> = frames(&snap.shapes).filter(|(frame, _)| !was_there(frame.shape_id)).map(|(_, chart)| chart).collect();
        // When a chart goes in the same moment, this is no paste: an undo took our copy and brought back what was pasted.
        let has_gone = |chart: &str| frames(&snap.shapes).all(|f| f.1 != chart);
        if new.is_empty() || before.iter().flat_map(|look| frames(&look.shapes)).any(|(_, chart)| has_gone(chart)) {
            return Ok(false);
        }
        let slide = self.find_slide_by_id(slide_id)?;
        let pkg = self.read_slide_package(slide_id)?;
        let mut pasted = Vec::new();
        for chart in new {
            match self.pasted_from(&slide, snap, before.as_ref(), pkg.as_ref(), chart) {
                Ok(found) => pasted.extend(found),
                Err(why) => write_log_line(&format!("event=copy_left_alone slide_id={slide_id} chart={chart} why=\"{why}\"")),
            }
        }
        if pasted.is_empty() {
            return Ok(false);
        }
        let goal = before.filter(|look| look.edits == self.edits.get()).map(|look| look.shapes);
        let arrived = pasted.iter().flat_map(|p| &p.shapes).map(|id| format!("+{id}")).collect();
        let selected = if snap.selection_kind == SelectionKind::Shapes { snap.selected_shape_ids.clone() } else { Vec::new() };
        // What was pasted is gone by then, so the edit itself selects the copies.
        let unselected = SelectionSnapshot { selection_kind: SelectionKind::Shapes, selected_shape_ids: Vec::new(), ..snap.clone() };
        self.take_over(&unselected, goal, arrived, move |host| host.draw_pasted(slide_id, pasted, selected))?;
        if !is_taking_over() {
            forget_looks();
        }
        Ok(true)
    }

    /// The copies among the frames of one chart; an error says why they stay as they are. PowerPoint gives a copy any free
    /// number, so only what was there before, or what the package knows, tells the original.
    fn pasted_from(&self, slide: &ComDispatch, snap: &SelectionSnapshot, before: Option<&Look>, pkg: Option<&SlideContainerPackage>, chart: &str) -> Result<Option<Pasted>, String> {
        let all: Vec<u32> = frames(&snap.shapes).filter(|f| f.1 == chart).map(|(frame, _)| frame.shape_id).collect();
        let carried = |id: u32| self.find_shape_by_id(slide, id).ok().and_then(|frame| self.carried(&frame));
        let read = |raw: &Option<Vec<u8>>| raw.as_ref().and_then(|raw| SlideContainerPackage::decode_auto(raw).ok());
        let stored = pkg.and_then(|pkg| Some((pkg, pkg.model.objects.iter().find(|o| o.element_id == chart)?)));
        let there: Option<Vec<u32>> = before.map(|look| look.shapes.iter().map(|s| s.shape_id).collect());
        // The shapes that were not pasted.
        let own = match (stored, there) {
            (_, Some(there)) if all.iter().any(|id| there.contains(id)) => there,
            (None, there) => there.unwrap_or_default(),
            (Some((pkg, object)), there) if all.len() == 1 => {
                // First seen, or back after a cut or an undo. A chart that was deleted can have left its numbers under this id.
                let is_other = there.is_some() && read(&carried(all[0])).is_some_and(|own| Some(own) != one_chart(pkg, object));
                match there {
                    Some(there) if is_other => there,
                    _ => return Ok(None),
                }
            }
            (Some((_, object)), _) if all.iter().filter(|id| object.shape_ids.contains(id)).count() == 1 => object.shape_ids.clone(),
            _ => return Err("the original is not known".into()),
        };
        let shape = |id: u32| snap.shapes.iter().find(|s| s.shape_id == id);
        let original = match all.iter().filter(|id| own.contains(id)).collect::<Vec<_>>()[..] {
            [one] => shape(*one),
            _ => None,
        };
        let of_original = original.and_then(|frame| carried(frame.shape_id));
        let mut copies = Vec::new();
        for frame in all.iter().filter(|id| !own.contains(id)).filter_map(|id| shape(*id)) {
            let raw = carried(frame.shape_id);
            let is_copy_of = |original: &ShapeSnapshot| {
                let (a, b) = (original.bounds_pt, frame.bounds_pt);
                let is_same_size = (a.width - b.width).abs() < 0.5 && (a.height - b.height).abs() < 0.5;
                // Without numbers, as in a deck from before, it can be another chart of this id. ⌘D copies what is selected.
                raw == of_original && (raw.is_some() || is_same_size && before.is_some_and(|look| look.selected.contains(&original.shape_id)))
            };
            let on_slide = || original.filter(|frame| is_copy_of(frame)).and(pkg).and_then(|pkg| stored_chart(pkg, chart));
            let (mut model, sheet) = on_slide().or_else(|| stored_chart(&read(&raw)?, chart)).ok_or("its frame carries no numbers")?;
            can_draw(model.look).map_err(|err| err.to_string())?;
            let RectPt { left, top, width, height } = frame.bounds_pt;
            model.bounds_pt = RectPtBaseline { left, top, width, height };
            copies.push(Copy { model, sheet, source: tag(frame, TAG_SOURCE).map(Into::into), is_selected: snap.selected_shape_ids.contains(&frame.shape_id) });
        }
        let shapes = snap.shapes.iter().filter(|s| tag(s, TAG_ELEMENT_ID) == Some(chart) && !own.contains(&s.shape_id)).map(|s| s.shape_id).collect();
        Ok(Some(Pasted { chart: chart.into(), shapes, copies }))
    }

    /// Works whether or not PowerPoint's own copy is still there.
    fn draw_pasted(&self, slide_id: u32, pasted: Vec<Pasted>, mut selected: Vec<u32>) -> Result<(), HostError> {
        self.with_undo_transaction("ConsultingCraft Copy Chart", || {
            let slide = self.find_slide_by_id(slide_id)?;
            let mut failed = Ok(());
            for Pasted { chart, shapes, copies } in pasted {
                // Found before anything is drawn, and by their label too: a new shape can get the number of one that is gone.
                let is_pasted = |shape: &ComDispatch| self.tag_on(shape, TAG_ELEMENT_ID).as_ref() == Some(&chart);
                let old: Vec<ComDispatch> = shapes.iter().filter_map(|id| self.find_shape_by_id(&slide, *id).ok()).filter(is_pasted).collect();
                let drawn = copies.into_iter().map(|copy| Ok((copy.is_selected, self.draw_copy(slide_id, copy)?))).collect::<Result<Vec<_>, HostError>>();
                match drawn {
                    Ok(drawn) => {
                        old.iter().try_for_each(|shape| shape.call_method("Delete", &[]).map(drop))?;
                        selected.retain(|id| !shapes.contains(id));
                        selected.extend(drawn.into_iter().filter(|copy| copy.0).map(|copy| copy.1));
                    }
                    Err(err) => {
                        // What was pasted is undone by now, and must not go without a word.
                        if old.is_empty() {
                            crate::tell("copy_chart", &err);
                        }
                        failed = Err(err);
                    }
                }
            }
            failed.and_then(|_| self.select_shapes(&selected))
        })
    }

    /// Draws it where its model says, under an id that is free, and gives back the number of its frame.
    fn draw_copy(&self, slide_id: u32, mut copy: Copy) -> Result<u32, HostError> {
        copy.model.same_scale = None;
        let (_, frame) = self.draw_under_new_id(slide_id, &mut copy.model, &copy.sheet, &[])?;
        if let Some(source) = copy.source {
            self.set_tag(&self.find_shape_by_id(&self.find_slide_by_id(slide_id)?, frame)?, TAG_SOURCE, &source)?;
        }
        Ok(frame)
    }

    /// A chart of this slide once more, at another place.
    pub(crate) fn copy_chart(&self, element_id: &str, at: RectPt) -> Result<(), HostError> {
        let slide_id = self.active_slide()?.get_u32("SlideID")?;
        let pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        let (mut model, sheet) = self.open_chart(slide_id, &pkg, element_id)?;
        model.bounds_pt = RectPtBaseline { left: at.left, top: at.top, width: at.width, height: at.height };
        let source = self.tag_on(&self.frame_of(slide_id, element_id)?, TAG_SOURCE);
        self.with_undo_transaction("ConsultingCraft Copy Chart", || {
            let frame = self.draw_copy(slide_id, Copy { model, sheet, source, is_selected: true })?;
            self.select_shapes(&[frame])
        })
    }

    /// Selects these shapes. With `is_whole` also all parts of the charts whose frames are among them, and each frame gets
    /// its numbers before: PowerPoint is about to copy or cut what is selected.
    pub(crate) fn select_charts(&self, shape_ids: &[u32], is_whole: bool) -> Result<(), HostError> {
        if !is_whole {
            return self.select_shapes(shape_ids);
        }
        let snap = self.selection_snapshot()?;
        let kept = self.read_slide_package(snap.active_slide_id).and_then(|pkg| pkg.map_or(Ok(()), |pkg| self.keep_frames(snap.active_slide_id, &pkg)));
        if let Err(err) = kept {
            write_log_line(&format!("event=keep_frames_err slide_id={} err=\"{err}\"", snap.active_slide_id));
        }
        let charts = whole_charts(&snap.shapes, shape_ids);
        let is_wanted = |s: &&ShapeSnapshot| shape_ids.contains(&s.shape_id) || tag(s, TAG_ELEMENT_ID).is_some_and(|id| charts.contains(id));
        self.select_shapes(&snap.shapes.iter().filter(is_wanted).map(|s| s.shape_id).collect::<Vec<_>>())
    }

    /// Deletes these shapes and all parts of the charts whose frames are among them, with their numbers.
    pub(crate) fn delete_charts(&self, shape_ids: &[u32]) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let charts = whole_charts(&snap.shapes, shape_ids);
        let is_theirs = |shape: &ComDispatch| shape.get_u32("Id").is_ok_and(|id| shape_ids.contains(&id)) || self.tag_on(shape, TAG_ELEMENT_ID).is_some_and(|id| charts.contains(&id));
        self.with_undo_transaction("ConsultingCraft Delete Chart", || {
            for shape in self.items(&self.active_slide()?.get_dispatch("Shapes")?)?.iter().filter(|shape| is_theirs(shape)) {
                shape.call_method("Delete", &[])?;
            }
            // Numbers that cannot be read stay as they are.
            let Ok(Some(mut pkg)) = self.read_slide_package(snap.active_slide_id) else { return Ok(()) };
            let (gone, left): (Vec<_>, Vec<_>) = pkg.model.objects.iter().cloned().partition(|o| charts.contains(&o.element_id));
            if gone.is_empty() {
                return Ok(());
            }
            let sheets = |charts: &[TrackedObject]| charts.iter().filter_map(|o| sheet_of(&pkg, o)).map(|sheet| sheet.name.clone()).collect::<BTreeSet<_>>();
            let unused = &sheets(&gone) - &sheets(&left);
            pkg.model.objects = left;
            pkg.datasheet.sheets.retain(|sheet| !unused.contains(&sheet.name));
            if pkg.datasheet.sheets.is_empty() {
                pkg.datasheet.sheets.push(XlsxSheet::new("Sheet1"));
            }
            self.write_slide_package(snap.active_slide_id, &pkg)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::spare::tests::{deck, host, Deck, Shape, Slide, DECK, REFUSED, STEPS};
    use crate::sheet::tests::{chart, sheet, ID};
    use cc_charts::labels::ManualLabelOffset;
    use cc_charts::sequence::SequenceChartKind;
    use cc_office_com::ShapeOp;

    const LINK: &str = "{\"path\":\"/Plan.xlsx\"}";

    fn numbers(value: &str) -> Datasheet {
        sheet(&[&["", "2026", "2027"], &["Rover", value, "20"], &["Finch", "30", "40"]])
    }

    /// A deck of two slides with nothing on them.
    fn open_deck() -> MacPowerPointHost {
        LOOK.set(None);
        STEPS.take();
        REFUSED.set("");
        DECK.set(Deck { path: "/Plan.pptx".into(), slides: [256, 257].map(|id| Slide { id, ..Default::default() }).into(), ..Default::default() });
        host()
    }

    /// The same with a chart on the first one.
    fn with_chart(value: &str) -> MacPowerPointHost {
        let host = open_deck();
        host.draw_under_new_id(256, &mut chart(SequenceChartKind::StackedColumn), &numbers(value), &[]).unwrap();
        look(&host);
        host
    }

    /// One look of the overlay at the slide in front.
    fn look(host: &MacPowerPointHost) -> bool {
        let snap = host.selection_snapshot().unwrap();
        host.keep_taking_over(&snap) || host.adopt_copies(&snap).unwrap()
    }

    fn look_on(host: &MacPowerPointHost) {
        assert!((0..9).any(|_| !look(host)), "it comes to an end");
    }

    fn change(host: &MacPowerPointHost, id: &str, value: &str) {
        let mut pkg = host.read_slide_package(256).unwrap().unwrap();
        let (mut model, _) = stored_chart(&pkg, id).unwrap();
        host.recompile_chart_on_slide(256, id, &mut model, &numbers(value), &mut pkg).unwrap();
    }

    fn is_part(shape: &Shape, id: &str) -> bool {
        shape.tags.iter().any(|(key, value)| key == TAG_ELEMENT_ID && value == id)
    }

    fn parts(slide: usize, id: &str) -> Vec<Shape> {
        deck().slides[slide].shapes.iter().filter(|s| is_part(s, id)).cloned().collect()
    }

    fn frame(slide: usize, id: &str) -> Shape {
        parts(slide, id).into_iter().find(|s| s.name == format!("{id}_frame")).unwrap()
    }

    fn carried(shape: &Shape) -> Option<SlideContainerPackage> {
        decode_payload_chunks(&shape.tags).unwrap().map(|raw| SlideContainerPackage::decode_auto(&raw).unwrap())
    }

    /// The first number of a chart, as the slide keeps it.
    fn number(host: &MacPowerPointHost, slide_id: u32, id: &str) -> String {
        let pkg = host.read_slide_package(slide_id).unwrap().unwrap();
        stored_chart(&pkg, id).unwrap().1.get_raw(1, 1).into()
    }

    fn charts(slide: usize) -> Vec<String> {
        let mut ids: Vec<String> = deck().slides[slide].shapes.iter().flat_map(|s| &s.tags).filter(|t| t.0 == TAG_ELEMENT_ID).map(|t| t.1.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// What PowerPoint does with shapes that were copied: the same labels, numbers from `first` on, a bit aside, selected.
    fn paste(copied: &[Shape], slide: usize, first: u32) {
        DECK.with_borrow_mut(|deck| {
            STEPS.with_borrow_mut(|steps| steps.push(deck.clone()));
            deck.front = slide;
            deck.selected = (first..).take(copied.len()).collect();
            deck.slides[slide].shapes.extend(copied.iter().zip(first..).map(|(shape, key)| {
                let at = shape.at.unwrap();
                Shape { key, at: Some([at[0] + 12.0, at[1] + 12.0, at[2], at[3]]), ..shape.clone() }
            }));
        });
    }

    fn undo() {
        DECK.with_borrow_mut(|deck| *deck = STEPS.with_borrow_mut(Vec::pop).unwrap());
    }

    fn go_to(slide: usize) {
        DECK.with_borrow_mut(|deck| (deck.front, deck.selected) = (slide, Vec::new()));
    }

    fn select(ids: &[u32]) {
        DECK.with_borrow_mut(|deck| deck.selected = ids.to_vec());
    }

    /// The slide without what the package, the spare copy and the time say.
    fn drawn(slide: usize) -> Vec<(u32, String, Option<[f64; 4]>)> {
        deck().slides[slide].shapes.iter().map(|s| (s.key, s.name.clone(), s.at)).collect()
    }

    #[test]
    fn a_slide_is_read_once_in_a_look() {
        let host = with_chart("10");
        // Somebody has moved its parts.
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.iter_mut().filter_map(|s| s.at.as_mut()).for_each(|at| at[0] += 9.0));
        let changes = crate::com::CHANGES.get();
        let snap = host.selection_snapshot().unwrap();
        assert!(!look(&host));
        assert_eq!(crate::com::CHANGES.get(), changes, "nothing was written, so what was read is still true");
        let of = |seen| host.reconcile_active_slide(seen).unwrap().0;
        assert!(!of(None).edits.is_empty());
        assert_eq!(of(Some(&snap.shapes)), of(None));
        change(&host, ID, "20");
        assert_ne!(crate::com::CHANGES.get(), changes);
    }

    #[test]
    fn nobody_has_changed_a_chart_by_hand_while_its_copy_is_drawn() {
        let host = with_chart("10");
        look_on(&host);
        paste(&parts(0, ID), 0, 700);
        crate::ACTIVE_HOST.set(Some(host));
        let edits = crate::overlay_bridge::tests::look()["external_edits"].take();
        assert!(is_taking_over());
        crate::ACTIVE_HOST.take();
        assert_eq!(edits, serde_json::json!([]));
    }

    #[test]
    fn a_frame_carries_its_own_chart_after_each_change() {
        let host = with_chart("10");
        host.draw_under_new_id(256, &mut chart(SequenceChartKind::Line), &numbers("77"), &[]).unwrap();
        for value in ["11", "12"] {
            change(&host, ID, value);
            let own = carried(&frame(0, ID)).unwrap();
            assert_eq!((own.model.objects.len(), own.datasheet.sheets.len()), (1, 1));
            assert_eq!(stored_chart(&own, ID).unwrap().1.get_raw(1, 1), value);
        }
        assert_eq!(stored_chart(&carried(&frame(0, "cc_chart_2")).unwrap(), "cc_chart_2").unwrap().1.get_raw(1, 1), "77");
        assert!(parts(0, ID).iter().filter(|s| carried(s).is_some()).count() == 1, "only the frame");
        let ids = &host.read_slide_package(256).unwrap().unwrap().model.objects[0].shape_ids;
        assert_eq!(*ids, parts(0, ID).iter().map(|s| s.key).collect::<Vec<_>>());
        let snap = host.selection_snapshot().unwrap();
        assert!(snap.shapes.iter().flat_map(|s| &s.tags).all(|t| !t.0.starts_with("CC_PAYLOAD_")), "the look at the slide does not read them");
        let spare = deck().slides[0].shapes.iter().find(|s| s.name == "CC_SLIDE_CONTAINER").and_then(|s| cc_ooxml::spare::Spare::read(&s.alt)).unwrap();
        assert_eq!(spare.shapes.iter().filter(|s| s.2.iter().any(|t| t.0 == TAG_PAYLOAD_CHUNKS)).count(), 1, "and the spare copy has them once");
    }

    #[test]
    fn a_frame_that_cannot_take_its_numbers_blocks_nothing_and_keeps_no_old_ones() {
        let host = with_chart("10");
        let mut pkg = host.read_slide_package(256).unwrap().unwrap();
        pkg.model.objects[0].title = "Second".into();
        REFUSED.set("Add cc_chart_1_frame");
        host.write_slide_package(256, &pkg).unwrap();
        REFUSED.set("");
        assert_eq!(host.read_slide_package(256).unwrap().unwrap().model.objects[0].title, "Second");
        assert!(carried(&frame(0, ID)).is_none());
        host.write_slide_package(256, &pkg).unwrap();
        assert_eq!(carried(&frame(0, ID)).unwrap().model.objects[0].title, "Second", "the next change makes up for it");
    }

    #[test]
    fn a_duplicate_becomes_a_chart_of_its_own_whatever_number_it_got() {
        for first in [3, 5000] {
            let host = with_chart("10");
            DECK.with_borrow_mut(|deck| {
                let frame = deck.slides[0].shapes.iter_mut().find(|s| s.name == "cc_chart_1_frame").unwrap();
                frame.tags.push((TAG_SOURCE.into(), LINK.into()));
            });
            let mut pkg = host.read_slide_package(256).unwrap().unwrap();
            let (mut model, ds) = stored_chart(&pkg, ID).unwrap();
            model.manual_label_offsets.insert("cc_chart_1_cat_0".into(), ManualLabelOffset { dx_pt: 9.0, dy_pt: 4.0 });
            model.same_scale = Some("a".into());
            host.recompile_chart_on_slide(256, ID, &mut model, &ds, &mut pkg).unwrap();
            look(&host);
            let (before, original) = (drawn(0), frame(0, ID));

            paste(&[original.clone()], 0, first);
            look_on(&host);
            assert_eq!(charts(0), [ID, "cc_chart_2"], "first number {first}");
            assert_eq!(&drawn(0)[..before.len()], &before[..], "the original is as it was");
            let copy = frame(0, "cc_chart_2");
            assert_eq!(copy.at.unwrap(), [52.0, 72.0, 560.0, 360.0], "where it was pasted");
            assert!(copy.tags.contains(&(TAG_SOURCE.into(), LINK.into())));
            assert_eq!(parts(0, "cc_chart_2").len(), parts(0, ID).len());
            assert_eq!(number(&host, 256, "cc_chart_2"), "10");
            assert_eq!(deck().selected, [copy.key]);
            let pkg = host.read_slide_package(256).unwrap().unwrap();
            let model = stored_chart(&pkg, "cc_chart_2").unwrap().0;
            assert_eq!(model.manual_label_offsets.keys().collect::<Vec<_>>(), ["cc_chart_2_cat_0"]);
            assert_eq!((model.same_scale, model.look), (None, stored_chart(&pkg, ID).unwrap().0.look));

            // One step back, and it stays undone.
            undo();
            for _ in 0..5 {
                assert!(!look(&host));
            }
            assert_eq!(drawn(0), before);
        }
    }

    #[test]
    fn a_chart_that_changed_after_it_was_copied_is_pasted_as_it_was() {
        let host = with_chart("10");
        let copied = frame(0, ID);
        change(&host, ID, "99");
        look(&host);
        paste(&[copied], 0, 3);
        look_on(&host);
        assert_eq!((number(&host, 256, ID), number(&host, 256, "cc_chart_2")), ("99".into(), "10".into()));
    }

    #[test]
    fn on_another_slide_a_chart_keeps_its_numbers() {
        for whole in [false, true] {
            let host = with_chart("10");
            let copied = if whole { parts(0, ID) } else { vec![frame(0, ID)] };
            go_to(1);
            look(&host);
            paste(&copied, 1, 2);
            look_on(&host);
            assert_eq!(charts(1), [ID]);
            assert_eq!((parts(1, ID).len(), number(&host, 257, ID)), (parts(0, ID).len(), "10".into()), "whole: {whole}");
            assert_eq!(deck().selected, [frame(1, ID).key]);
            undo();
            look_on(&host);
            assert!(deck().slides[1].shapes.is_empty());
        }
    }

    #[test]
    fn beside_another_chart_of_the_same_id_each_keeps_its_numbers() {
        // The number of the original is known from the look before, or on a slide first seen, from the package.
        for is_seen in [true, false] {
            let host = with_chart("10");
            let copied = parts(0, ID);
            go_to(1);
            host.draw_under_new_id(257, &mut chart(SequenceChartKind::Line), &numbers("55"), &[]).unwrap();
            look_on(&host);
            let own = drawn(1);
            paste(&copied, 1, 2);
            if !is_seen {
                LOOK.set(None);
            }
            look_on(&host);
            assert_eq!(charts(1), [ID, "cc_chart_2"]);
            assert_eq!((number(&host, 257, ID), number(&host, 257, "cc_chart_2")), ("55".into(), "10".into()));
            let left: Vec<_> = drawn(1).into_iter().filter(|s| own.contains(s)).collect();
            assert_eq!(left, own, "nothing of the chart that was there goes");
            assert_eq!(parts(1, "cc_chart_2").len(), copied.len());
        }
    }

    #[test]
    fn two_charts_pasted_at_once_with_something_else_are_drawn_beside_it() {
        let host = with_chart("10");
        host.draw_under_new_id(256, &mut chart(SequenceChartKind::Line), &numbers("77"), &[]).unwrap();
        let note = Shape { name: "Note".into(), at: Some([1.0; 4]), ..Default::default() };
        let copied = [parts(0, ID), vec![note], parts(0, "cc_chart_2")].concat();
        go_to(1);
        look(&host);
        paste(&copied, 1, 2);
        look_on(&host);
        assert_eq!(charts(1).len(), 2);
        let numbers: BTreeSet<String> = charts(1).iter().map(|id| number(&host, 257, id)).collect();
        assert_eq!(numbers, BTreeSet::from(["10".into(), "77".into()]));
        assert_eq!(deck().slides[1].shapes.iter().filter(|s| s.name == "Note").count(), 1);
        assert_eq!(deck().slides[1].shapes.len(), copied.len() + 1, "and the hidden shape with the numbers");
        // Undo takes our step first and then the paste: what comes back is left alone.
        undo();
        look_on(&host);
        assert_eq!((charts(1).len(), deck().slides[1].shapes.len()), (2, copied.len()));
        undo();
        look_on(&host);
        assert!(deck().slides[1].shapes.is_empty());
    }

    #[test]
    fn what_is_no_copy_or_not_certain_stays_as_it_is() {
        let is_untouched = |host: &MacPowerPointHost, slide: usize, what: &str| {
            let before = deck().slides[slide].clone();
            look_on(host);
            assert_eq!(deck().slides[slide], before, "{what}");
        };
        let without_numbers = |shape: Shape| Shape { tags: shape.tags.iter().filter(|t| !t.0.starts_with("CC_PAYLOAD_")).cloned().collect(), ..shape };

        // A whole slide brings its numbers along.
        let host = with_chart("10");
        DECK.with_borrow_mut(|deck| deck.slides[1].shapes = deck.slides[0].shapes.clone());
        go_to(1);
        is_untouched(&host, 1, "a slide that was duplicated");

        // Back after a cut, under other numbers.
        let host = with_chart("10");
        let cut = parts(0, ID);
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.retain(|s| !is_part(s, ID)));
        look(&host);
        paste(&cut, 0, 700);
        is_untouched(&host, 0, "a chart that comes back");

        // From a deck of before: a drawing, as it always was.
        let host = open_deck();
        look(&host);
        paste(&[without_numbers(Shape { name: "cc_chart_1_frame".into(), at: Some([1.0; 4]), tags: crate::host::spare::tests::tags(&[(TAG_ELEMENT_ID, ID), (TAG_SHAPE_ROLE, FRAME)]), ..Default::default() })], 0, 9);
        is_untouched(&host, 0, "no numbers and no original");

        // Two frames, and neither a look before nor the package says which one came first.
        let host = with_chart("10");
        let mut pkg = host.read_slide_package(256).unwrap().unwrap();
        pkg.model.objects[0].shape_ids.clear();
        host.write_slide_package(256, &pkg).unwrap();
        paste(&[frame(0, ID)], 0, 3);
        LOOK.set(None);
        is_untouched(&host, 0, "the original is not known");

        // Another chart than the one that is there, without numbers.
        let host = with_chart("10");
        paste(&[without_numbers(frame(0, ID))], 0, 3);
        is_untouched(&host, 0, "a chart of a deck from before, beside one of the same id");
    }

    #[test]
    fn a_chart_that_was_deleted_leaves_no_numbers_to_a_pasted_one() {
        let host = with_chart("10");
        let copied = parts(0, ID);
        change(&host, ID, "99");
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.retain(|s| !is_part(s, ID)));
        look(&host);
        paste(&copied, 0, 700);
        look_on(&host);
        let [id] = &charts(0)[..] else { panic!("{:?}", charts(0)) };
        assert_eq!(number(&host, 256, id), "10");
    }

    #[test]
    fn in_a_deck_from_before_a_duplicate_takes_the_numbers_of_the_original() {
        let host = with_chart("10");
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.iter_mut().filter(|s| s.name == "cc_chart_1_frame").for_each(|s| s.tags.retain(|t| !t.0.starts_with("CC_PAYLOAD_"))));
        select(&[frame(0, ID).key]);
        look(&host);
        paste(&[frame(0, ID)], 0, 3);
        look_on(&host);
        assert_eq!((charts(0).len(), number(&host, 256, "cc_chart_2")), (2, "10".into()));
        assert!(carried(&frame(0, "cc_chart_2")).is_some() && carried(&frame(0, ID)).is_some(), "from now on both carry them");
    }

    #[test]
    fn when_the_copy_cannot_be_drawn_nothing_is_deleted() {
        let host = with_chart("10");
        LOOK.with_borrow_mut(|look| look.as_mut().unwrap().edits = 99);
        paste(&parts(0, ID), 0, 700);
        let before = drawn(0);
        REFUSED.set("AddTextbox");
        let snap = host.selection_snapshot().unwrap();
        assert!(host.adopt_copies(&snap).is_err());
        assert_eq!(drawn(0), before);
        look_on(&host);
        assert_eq!(drawn(0), before, "and it is not tried again at each look");

        // With the paste undone before, the slide is as it was.
        let host = with_chart("10");
        let before = drawn(0);
        paste(&parts(0, ID), 0, 700);
        REFUSED.set("AddTextbox");
        look_on(&host);
        assert_eq!((drawn(0), number(&host, 256, ID)), (before, "10".into()));
    }

    #[test]
    fn copy_and_cut_get_all_parts_and_delete_takes_the_numbers_too() {
        let host = with_chart("10");
        host.draw_under_new_id(256, &mut chart(SequenceChartKind::Line), &numbers("77"), &[]).unwrap();
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.push(Shape { key: 9, name: "Note".into(), ..Default::default() }));
        let key = frame(0, ID).key;
        // A deck from before gets its numbers onto the frame first.
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.iter_mut().for_each(|s| s.tags.retain(|t| s.name == "CC_SLIDE_CONTAINER" || !t.0.starts_with("CC_PAYLOAD_"))));
        let ask = |op: ShapeOp| host.handle_chart_shape_op(&op).unwrap().unwrap();
        ask(ShapeOp::SelectCharts { shape_ids: vec![key, 9], is_whole: true });
        let wanted: BTreeSet<u32> = parts(0, ID).iter().map(|s| s.key).chain([9]).collect();
        assert_eq!(deck().selected.iter().copied().collect::<BTreeSet<_>>(), wanted);
        assert!(carried(&frame(0, ID)).is_some());
        ask(ShapeOp::SelectCharts { shape_ids: vec![key], is_whole: false });
        assert_eq!(deck().selected, [key]);

        let before = drawn(0);
        ask(ShapeOp::DeleteCharts { shape_ids: vec![key] });
        assert_eq!(charts(0), ["cc_chart_2"]);
        let pkg = host.read_slide_package(256).unwrap().unwrap();
        assert_eq!(pkg.model.objects.iter().map(|o| o.element_id.as_str()).collect::<Vec<_>>(), ["cc_chart_2"]);
        assert!(pkg.datasheet.sheet_by_name(ID).is_none() && number(&host, 256, "cc_chart_2") == "77");
        undo();
        assert_eq!((drawn(0), number(&host, 256, ID)), (before.clone(), "10".into()), "one step");

        // Two charts of an old deck can share a sheet.
        let mut shared = host.read_slide_package(256).unwrap().unwrap();
        shared.model.objects[1].sheet_name = Some(ID.into());
        host.write_slide_package(256, &shared).unwrap();
        ask(ShapeOp::DeleteCharts { shape_ids: vec![key] });
        assert_eq!(number(&host, 256, "cc_chart_2"), "10");
        undo();

        // The card on top of a chart, from a copy nobody could tell from it, goes alone.
        paste(&[frame(0, ID)], 0, 3);
        ask(ShapeOp::DeleteCharts { shape_ids: vec![3] });
        assert_eq!((drawn(0), number(&host, 256, ID)), (before, "10".into()));
        ask(ShapeOp::DeleteCharts { shape_ids: vec![key, frame(0, "cc_chart_2").key] });
        assert!(charts(0).is_empty() && host.read_slide_package(256).unwrap().unwrap().model.objects.is_empty());
    }

    #[test]
    fn a_chart_is_drawn_once_more_where_it_is_dragged_with_option() {
        let host = with_chart("10");
        let before = drawn(0);
        let at = RectPt { left: 300.0, top: 90.0, width: 560.0, height: 360.0 };
        host.handle_chart_shape_op(&ShapeOp::CopyChart { element_id: ID.into(), bounds_pt: at }).unwrap();
        look_on(&host);
        assert_eq!(&drawn(0)[..before.len()], &before[..]);
        let copy = frame(0, "cc_chart_2");
        assert_eq!((copy.at.unwrap(), deck().selected), ([300.0, 90.0, 560.0, 360.0], vec![copy.key]));
        undo();
        assert_eq!(drawn(0), before, "one step");
    }
    #[test]
    fn the_sheet_of_a_chart_is_never_that_of_another_one() {
        let host = with_chart("10");
        let own = frame(0, ID);
        let title = |shape_id: u32| crate::sheet::open(&host, 256, shape_id).map(|state| serde_json::to_value(state).unwrap()["grid"]["title"].clone());
        assert_eq!(title(own.key), Some(ID.into()));
        assert_eq!(title(0), Some(ID.into()), "nobody said which one");
        let lost = Shape { key: 9, name: "Bar".into(), tags: crate::host::spare::tests::tags(&[(TAG_ELEMENT_ID, "cc_chart_7")]), ..Default::default() };
        DECK.with_borrow_mut(|deck| deck.slides[0].shapes.push(lost));
        assert_eq!((title(9), title(404)), (None, None));

        let mut pkg = host.read_slide_package(256).unwrap().unwrap();
        let sheet = |pkg: &SlideContainerPackage| crate::chart_host::sheet_in(pkg, &pkg.model.objects[0]).is_ok();
        pkg.model.objects[0].sheet_name = Some("cc_chart_7".into());
        assert!(!sheet(&pkg), "it names one that is not there");
        pkg.model.objects[0].sheet_name = None;
        pkg.datasheet = XlsxWorkbook::single_sheet(XlsxSheet::new("Sheet1"));
        assert!(sheet(&pkg), "an old deck, with one sheet and no names");
        let other = TrackedObject { element_id: "cc_chart_7".into(), ..pkg.model.objects[0].clone() };
        pkg.model.objects.push(other);
        pkg.datasheet = XlsxWorkbook::single_sheet(XlsxSheet::new("cc_chart_7"));
        assert!(!sheet(&pkg), "the only sheet is that of the other chart");
    }
}
