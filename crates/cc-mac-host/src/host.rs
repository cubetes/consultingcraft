//! `MacPowerPointHost` implementing `OfficeHost` via live in-process `IDispatch`.

use crate::arrange::{font_of, object_ids, without_links, Arrange};
use crate::links::MSO_LINE;
use crate::export::SlidePicture;
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::frameworks::PowerPointFrameworks;
use crate::ole_storage::create_ole_container_bytes;
use crate::pull::Pulled;
use crate::undo::Offer;
use crate::window::{active_document_ns_window, primary_screen_height_pt, window_backing_scale, window_frame_cocoa};
use crate::write_log_line;
use cc_datasheet::Datasheet;
use cc_office_com::{
    HostError, MiniToolbarSpec, NativeChartSpec, OfficeHost, RectPt,
    SelectionKind, SelectionSnapshot, ShapeHandle, ShapeOp, ShapeSnapshot, SlideTransform,
};
use cc_ooxml::persistence::{
    check_version, decode_payload_chunks, encode_payload_chunks, ManualOverrides, PresentationSettings,
    RectPtBaseline, ShapeBaseline, SlideContainerMeta, SlideContainerPackage, SlideModel,
    StyleContainer, TrackedObject, DEFAULT_TAG_CHUNK_SIZE, FORMAT_VERSION,
};
use cc_ooxml::reconcile::{reconcile_slide, LiveShapeState, ReconcileReport};
use cc_ooxml::{
    OoxmlError, SHAPE_SLIDE_CONTAINER, SHAPE_STYLE_CONTAINER, TAG_CONTAINER_FORMAT, TAG_ELEMENT_ID,
    TAG_PAYLOAD_PREFIX, TAG_PRES_SETTINGS, TAG_SHAPE_ID, TAG_SHAPE_ROLE,
};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const PP_SELECTION_NONE: i32 = 0;
const PP_SELECTION_SLIDES: i32 = 1;
const PP_VIEW_NOTES: i32 = 3;
const PP_VIEW_SLIDE_SORTER: i32 = 7;
const PP_SELECTION_SHAPES: i32 = 2;
pub(crate) const PP_SELECTION_TEXT: i32 = 3;

const MSO_FILL_SOLID: i32 = 1;
const MSO_LINE_SOLID: i32 = 1;
const MSO_SHAPE_RECTANGLE: i32 = 1;

static LAST_CALIBRATION_SIG: std::sync::Mutex<Option<(i32, i32, i32, i32, i32)>> =
    std::sync::Mutex::new(None);

// A child of this module, so that it reaches the private parts of the host.
#[path = "spare.rs"]
pub(crate) mod spare;

pub struct MacPowerPointHost {
    pub app: ComDispatch,
    pub frameworks: PowerPointFrameworks,
    undo_step_open: Cell<bool>,
    /// Grows with every edit of ours.
    pub(crate) edits: Cell<usize>,
    pub(crate) offer: RefCell<Option<Offer>>,
    pub(crate) asked: RefCell<Asked>,
    pub(crate) pulled: RefCell<Vec<Pulled>>,
    /// What got a tag since the second copies were last written.
    pub(crate) tagged: RefCell<Vec<ComDispatch>>,
    /// Decoded package cache keyed by `(deck_path, slide_id, raw_bytes_fingerprint)`.
    pkg_cache: RefCell<Option<(String, u32, u64, SlideContainerPackage)>>,
    /// When > 0 (during a single `poll_scene_json` tick), skips re-reading COM tags while `CHANGES` is unchanged.
    pkg_cache_pinned: Cell<u32>,
    pkg_cache_changes: Cell<u64>,
}

pub(crate) struct PackageCacheGuard<'a> {
    pinned: &'a Cell<u32>,
    changes: &'a Cell<u64>,
}

impl Drop for PackageCacheGuard<'_> {
    fn drop(&mut self) {
        let next = self.pinned.get().saturating_sub(1);
        self.pinned.set(next);
        if next == 0 {
            self.changes.set(0);
        }
    }
}

fn raw_fingerprint(raw: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    raw.len().hash(&mut hasher);
    raw.hash(&mut hasher);
    hasher.finish()
}

/// What the open question is about. It leaves the slides free, so the user can change them before the answer.
#[derive(Default)]
pub(crate) struct Asked {
    pub deck: String,
    /// The slides to send or to save.
    pub slides: Vec<u32>,
    /// The change that a click on *Add Break* makes.
    pub broken: Option<ShapeOp>,
    /// The first of them as pictures. Those that are not made yet have no `png`.
    pub pictures: Vec<SlidePicture>,
    /// Every text with numbers, and the place of its slide.
    pub texts: Vec<(usize, String)>,
    /// The slide and the name of each linked chart, in the order of the rows.
    pub charts: Vec<(u32, String)>,
    /// The one that gets its cells.
    pub chart: Option<(u32, String)>,
}

struct UndoStepGuard<'a>(&'a Cell<bool>);

impl Drop for UndoStepGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// A shape that is a part of ours, as its slide has it now.
fn live_shape(snap: &ShapeSnapshot) -> Option<LiveShapeState> {
    let (_, id) = snap.tags.iter().find(|(key, _)| key == TAG_SHAPE_ID)?;
    let RectPt { left, top, width, height } = snap.bounds_pt;
    Some(LiveShapeState {
        cc_shape_id: id.clone(),
        ppt_shape_id: snap.shape_id,
        name: snap.name.clone(),
        text: snap.text.clone(),
        fill_rgb: snap.fill_rgb,
        bounds_pt: RectPtBaseline { left, top, width, height },
    })
}

impl MacPowerPointHost {
    pub fn new(app: ComDispatch, frameworks: PowerPointFrameworks) -> Self {
        Self {
            app,
            frameworks,
            undo_step_open: Cell::new(false),
            edits: Cell::default(),
            offer: RefCell::default(),
            asked: RefCell::default(),
            pulled: RefCell::default(),
            tagged: RefCell::default(),
            pkg_cache: RefCell::default(),
            pkg_cache_pinned: Cell::new(0),
            pkg_cache_changes: Cell::new(0),
        }
    }

    pub(crate) fn clear_caches(&self) {
        self.pkg_cache.borrow_mut().take();
    }

    /// Pins `pkg_cache` for the duration of a single `poll_scene_json` tick so repeated
    /// `read_slide_package(slide_id)` calls reuse the decoded package while `CHANGES` is unchanged.
    pub(crate) fn pin_package_cache(&self) -> PackageCacheGuard<'_> {
        let prev = self.pkg_cache_pinned.get();
        self.pkg_cache_pinned.set(prev + 1);
        if prev == 0 {
            self.pkg_cache_changes.set(crate::com::CHANGES.get());
        }
        PackageCacheGuard { pinned: &self.pkg_cache_pinned, changes: &self.pkg_cache_changes }
    }

    /// Makes everything `f` changes one step to undo.
    pub fn with_undo_transaction<T>(&self, label: &str, f: impl FnOnce() -> T) -> T {
        self.edit(Some(label), f)
    }

    /// Edits that only tidy up after the last step belong to it: they cost no ⌘Z of their own.
    pub(crate) fn within_last_step<T>(&self, f: impl FnOnce() -> T) -> T {
        self.edit(None, f)
    }

    fn edit<T>(&self, own_step: Option<&str>, f: impl FnOnce() -> T) -> T {
        // PowerPoint for Mac has no Application.StartNewUndoEntry, but every macro run opens its own undo
        // step. Without one, edits join the last ribbon click and a single Cmd+Z wipes them all.
        // Edits made inside another edit belong to its undo step.
        self.count_edit();
        if self.undo_step_open.replace(true) {
            return f();
        }
        // A guard, so a panic inside an edit cannot leave every later edit without its own step.
        let _guard = UndoStepGuard(&self.undo_step_open);
        if let Some(label) = own_step {
            let macro_name = ComVariant::from_str("ConsultingCraft.ppam!CC_BeginUndoStep", self.app.ops());
            if let Err(err) = self.app.call_method("Run", &[macro_name]) {
                write_log_line(&format!("event=undo_step_err label=\"{label}\" {err}"));
            }
        }
        // Before anything changes: an edit would bury what the second copy of a slide still knows.
        if let Err(err) = self.restore_spares() {
            write_log_line(&format!("event=restore_spares_err err=\"{err}\""));
        }
        let done = f();
        if let Err(err) = self.carry_themes() {
            write_log_line(&format!("event=carry_themes_err err=\"{err}\""));
        }
        // Last, so that it holds what all of this wrote.
        self.keep_spares();
        done
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.undo_step_open.get()
    }

    pub(crate) fn active_window(&self) -> Result<ComDispatch, HostError> {
        self.app
            .get_dispatch("ActiveWindow")
            .map_err(|_| HostError::NoActiveWindow)
    }

    pub(crate) fn active_presentation(&self) -> Result<ComDispatch, HostError> {
        self.app
            .get_dispatch("ActivePresentation")
            .map_err(|_| HostError::NoActivePresentation)
    }

    /// Slide ids repeat across decks, so the slide itself tells which deck it belongs to.
    pub(crate) fn is_in_active_deck(&self, slide: &ComDispatch) -> Result<bool, HostError> {
        let own_deck = slide.get_dispatch("Parent").and_then(|p| p.get_string("FullName")).ok();
        Ok(own_deck == Some(self.active_presentation()?.get_string("FullName")?))
    }

    /// The slide to edit. Not in the slide sorter: nothing on a slide can be selected there, so an edit would stop half way.
    pub(crate) fn active_slide(&self) -> Result<ComDispatch, HostError> {
        if self.active_window()?.get_i32("ViewType").ok() == Some(PP_VIEW_SLIDE_SORTER) {
            return Err(HostError::NoActiveWindow);
        }
        self.current_slide()
    }

    /// Also the one that is selected in the slide sorter.
    pub(crate) fn current_slide(&self) -> Result<ComDispatch, HostError> {
        let view = self.active_window()?.get_dispatch("View")?;
        view.get_dispatch("Slide").map_err(|_| HostError::NoActiveWindow)
    }

    pub(crate) fn find_shape_by_id(&self, slide: &ComDispatch, target_id: u32) -> Result<ComDispatch, HostError> {
        let shapes = slide.get_dispatch("Shapes")?;
        let count = shapes.get_i32("Count")?;
        let ops = self.app.ops();
        for idx in 1..=count {
            let Ok(shape) = shapes
                .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "Shapes.Item".to_string(),
                        hresult: -2147352571,
                    })
                })
            else {
                continue;
            };
            if shape.get_u32("Id").ok() == Some(target_id) {
                return Ok(shape);
            }
        }
        Err(HostError::Internal(format!("shape id {target_id} not found")))
    }

    fn shapes_by_id(&self, slide: &ComDispatch) -> Result<HashMap<u32, ComDispatch>, HostError> {
        let shapes = slide.get_dispatch("Shapes")?;
        let mut by_id = HashMap::new();
        for shape in self.items(&shapes)? {
            if let Ok(id) = shape.get_u32("Id") {
                by_id.insert(id, shape);
            }
        }
        Ok(by_id)
    }

    fn find_in_batch(
        &self,
        slide: &ComDispatch,
        cache: &mut Option<HashMap<u32, ComDispatch>>,
        batch_len: usize,
        target_id: u32,
    ) -> Result<ComDispatch, HostError> {
        if batch_len <= 1 {
            return self.find_shape_by_id(slide, target_id);
        }
        if cache.is_none() {
            *cache = Some(self.shapes_by_id(slide)?);
        }
        cache
            .as_ref()
            .and_then(|map| map.get(&target_id).cloned())
            .ok_or_else(|| HostError::Internal(format!("shape id {target_id} not found")))
    }

    pub(crate) fn find_slide_by_id(&self, slide_id: u32) -> Result<ComDispatch, HostError> {
        if let Ok(active) = self.current_slide() {
            if slide_id == 0 || active.get_u32("SlideID").ok() == Some(slide_id) {
                return Ok(active);
            }
        }
        let pres = self.active_presentation()?;
        let slides = pres.get_dispatch("Slides")?;
        let count = slides.get_i32("Count")?;
        let ops = self.app.ops();
        for idx in 1..=count {
            let Ok(slide) = slides
                .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "Slides.Item".to_string(),
                        hresult: -2147352571,
                    })
                })
            else {
                continue;
            };
            if slide.get_u32("SlideID").ok() == Some(slide_id) {
                return Ok(slide);
            }
        }
        Err(HostError::Internal(format!("slide id {slide_id} not found")))
    }

    pub(crate) fn find_shape_by_name(&self, container: &ComDispatch, target_name: &str) -> Option<ComDispatch> {
        let shapes = container.get_dispatch("Shapes").ok()?;
        let count = shapes.get_i32("Count").ok()?;
        let ops = self.app.ops();
        for idx in 1..=count {
            let Ok(shape) = shapes
                .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "Shapes.Item".to_string(),
                        hresult: -2147352571,
                    })
                })
            else {
                continue;
            };
            if shape.get_string("Name").ok().as_deref() == Some(target_name) {
                return Some(shape);
            }
        }
        None
    }

    pub(crate) fn items(&self, collection: &ComDispatch) -> Result<Vec<ComDispatch>, HostError> {
        let item = |i| collection.call_get_with_args("Item", &[ComVariant::from_i32(i, self.app.ops())]).ok()?.into_dispatch();
        Ok((1..=collection.get_i32("Count")?).filter_map(item).collect())
    }

    /// `None` when there is no such tag.
    pub(crate) fn tag_on(&self, owner: &ComDispatch, key: &str) -> Option<String> {
        let value = owner.get_dispatch("Tags").ok()?.call_get_with_args("Item", &[ComVariant::from_str(key, self.app.ops())]).ok()?;
        value.as_string().filter(|v| !v.is_empty())
    }

    /// The settings of this deck.
    pub(crate) fn settings(&self) -> PresentationSettings {
        let json = self.read_presentation_tag(TAG_PRES_SETTINGS).ok().flatten();
        json.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    /// Whether the numbers of this deck are written `1.234,56`.
    pub(crate) fn has_decimal_comma(&self) -> bool {
        self.settings().decimal_separator == ","
    }

    /// Not in a deck of a newer version.
    pub(crate) fn may_write_settings(&self) -> Result<(), HostError> {
        let now = self.read_presentation_tag(TAG_PRES_SETTINGS)?;
        if now.is_some_and(|now| matches!(check_version(now.as_bytes()), Err(OoxmlError::Newer))) {
            let why = "The settings of this deck were made with a newer version of ConsultingCraft. Update ConsultingCraft to change them.";
            return Err(HostError::Unsupported(why.into()));
        }
        Ok(())
    }

    pub(crate) fn write_settings(&self, settings: &PresentationSettings) -> Result<(), HostError> {
        self.may_write_settings()?;
        let json = serde_json::to_string(settings).map_err(|e| HostError::Internal(e.to_string()))?;
        self.write_presentation_tag(TAG_PRES_SETTINGS, &json)
    }

    pub(crate) fn put_bounds(&self, shape: &ComDispatch, to: &RectPt) -> Result<(), HostError> {
        // Read everything first: on a picture, writing one side also changes the other.
        let sides = [("Width", to.width), ("Height", to.height), ("Left", to.left), ("Top", to.top)]
            .map(|(prop, new)| (prop, new, shape.get_f64(prop).unwrap_or(f64::NAN)));
        for (prop, new, old) in sides {
            if old.is_nan() || (old - new).abs() > 0.01 {
                shape.put_prop(prop, ComVariant::from_f32(new as f32, self.app.ops()))?;
            }
        }
        Ok(())
    }

    pub(crate) fn set_tag(&self, owner: &ComDispatch, key: &str, value: &str) -> Result<(), HostError> {
        let tags = owner.get_dispatch("Tags")?;
        let ops = self.app.ops();
        let _ = tags.call_method(
            "Add",
            &[ComVariant::from_str(key, ops), ComVariant::from_str(value, ops)],
        )?;
        self.remember_tagged(owner);
        Ok(())
    }

    pub(crate) fn delete_tag(&self, owner: &ComDispatch, key: &str) -> Result<(), HostError> {
        if self.tag_on(owner, key).is_some() {
            owner.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(key, self.app.ops())])?;
            self.remember_tagged(owner);
        }
        Ok(())
    }

    fn remember_tagged(&self, owner: &ComDispatch) {
        let mut tagged = self.tagged.borrow_mut();
        if tagged.last().is_none_or(|last| last.raw_ptr() != owner.raw_ptr()) {
            tagged.push(owner.clone());
        }
    }

    pub(crate) fn set_shape_text(&self, shape: &ComDispatch, text: &str) -> Result<(), HostError> {
        let tf = shape.get_dispatch("TextFrame")?;
        let tr = tf.get_dispatch("TextRange")?;
        tr.put_prop("Text", ComVariant::from_str(text, self.app.ops()))
    }

    /// The invisible shape of this name, made if it is not there.
    fn hidden_shape(&self, owner: &ComDispatch, shape_name: &str) -> Result<ComDispatch, HostError> {
        if let Some(existing) = self.find_shape_by_name(owner, shape_name) {
            return Ok(existing);
        }
        let ops = self.app.ops();
        let shapes = owner.get_dispatch("Shapes")?;
        let added = shapes
            .call_method(
                "AddShape",
                &[
                    ComVariant::from_i32(MSO_SHAPE_RECTANGLE, ops),
                    ComVariant::from_f32(0.0, ops),
                    ComVariant::from_f32(0.0, ops),
                    ComVariant::from_f32(1.0, ops),
                    ComVariant::from_f32(1.0, ops),
                ],
            )?
            .into_dispatch()
            .ok_or(HostError::ComFailure {
                operation: "Shapes.AddShape".to_string(),
                hresult: -2147352571,
            })?;
        added.put_prop("Name", ComVariant::from_str(shape_name, ops))?;
        if let Ok(fill) = added.get_dispatch("Fill") {
            let _ = fill.put_prop("Visible", ComVariant::from_i32(0, ops));
        }
        if let Ok(line) = added.get_dispatch("Line") {
            let _ = line.put_prop("Visible", ComVariant::from_i32(0, ops));
        }
        let _ = added.put_prop("Visible", ComVariant::from_i32(0, ops));
        Ok(added)
    }

    fn write_hidden_container_shape(
        &self,
        owner: &ComDispatch,
        shape_name: &str,
        format_tag: &str,
        blob: &[u8],
    ) -> Result<(), HostError> {
        let shape = self.hidden_shape(owner, shape_name)?;

        self.set_tag(&shape, TAG_CONTAINER_FORMAT, format_tag)?;
        self.write_payload(&shape, blob)
    }

    pub(crate) fn write_payload(&self, shape: &ComDispatch, blob: &[u8]) -> Result<(), HostError> {
        let chunks = encode_payload_chunks(blob, DEFAULT_TAG_CHUNK_SIZE);
        for (k, v) in &chunks {
            self.set_tag(shape, k, v)?;
        }
        // The end of a longer sheet from before would stay in the file.
        for old in (chunks.len() - 1..).map(|i| format!("{TAG_PAYLOAD_PREFIX}{i}")).take_while(|key| self.tag_on(shape, key).is_some()) {
            shape.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(&old, self.app.ops())])?;
        }
        Ok(())
    }

    fn read_hidden_container_shape(
        &self,
        owner: &ComDispatch,
        shape_name: &str,
    ) -> Result<Option<Vec<u8>>, HostError> {
        let Some(shape) = self.find_shape_by_name(owner, shape_name) else {
            return Ok(None);
        };
        let tags = self.read_tags_from_dispatch(&shape);
        decode_payload_chunks(&tags).map_err(|e| HostError::Internal(e.to_string()))
    }

    /// Gives the deck a style, unless it has one.
    pub fn ensure_style_container(&self) -> Result<(), HostError> {
        let pres = self.active_presentation()?;
        let master = pres.get_dispatch("SlideMaster")?;
        if self.find_shape_by_name(&master, SHAPE_STYLE_CONTAINER).is_some() {
            return Ok(());
        }
        let json = serde_json::to_vec(&StyleContainer::default())
            .map_err(|e| HostError::Internal(e.to_string()))?;
        self.write_hidden_container_shape(&master, SHAPE_STYLE_CONTAINER, "cc_style_json_v1", &json)
    }

    pub fn read_slide_package(&self, slide_id: u32) -> Result<Option<SlideContainerPackage>, HostError> {
        let deck = self.deck_path().unwrap_or_default();
        let pinned_ok = self.pkg_cache_pinned.get() > 0 && self.pkg_cache_changes.get() == crate::com::CHANGES.get();
        if pinned_ok {
            if let Some((cached_deck, cached_id, _, pkg)) = self.pkg_cache.borrow().as_ref() {
                if *cached_deck == deck && *cached_id == slide_id {
                    return Ok(Some(pkg.clone()));
                }
            }
        }
        let Some(raw) = self.read_slide_container(slide_id)? else {
            return Ok(None);
        };
        let fp = raw_fingerprint(&raw);
        if let Some((cached_deck, cached_id, cached_fp, pkg)) = self.pkg_cache.borrow().as_ref() {
            if *cached_deck == deck && *cached_id == slide_id && *cached_fp == fp {
                if self.pkg_cache_pinned.get() > 0 {
                    self.pkg_cache_changes.set(crate::com::CHANGES.get());
                }
                return Ok(Some(pkg.clone()));
            }
        }
        let pkg = SlideContainerPackage::decode_auto(&raw).map_err(|e| match e {
            newer @ OoxmlError::Newer => HostError::Unsupported(newer.to_string()),
            _ => HostError::Unsupported("The data behind this chart is damaged. The chart stays as it is. To change its numbers, insert a new chart on another slide.".into()),
        })?;
        *self.pkg_cache.borrow_mut() = Some((deck, slide_id, fp, pkg.clone()));
        if self.pkg_cache_pinned.get() > 0 {
            self.pkg_cache_changes.set(crate::com::CHANGES.get());
        }
        Ok(Some(pkg))
    }

    pub fn write_slide_package(
        &self,
        slide_id: u32,
        pkg: &SlideContainerPackage,
    ) -> Result<(), HostError> {
        self.clear_caches();
        let blob = create_ole_container_bytes(&self.frameworks, pkg)
            .map_err(|e| HostError::Internal(e))?;
        self.write_slide_container(slide_id, &blob)?;
        self.clear_caches();
        // The numbers are saved by now, and only a later copy of the chart would miss them.
        if let Err(err) = self.keep_frames(slide_id, pkg) {
            write_log_line(&format!("event=keep_frames_err slide_id={slide_id} err=\"{err}\""));
        }
        // The datasheet saves without an edit step of its own.
        if !self.undo_step_open.get() {
            self.keep_spares();
        }
        Ok(())
    }

    pub fn collect_live_cc_shapes(&self, slide: &ComDispatch) -> Vec<LiveShapeState> {
        let mut out = Vec::new();
        let Ok(shapes) = slide.get_dispatch("Shapes") else {
            return out;
        };
        let Ok(count) = shapes.get_i32("Count") else {
            return out;
        };
        let ops = self.app.ops();
        for idx in 1..=count {
            let Ok(shape) = shapes
                .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                .and_then(|v| {
                    v.into_dispatch().ok_or(HostError::ComFailure {
                        operation: "Shapes.Item".to_string(),
                        hresult: -2147352571,
                    })
                })
            else {
                continue;
            };
            let Some(snap) = self.read_shape_snapshot(&shape) else {
                continue;
            };
            out.extend(live_shape(&snap));
        }
        out
    }

    pub fn reconcile_slide_package(
        &self,
        slide_id: u32,
        model: &SlideModel,
    ) -> Result<ReconcileReport, HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        let live = self.collect_live_cc_shapes(&slide);
        Ok(reconcile_slide(model, &live))
    }

    /// With what the slide keeps, so that nobody has to read it twice. `seen` are its shapes, when nothing has changed
    /// since they were read: a map has hundreds, and PowerPoint waits while we read them.
    pub fn reconcile_active_slide(&self, seen: Option<&[ShapeSnapshot]>) -> Option<(ReconcileReport, SlideContainerPackage)> {
        let slide = self.active_slide().ok()?;
        let slide_id = slide.get_u32("SlideID").ok()?;
        let pkg = self.read_slide_package(slide_id).ok()??;
        let live = seen.map_or_else(|| self.collect_live_cc_shapes(&slide), |shapes| shapes.iter().filter_map(live_shape).collect());
        Some((reconcile_slide(&pkg.model, &live), pkg))
    }

    /// Inserts a ConsultingCraft test data container card + linked summary label + 4-part persistence.
    pub fn insert_test_container_object(&self) -> Result<(u32, u32), HostError> {
        let slide = self.active_slide()?;
        let slide_id = slide.get_u32("SlideID").unwrap_or(0);
        let shapes = slide.get_dispatch("Shapes")?;
        let ops = self.app.ops();

        // Starter 4x3 datasheet
        let mut ds = Datasheet::new("Revenue", 6, 4);
        ds.set_cell(0, 0, "Segment");
        ds.set_cell(0, 1, "Q1");
        ds.set_cell(0, 2, "Q2");
        ds.set_cell(0, 3, "Q3");
        ds.set_cell(1, 0, "EMEA");
        ds.set_cell(1, 1, "33.33");
        ds.set_cell(1, 2, "40");
        ds.set_cell(1, 3, "45");
        ds.set_cell(2, 0, "AMER");
        ds.set_cell(2, 1, "33.33");
        ds.set_cell(2, 2, "38");
        ds.set_cell(2, 3, "42");
        ds.set_cell(3, 0, "APAC");
        ds.set_cell(3, 1, "33.34");
        ds.set_cell(3, 2, "22");
        ds.set_cell(3, 3, "29");
        ds.set_cell(4, 0, "Total");
        ds.set_cell(4, 1, "=SUM(B2:B4)");
        ds.set_cell(4, 2, "=SUM(C2:C4)");
        ds.set_cell(4, 3, "=SUM(D2:D4)");
        ds.set_cell(5, 0, "TCROUND Q1");
        ds.set_cell(5, 1, "=TCROUND(B2:B4, 0)");

        let total_q1 = ds.get_eval(4, 1).display_string(None);
        let tcround_q1 = ds.get_eval(5, 1).display_string(None);
        let card_text = "ConsultingCraft Data Container\nDouble-click to open Formula Datasheet";
        let label_text = format!("Total Q1: {total_q1} | TCROUND: {tcround_q1}");

        // Remove any prior demo card/label on this slide with same CC names? Keep clean by reusing only if empty.
        let card = shapes
            .call_method(
                "AddShape",
                &[
                    ComVariant::from_i32(MSO_SHAPE_RECTANGLE, ops),
                    ComVariant::from_f32(120.0, ops),
                    ComVariant::from_f32(120.0, ops),
                    ComVariant::from_f32(340.0, ops),
                    ComVariant::from_f32(180.0, ops),
                ],
            )?
            .into_dispatch()
            .ok_or(HostError::ComFailure {
                operation: "Shapes.AddShape(card)".to_string(),
                hresult: -2147352571,
            })?;
        let card_id = card.get_u32("Id").unwrap_or(0);
        card.put_prop("Name", ComVariant::from_str("CC_Container_Card", ops))?;
        if let Ok(fill) = card.get_dispatch("Fill") {
            let _ = fill.call_method("Solid", &[]);
            if let Ok(fc) = fill.get_dispatch("ForeColor") {
                let _ = fc.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(0xF1F5F9), ops));
            }
        }
        if let Ok(line) = card.get_dispatch("Line") {
            let _ = line.put_prop("Visible", ComVariant::from_i32(-1, ops));
            let _ = line.put_prop("Weight", ComVariant::from_f32(2.0, ops));
            if let Ok(fc) = line.get_dispatch("ForeColor") {
                let _ = fc.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(0x1B365D), ops));
            }
        }
        self.set_shape_text(&card, card_text)?;
        if let Ok(tr) = card.get_dispatch("TextFrame").and_then(|tf| tf.get_dispatch("TextRange")) {
            if let Ok(font) = tr.get_dispatch("Font") {
                let _ = font.put_prop("Size", ComVariant::from_f32(14.0, ops));
                if let Ok(c) = font.get_dispatch("Color") {
                    let _ = c.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(0x1B365D), ops));
                }
            }
        }
        self.set_tag(&card, TAG_SHAPE_ID, "cc_card_1")?;
        self.set_tag(&card, TAG_ELEMENT_ID, "el_demo_1")?;
        self.set_tag(&card, TAG_SHAPE_ROLE, "container_card")?;

        let label = shapes
            .call_method(
                "AddShape",
                &[
                    ComVariant::from_i32(MSO_SHAPE_RECTANGLE, ops),
                    ComVariant::from_f32(120.0, ops),
                    ComVariant::from_f32(314.0, ops),
                    ComVariant::from_f32(340.0, ops),
                    ComVariant::from_f32(46.0, ops),
                ],
            )?
            .into_dispatch()
            .ok_or(HostError::ComFailure {
                operation: "Shapes.AddShape(label)".to_string(),
                hresult: -2147352571,
            })?;
        label.put_prop("Name", ComVariant::from_str("CC_Summary_Label", ops))?;
        if let Ok(fill) = label.get_dispatch("Fill") {
            let _ = fill.call_method("Solid", &[]);
            if let Ok(fc) = fill.get_dispatch("ForeColor") {
                let _ = fc.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(0x1B365D), ops));
            }
        }
        if let Ok(line) = label.get_dispatch("Line") {
            let _ = line.put_prop("Visible", ComVariant::from_i32(0, ops));
        }
        self.set_shape_text(&label, &label_text)?;
        if let Ok(tr) = label.get_dispatch("TextFrame").and_then(|tf| tf.get_dispatch("TextRange")) {
            if let Ok(font) = tr.get_dispatch("Font") {
                let _ = font.put_prop("Size", ComVariant::from_f32(13.0, ops));
                if let Ok(c) = font.get_dispatch("Color") {
                    let _ = c.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(0xFFFFFF), ops));
                }
            }
        }
        self.set_tag(&label, TAG_SHAPE_ID, "cc_label_1")?;
        self.set_tag(&label, TAG_ELEMENT_ID, "el_demo_1")?;
        self.set_tag(&label, TAG_SHAPE_ROLE, "summary_label")?;

        // Part 1: Presentation settings tag.
        let _ = self.write_settings(&self.settings());

        // Part 2: Slide Master style container.
        let _ = self.ensure_style_container();

        // Part 3: Slide-traveling container with baseline of both linked shapes.
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let pkg = SlideContainerPackage {
            model: SlideModel {
                format_version: FORMAT_VERSION,
                container_id: "el_demo_1".into(),
                objects: vec![TrackedObject {
                    element_id: "el_demo_1".into(),
                    kind: "data_container".into(),
                    title: "Revenue Datasheet".into(),
                    sheet_name: None,
                    chart_config: None,
                    shape_ids: Vec::new(),
                    linked_shapes: vec![
                        ShapeBaseline {
                            cc_shape_id: "cc_card_1".into(),
                            role: "container_card".into(),
                            text: Some(card_text.into()),
                            fill_rgb: Some(0xF1F5F9),
                            bounds_pt: RectPtBaseline {
                                left: 120.0,
                                top: 120.0,
                                width: 340.0,
                                height: 180.0,
                            },
                            manual_overrides: ManualOverrides::default(),
                        },
                        ShapeBaseline {
                            cc_shape_id: "cc_label_1".into(),
                            role: "summary_label".into(),
                            text: Some(label_text),
                            fill_rgb: Some(0x1B365D),
                            bounds_pt: RectPtBaseline {
                                left: 120.0,
                                top: 314.0,
                                width: 340.0,
                                height: 46.0,
                            },
                            manual_overrides: ManualOverrides::default(),
                        },
                    ],
                }],
            },
            datasheet: ds.to_xlsx(),
            meta: SlideContainerMeta {
                updated_at_ms: now_ms,
                ..SlideContainerMeta::default()
            },
        };
        self.write_slide_package(slide_id, &pkg)?;

        // Select the container card so the overlay and MiniToolbar lock onto it immediately.
        let _ = card.call_method("Select", &[]);
        write_log_line(&format!(
            "event=container_inserted slide_id={slide_id} card_shape_id={card_id}"
        ));
        Ok((slide_id, card_id))
    }

    pub fn update_summary_label_if_unmodified(
        &self,
        slide_id: u32,
        pkg: &mut SlideContainerPackage,
        ds: &mut Datasheet,
    ) -> Result<bool, HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        let report = self.reconcile_slide_package(slide_id, &pkg.model)?;
        // Build concise live summary from the first formula or B2:B4 sum if present.
        let mut summary_parts = Vec::new();
        for (&(r, c), eval) in &ds.evaluated {
            if let Some(inp) = ds.cells.get(&(r, c)) {
                if inp.raw.trim_start().starts_with('=') {
                    let label = if c > 0 && !ds.get_raw(r, 0).is_empty() && c != 0 {
                        ds.get_label(r, 0).to_string()
                    } else {
                        cc_ooxml::xlsx::col_row_to_a1(r, c)
                    };
                    summary_parts.push(format!("{label}: {}", eval.display_string(None)));
                    if summary_parts.len() >= 3 {
                        break;
                    }
                }
            }
        }
        let next_text = if summary_parts.is_empty() {
            format!("Rows: {} | Cols: {}", ds.rows, ds.cols)
        } else {
            summary_parts.join(" | ")
        };

        let mut updated = false;
        let label_overridden = pkg
            .model
            .objects
            .iter()
            .flat_map(|o| o.linked_shapes.iter())
            .find(|s| s.role == "summary_label")
            .is_some_and(|s| s.manual_overrides.text_overridden)
            || report.edits.iter().any(|e| {
                e.role == "summary_label"
                    && matches!(e.kind, cc_ooxml::reconcile::ExternalEditKind::TextChanged { .. })
            });

        if !label_overridden {
            let live = self.collect_live_cc_shapes(&slide);
            if let Some(obj) = pkg.model.objects.first_mut() {
                if let Some(base) = obj.linked_shapes.iter_mut().find(|s| s.role == "summary_label") {
                    if let Some(ls) = live.iter().find(|l| l.cc_shape_id == base.cc_shape_id) {
                        let shape = self.find_shape_by_id(&slide, ls.ppt_shape_id)?;
                        self.set_shape_text(&shape, &next_text)?;
                        base.text = Some(next_text);
                        updated = true;
                    }
                }
            }
        }
        Ok(updated)
    }

    /// Closes the text on the slide that has the cursor, and tells whether there was one. PowerPoint keeps the steps of a
    /// typing open until then, and they would lie on top of ours: the first two ⌘Z after a new table changed nothing. It
    /// writes the last of them only after our call, see `waiting::put_off`.
    pub(crate) fn leave_text(&self) -> bool {
        let left = || {
            let selection = self.active_window()?.get_dispatch("Selection")?;
            let is_open = self.is_slide_active() && selection.get_i32("Type")? == PP_SELECTION_TEXT;
            if is_open {
                selection.get_dispatch("ShapeRange")?.call_method("Select", &[])?;
            }
            Ok::<_, HostError>(is_open)
        };
        left().unwrap_or_else(|err| {
            write_log_line(&format!("event=leave_text_err err=\"{err}\""));
            false
        })
    }

    /// The part of the window that has the focus.
    fn active_pane(&self) -> Option<i32> {
        self.active_window().and_then(|win| win.get_dispatch("ActivePane")?.get_i32("ViewType")).ok()
    }

    /// False while the notes, the outline, the slide sorter or the slide list (also that of the masters) have the focus.
    pub(crate) fn is_slide_active(&self) -> bool {
        !matches!(self.active_pane(), Some(PP_VIEW_NOTES | 6 | PP_VIEW_SLIDE_SORTER | 11 | 12))
    }

    pub(crate) fn is_in_notes(&self) -> bool {
        self.active_pane() == Some(PP_VIEW_NOTES)
    }

    pub fn active_slide_id(&self) -> Option<u32> {
        self.current_slide().ok()?.get_u32("SlideID").ok()
    }

    pub(crate) fn read_tags_from_dispatch(&self, owner: &ComDispatch) -> Vec<(String, String)> {
        self.read_tags(owner, true)
    }

    /// Without `with_payload` the numbers that a frame carries are left out: they are long, and a look at the slide has
    /// no use for them.
    pub(crate) fn read_tags(&self, owner: &ComDispatch, with_payload: bool) -> Vec<(String, String)> {
        let Ok(tags) = owner.get_dispatch("Tags") else {
            return Vec::new();
        };
        let Ok(count) = tags.get_i32("Count") else {
            return Vec::new();
        };
        let ops = self.app.ops();
        let mut out = Vec::new();
        for idx in 1..=count {
            let k = tags
                .call_get_with_args("Name", &[ComVariant::from_i32(idx, ops)])
                .ok()
                .and_then(|v| v.as_string());
            if !with_payload && k.as_ref().is_some_and(|k| k.starts_with(TAG_PAYLOAD_PREFIX)) {
                continue;
            }
            let v = tags
                .call_get_with_args("Value", &[ComVariant::from_i32(idx, ops)])
                .ok()
                .and_then(|v| v.as_string());
            if let (Some(k), Some(v)) = (k, v) {
                out.push((k, v));
            }
        }
        out
    }

    fn read_shape_snapshot(&self, shape: &ComDispatch) -> Option<ShapeSnapshot> {
        if shape.get_i32("Visible").ok() == Some(0) {
            return None;
        }
        let shape_id = shape.get_u32("Id").ok()?;
        let name = shape.get_string("Name").unwrap_or_default();
        let left = shape.get_f64("Left").ok()?;
        let top = shape.get_f64("Top").ok()?;
        let width = shape.get_f64("Width").ok()?;
        let height = shape.get_f64("Height").ok()?;
        // A flat line has one zero side and is still a real shape.
        if width <= 0.0 && height <= 0.0 {
            return None;
        }
        let z_order = shape.get_i32("ZOrderPosition").unwrap_or(0);

        let fill_rgb = shape.get_dispatch("Fill").ok().and_then(|fill| {
            let vis = fill.get_i32("Visible").unwrap_or(0);
            if vis == 0 {
                return None;
            }
            let fore = fill.get_dispatch("ForeColor").ok()?;
            let ole = fore.get_u32("RGB").ok()?;
            Some(ole_color_to_rgb(ole))
        });

        let (line_rgb, line_weight_pt, line_dash_style) =
            shape.get_dispatch("Line").ok().map_or((None, None, None), |line| {
                let vis = line.get_i32("Visible").unwrap_or(0);
                if vis == 0 {
                    return (None, Some(0.0), None);
                }
                let rgb = line
                    .get_dispatch("ForeColor")
                    .ok()
                    .and_then(|fc| fc.get_u32("RGB").ok())
                    .map(ole_color_to_rgb);
                let weight = line.get_f64("Weight").ok();
                let dash = line.get_i32("DashStyle").ok();
                (rgb, weight, dash)
            });

        let (has_text, text, font_name, font_size_pt) =
            shape.get_dispatch("TextFrame").ok().map_or((false, None, None, None), |tf| {
                let has_tf = shape.get_i32("HasTextFrame").unwrap_or(0) != 0;
                if !has_tf {
                    return (false, None, None, None);
                }
                let has_txt = tf.get_i32("HasText").unwrap_or(0) != 0;
                let tr = tf.get_dispatch("TextRange").ok();
                let txt = if has_txt {
                    tr.as_ref().and_then(|r| r.get_string("Text").ok())
                } else {
                    None
                };
                let font = tr.as_ref().and_then(|r| r.get_dispatch("Font").ok());
                let fname = font.as_ref().and_then(|f| f.get_string("Name").ok());
                let fsize = font.as_ref().and_then(|f| f.get_f64("Size").ok());
                (has_txt, txt, fname, fsize)
            });

        let tags = self.read_tags(shape, false);

        Some(ShapeSnapshot {
            shape_id,
            name,
            bounds_pt: RectPt {
                left,
                top,
                width,
                height,
            },
            z_order,
            fill_rgb,
            line_rgb,
            line_weight_pt,
            line_dash_style,
            font_name,
            font_size_pt,
            has_text,
            text,
            tags,
        })
    }

    pub fn build_mini_toolbar_spec(&self, snap: &SelectionSnapshot) -> Option<MiniToolbarSpec> {
        if snap.selected_shape_ids.is_empty() {
            return None;
        }
        let first = snap
            .shapes
            .iter()
            .find(|s| snap.selected_shape_ids.contains(&s.shape_id))?;
        let (font_name, font_size_pt) = font_of(snap);
        // Asked only when nothing selected shows a fill, because the canvas is redrawn all the time.
        let is_line = |id: u32| {
            let shape = self.active_slide().and_then(|slide| self.find_shape_by_id(&slide, id));
            shape.is_ok_and(|s| s.get_i32("Connector").is_ok_and(|v| v != 0) || s.get_i32("Type").is_ok_and(|v| v == MSO_LINE))
        };
        let mut selected = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id));
        Some(MiniToolbarSpec {
            shape_ids: object_ids(snap),
            can_fill: selected.clone().any(|s| s.fill_rgb.is_some()) || selected.any(|s| !is_line(s.shape_id)),
            fill_rgb: first.fill_rgb,
            line_rgb: first.line_rgb,
            line_weight_pt: first.line_weight_pt,
            line_dash_style: first.line_dash_style,
            font_name,
            font_size_pt,
        })
    }

    pub fn active_window_frame_screen_px(&self) -> Option<cc_office_com::RectPx> {
        let ns_win = active_document_ns_window();
        let dpi = window_backing_scale(ns_win);
        let frame = window_frame_cocoa(ns_win)?;
        let screen_h_pt = primary_screen_height_pt();
        let top_logical = screen_h_pt - (frame.origin.y + frame.size.height);
        Some(cc_office_com::RectPx {
            x: frame.origin.x * dpi,
            y: top_logical * dpi,
            width: frame.size.width * dpi,
            height: frame.size.height * dpi,
        })
    }

    pub fn selected_shape_ids(&self) -> Vec<u32> {
        self.selection_snapshot()
            .map(|s| s.selected_shape_ids)
            .unwrap_or_default()
    }
}

impl OfficeHost for MacPowerPointHost {
    fn active_presentation_id(&self) -> Result<String, HostError> {
        let pres = self.active_presentation()?;
        if let Ok(full) = pres.get_string("FullName") {
            if !full.is_empty() {
                return Ok(full);
            }
        }
        pres.get_string("Name")
    }

    fn active_slide_transform(&self) -> Result<SlideTransform, HostError> {
        let win = self.active_window()?;
        let pres = self.active_presentation()?;
        let view = win.get_dispatch("View")?;
        let slide = view.get_dispatch("Slide")?;
        let slide_id = slide.get_u32("SlideID").unwrap_or(0);
        let zoom_percent = view.get_f64("Zoom").unwrap_or(100.0);

        let page_setup = pres.get_dispatch("PageSetup")?;
        let slide_w = page_setup.get_f64("SlideWidth").unwrap_or(960.0);
        let slide_h = page_setup.get_f64("SlideHeight").unwrap_or(540.0);

        // Always query live PointsToScreenPixelsX/Y (zero-IPC in-process COM), never a cached value.
        // It ignores how far the view is scrolled; the overlay adds that.
        let ns_win = active_document_ns_window();
        let dpi_scale = window_backing_scale(ns_win);
        let win_frame = window_frame_cocoa(ns_win);
        let ops = self.app.ops();

        let p0_x = win
            .call_method("PointsToScreenPixelsX", &[ComVariant::from_f32(0.0, ops)])
            .ok()
            .and_then(|v| v.as_f64());
        let p0_y = win
            .call_method("PointsToScreenPixelsY", &[ComVariant::from_f32(0.0, ops)])
            .ok()
            .and_then(|v| v.as_f64());
        let p1_x = win
            .call_method("PointsToScreenPixelsX", &[ComVariant::from_f32(slide_w as f32, ops)])
            .ok()
            .and_then(|v| v.as_f64());
        let p1_y = win
            .call_method("PointsToScreenPixelsY", &[ComVariant::from_f32(slide_h as f32, ops)])
            .ok()
            .and_then(|v| v.as_f64());

        let transform = if let (Some(rx0), Some(ry0), Some(rx1), Some(ry1)) = (p0_x, p0_y, p1_x, p1_y)
        {
            // Determine whether PowerPoint Mac returns logical screen points (1x) or backing pixels (dpi_scale).
            // Compare raw horizontal span against expected logical span `(zoom/100) * slide_w * (96/72 or 72/72)`
            // and against window frame width.
            // Compare raw scale against expected logical scale (1.0 * zoom/100) rather than
            // window width so zoomed-in slides (140%+) never flip raw_is_backing_px erroneously.
            let expected_logical_span = slide_w * (zoom_percent / 100.0).max(0.1);
            let raw_span_x = (rx1 - rx0).abs();
            let raw_is_backing_px = dpi_scale > 1.01
                && (raw_span_x / expected_logical_span) > (dpi_scale * 0.75);
            let mult = if raw_is_backing_px { 1.0 } else { dpi_scale };
            let norm_p0 = (rx0 * mult, ry0 * mult);
            let norm_p1 = (rx1 * mult, ry1 * mult);

            let t = SlideTransform::from_two_anchor_points(
                norm_p0,
                norm_p1,
                (slide_w, slide_h),
                dpi_scale,
                slide_id,
            )
            .ok_or_else(|| HostError::ComFailure {
                operation: "SlideTransform::from_two_anchor_points".to_string(),
                hresult: -2147467259,
            })?;

            let sig = (
                rx0.round() as i32,
                ry0.round() as i32,
                rx1.round() as i32,
                ry1.round() as i32,
                zoom_percent.round() as i32,
            );
            let should_log = LAST_CALIBRATION_SIG
                .lock()
                .ok()
                .map(|mut prev| {
                    if *prev != Some(sig) {
                        *prev = Some(sig);
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if should_log {
                write_log_line(&format!(
                    "event=slide_transform_calibrated raw_p0=({rx0:.2},{ry0:.2}) raw_p1=({rx1:.2},{ry1:.2}) zoom={zoom_percent:.1} dpi_scale={dpi_scale:.2} raw_is_backing_px={raw_is_backing_px} win_frame={win_frame:?} norm_origin=({:.2},{:.2}) scale_px_per_pt={:.5} slide_pt=({slide_w:.1},{slide_h:.1})",
                    t.slide_origin_screen_px.0,
                    t.slide_origin_screen_px.1,
                    t.scale_px_per_pt
                ));
            }
            t
        } else {
            // Public geometry fallback when PointsToScreenPixels is unavailable.
            let (origin_x_px, origin_y_px) = if let Some(frame) = win_frame {
                let screen_h = primary_screen_height_pt();
                let top_logical = screen_h - (frame.origin.y + frame.size.height);
                (
                    (frame.origin.x + 220.0) * dpi_scale,
                    (top_logical + 190.0) * dpi_scale,
                )
            } else {
                (220.0 * dpi_scale, 190.0 * dpi_scale)
            };
            SlideTransform::from_zoom_and_dpi(
                (origin_x_px, origin_y_px),
                zoom_percent,
                dpi_scale,
                (slide_w, slide_h),
                slide_id,
            )
        };

        Ok(transform)
    }

    fn selection_snapshot(&self) -> Result<SelectionSnapshot, HostError> {
        let win = self.active_window()?;
        let view = win.get_dispatch("View")?;
        let zoom_percent = view.get_f64("Zoom").unwrap_or(100.0);
        let slide = view.get_dispatch("Slide").map_err(|_| HostError::NoActiveWindow)?;
        let active_slide_id = slide.get_u32("SlideID").unwrap_or(0);
        let active_slide_index = slide.get_u32("SlideIndex").unwrap_or(1);

        let sel = win.get_dispatch("Selection")?;
        let sel_type = sel.get_i32("Type").unwrap_or(PP_SELECTION_NONE);
        let selection_kind = match sel_type {
            PP_SELECTION_SLIDES => SelectionKind::Slides,
            PP_SELECTION_SHAPES => SelectionKind::Shapes,
            PP_SELECTION_TEXT => SelectionKind::Text,
            _ => SelectionKind::None,
        };

        let mut selected_shape_ids = Vec::new();
        let ops = self.app.ops();
        if matches!(selection_kind, SelectionKind::Shapes | SelectionKind::Text) {
            if let Ok(sr) = sel.get_dispatch("ShapeRange") {
                if let Ok(count) = sr.get_i32("Count") {
                    for idx in 1..=count {
                        if let Ok(shape) = sr
                            .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                            .and_then(|v| {
                                v.into_dispatch().ok_or(HostError::ComFailure {
                                    operation: "ShapeRange.Item".to_string(),
                                    hresult: -2147352571,
                                })
                            })
                        {
                            if let Ok(id) = shape.get_u32("Id") {
                                selected_shape_ids.push(id);
                            }
                        }
                    }
                }
            }
        }

        let mut shapes = Vec::new();
        if let Ok(slide_shapes) = slide.get_dispatch("Shapes") {
            if let Ok(count) = slide_shapes.get_i32("Count") {
                for idx in 1..=count {
                    if let Ok(shape) = slide_shapes
                        .call_get_with_args("Item", &[ComVariant::from_i32(idx, ops)])
                        .and_then(|v| {
                            v.into_dispatch().ok_or(HostError::ComFailure {
                                operation: "Shapes.Item".to_string(),
                                hresult: -2147352571,
                            })
                        })
                    {
                        if let Some(snap) = self.read_shape_snapshot(&shape) {
                            shapes.push(snap);
                        }
                    }
                }
            }
        }

        crate::smart::name_copies(active_slide_id, &mut shapes);
        Ok(SelectionSnapshot {
            active_slide_id,
            active_slide_index,
            zoom_percent,
            selection_kind,
            selected_shape_ids,
            shapes,
        })
    }

    fn read_slide_container(&self, slide_id: u32) -> Result<Option<Vec<u8>>, HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        self.read_hidden_container_shape(&slide, SHAPE_SLIDE_CONTAINER)
    }

    fn write_slide_container(&self, slide_id: u32, blob: &[u8]) -> Result<(), HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        self.write_hidden_container_shape(&slide, SHAPE_SLIDE_CONTAINER, "cc_cfb_v3", blob)
    }

    fn read_presentation_tag(&self, key: &str) -> Result<Option<String>, HostError> {
        let pres = self.active_presentation()?;
        let tags = pres.get_dispatch("Tags")?;
        let val = tags
            .call_get_with_args("Item", &[ComVariant::from_str(key, self.app.ops())])?
            .as_string()
            .unwrap_or_default();
        if val.is_empty() { Ok(None) } else { Ok(Some(val)) }
    }

    fn write_presentation_tag(&self, key: &str, val: &str) -> Result<(), HostError> {
        let pres = self.active_presentation()?;
        let tags = pres.get_dispatch("Tags")?;
        let ops = self.app.ops();
        let _ = tags.call_method(
            "Add",
            &[ComVariant::from_str(key, ops), ComVariant::from_str(val, ops)],
        )?;
        Ok(())
    }

    fn apply_shape_batch(&self, ops_batch: &[ShapeOp]) -> Result<Vec<ShapeHandle>, HostError> {
        let slide = self.active_slide()?;
        let vops = self.app.ops();

        let run = || -> Result<Vec<ShapeHandle>, HostError> {
            let mut touched = Vec::new();
            let mut shape_cache: Option<HashMap<u32, ComDispatch>> = None;
            for op in ops_batch {
                match op {
                    ShapeOp::SetFillRgb { shape_ids, rgb } => {
                        let ole = rgb_to_ole_color(*rgb);
                        for &sid in shape_ids {
                            let shape = self.find_in_batch(&slide, &mut shape_cache, shape_ids.len(), sid)?;
                            let name = shape.get_string("Name").unwrap_or_default();
                            if self.recolor_indicator(&shape, *rgb)? {
                                touched.push(ShapeHandle { shape_id: sid, name });
                                continue;
                            }
                            for part in self.parts_to_paint(&shape)? {
                                let fill = part.get_dispatch("Fill")?;
                                // Single COM property write for solid shapes so Cmd+Z reverts in exactly 1 undo step.
                                let vis = fill.get_i32("Visible").unwrap_or(0);
                                let ftype = fill.get_i32("Type").unwrap_or(0);
                                if vis == 0 || ftype != MSO_FILL_SOLID {
                                    let _ = fill.call_method("Solid", &[]);
                                }
                                let fore = fill.get_dispatch("ForeColor")?;
                                fore.put_prop("RGB", ComVariant::from_u32(ole, vops))?;
                                self.forget_tint(&part)?;
                            }
                            touched.push(ShapeHandle { shape_id: sid, name });
                        }
                    }
                    ShapeOp::SetTint { shape_ids, slot, pct } => touched.extend(self.set_tint(&slide, shape_ids, *slot, *pct)?),
                    ShapeOp::SetLineStyle {
                        shape_ids,
                        rgb,
                        weight_pt,
                        dash_style,
                    } => {
                        for &sid in shape_ids {
                            let shape = self.find_in_batch(&slide, &mut shape_cache, shape_ids.len(), sid)?;
                            let name = shape.get_string("Name").unwrap_or_default();
                            let line = shape.get_dispatch("Line")?;
                            if let Some(w) = weight_pt {
                                if *w <= 0.0 {
                                    line.put_prop("Visible", ComVariant::from_i32(0, vops))?;
                                    touched.push(ShapeHandle { shape_id: sid, name });
                                    continue;
                                }
                                line.put_prop("Visible", ComVariant::from_i32(-1, vops))?;
                                line.put_prop("Weight", ComVariant::from_f32(*w as f32, vops))?;
                            } else {
                                line.put_prop("Visible", ComVariant::from_i32(-1, vops))?;
                            }
                            if let Some(c) = rgb {
                                let fore = line.get_dispatch("ForeColor")?;
                                fore.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(*c), vops))?;
                            }
                            if let Some(ds) = dash_style {
                                line.put_prop(
                                    "DashStyle",
                                    ComVariant::from_i32((*ds).max(MSO_LINE_SOLID), vops),
                                )?;
                            }
                            touched.push(ShapeHandle { shape_id: sid, name });
                        }
                    }
                    ShapeOp::SetFont {
                        shape_ids,
                        font_name,
                        font_size_pt,
                    } => {
                        for &sid in shape_ids {
                            let shape = self.find_in_batch(&slide, &mut shape_cache, shape_ids.len(), sid)?;
                            // A picture among the texts has no font.
                            if shape.get_i32("HasTextFrame").is_ok_and(|v| v == 0) {
                                continue;
                            }
                            let name = shape.get_string("Name").unwrap_or_default();
                            let tf = shape.get_dispatch("TextFrame")?;
                            let tr = tf.get_dispatch("TextRange")?;
                            let font = tr.get_dispatch("Font")?;
                            if let Some(ref fname) = font_name {
                                font.put_prop("Name", ComVariant::from_str(fname, vops))?;
                            }
                            if let Some(sz) = font_size_pt {
                                font.put_prop("Size", ComVariant::from_f32(*sz as f32, vops))?;
                            }
                            touched.push(ShapeHandle { shape_id: sid, name });
                        }
                    }
                    ShapeOp::SetBoundsPt { shape_id, bounds_pt } => {
                        let shape = self.find_shape_by_id(&slide, *shape_id)?;
                        let name = shape.get_string("Name").unwrap_or_default();
                        self.put_bounds(&shape, bounds_pt)?;
                        touched.push(ShapeHandle {
                            shape_id: *shape_id,
                            name,
                        });
                    }
                    ShapeOp::NudgePt {
                        shape_ids,
                        dx_pt,
                        dy_pt,
                    } => {
                        // Connectors follow their boxes; moving them too would tear them off.
                        let targets = without_links(&self.selection_snapshot()?.shapes, shape_ids);
                        for sid in targets.iter().copied() {
                            let shape = self.find_in_batch(&slide, &mut shape_cache, targets.len(), sid)?;
                            let name = shape.get_string("Name").unwrap_or_default();
                            if dx_pt.abs() > f64::EPSILON {
                                let _ = shape.call_method(
                                    "IncrementLeft",
                                    &[ComVariant::from_f32(*dx_pt as f32, vops)],
                                )?;
                            }
                            if dy_pt.abs() > f64::EPSILON {
                                let _ = shape.call_method(
                                    "IncrementTop",
                                    &[ComVariant::from_f32(*dy_pt as f32, vops)],
                                )?;
                            }
                            touched.push(ShapeHandle { shape_id: sid, name });
                        }
                        self.select_shapes(shape_ids)?;
                    }
                    ShapeOp::SetTag {
                        shape_id,
                        key,
                        value,
                    } => {
                        let shape = self.find_shape_by_id(&slide, *shape_id)?;
                        let name = shape.get_string("Name").unwrap_or_default();
                        let tags = shape.get_dispatch("Tags")?;
                        let _ = tags.call_method(
                            "Add",
                            &[ComVariant::from_str(key, vops), ComVariant::from_str(value, vops)],
                        )?;
                        touched.push(ShapeHandle {
                            shape_id: *shape_id,
                            name,
                        });
                    }
                    ShapeOp::SetText { shape_id, text } => {
                        let shape = self.find_shape_by_id(&slide, *shape_id)?;
                        let name = shape.get_string("Name").unwrap_or_default();
                        self.set_shape_text(&shape, text)?;
                        touched.push(ShapeHandle {
                            shape_id: *shape_id,
                            name,
                        });
                    }
                    ShapeOp::AddNext { shape_id, axis } => self.add_next(*shape_id, (*axis).min(1))?,
                    ShapeOp::Symbol { shape_ids, edit } => self.change_symbols(shape_ids, *edit)?,
                    ShapeOp::Table { shape_ids, edit } => self.edit_table(shape_ids, *edit)?,
                    ShapeOp::MoveAgendaLine { from, to, .. } => self.move_line(*from, *to)?,
                    ShapeOp::Swap => self.arrange_selection(Arrange::Swap)?,
                    ShapeOp::UpdateChart { element_id } => self.update_chart(element_id)?,
                    ShapeOp::PullValue { element_id, row, col, value } => self.pull_value(element_id, (*row, *col), *value)?,
                    ShapeOp::MoveChartLabel { .. }
                    | ShapeOp::SelectCharts { .. }
                    | ShapeOp::DeleteCharts { .. }
                    | ShapeOp::CopyChart { .. }
                    | ShapeOp::ResizeChartBounds { .. }
                    | ShapeOp::UpdateChartStyle { .. }
                    | ShapeOp::AddDecoration { .. }
                    | ShapeOp::RemoveDecoration { .. }
                    | ShapeOp::UpdateDecoration { .. }
                    | ShapeOp::DragDecoration { .. }
                    | ShapeOp::MovePlanItem { .. }
                    | ShapeOp::Axis { .. }
                    | ShapeOp::Legend { .. }
                    | ShapeOp::SetChartOption { .. } => {
                        if let Some(handles) = self.handle_chart_shape_op(op)? {
                            touched.extend(handles);
                        }
                    }
                }
            }
            // A new font size makes a box of a grid grow, for example.
            if !matches!(ops_batch, [ShapeOp::AddNext { .. } | ShapeOp::Symbol { .. } | ShapeOp::Table { .. } | ShapeOp::MoveAgendaLine { .. } | ShapeOp::Swap | ShapeOp::UpdateChart { .. } | ShapeOp::PullValue { .. }]) {
                self.tidy_boxes()?;
                self.reroute()?;
            }
            Ok(touched)
        };

        if matches!(ops_batch, [ShapeOp::AddNext { .. } | ShapeOp::Symbol { .. }]) {
            self.leave_text();
        }
        self.with_undo_transaction("ConsultingCraft Edit", run)
    }

    fn upsert_native_chart(
        &self,
        _slide_id: u32,
        chart: &NativeChartSpec,
    ) -> Result<ShapeHandle, HostError> {
        let kind = match chart.chart_type.as_str() {
            "stacked_bar" => cc_charts::sequence::SequenceChartKind::StackedBar,
            "stacked_100_column" => cc_charts::sequence::SequenceChartKind::Stacked100Column,
            "stacked_100_bar" => cc_charts::sequence::SequenceChartKind::Stacked100Bar,
            "clustered_column" => cc_charts::sequence::SequenceChartKind::ClusteredColumn,
            "clustered_bar" => cc_charts::sequence::SequenceChartKind::ClusteredBar,
            "line" => cc_charts::sequence::SequenceChartKind::Line,
            "area" => cc_charts::sequence::SequenceChartKind::Area,
            "combo" => cc_charts::sequence::SequenceChartKind::Combo,
            "forest_plot" => cc_charts::sequence::SequenceChartKind::ForestPlot,
            "kaplan_meier" => cc_charts::sequence::SequenceChartKind::KaplanMeier,
            "map" => cc_charts::sequence::SequenceChartKind::Map,
            _ => cc_charts::sequence::SequenceChartKind::StackedColumn,
        };
        let (_el_id, shape_id) = self.insert_sequence_chart(kind)?;
        Ok(ShapeHandle {
            shape_id,
            name: format!("CC_Chart_{}", chart.chart_type),
        })
    }

    fn read_shape_tags(&self, shape_id: &str) -> Result<Vec<(String, String)>, HostError> {
        let id = shape_id
            .parse::<u32>()
            .map_err(|_| HostError::Internal(format!("invalid shape id: {shape_id}")))?;
        let slide = self.active_slide()?;
        let shape = self.find_shape_by_id(&slide, id)?;
        Ok(self.read_tags_from_dispatch(&shape))
    }

    fn export_current_deck_temp(&self) -> Result<PathBuf, HostError> {
        let pres = self.active_presentation()?;
        let home = crate::real_home_dir().ok_or_else(|| HostError::Io("home dir unavailable".to_string()))?;
        let dir = home.join("Library/Group Containers/UBF8T346G9.Office/ConsultingCraft");
        let _ = std::fs::create_dir_all(&dir);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let out = dir.join(format!("export-{ts}.pptx"));
        let path_str = out.to_string_lossy().into_owned();
        let _ = pres.call_method("SaveCopyAs", &[ComVariant::from_str(&path_str, self.app.ops())])?;
        Ok(out)
    }
}
