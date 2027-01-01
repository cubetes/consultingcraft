//! C-ABI bridge between `libcc_host.dylib` (Rust) and `libCCOverlayUI.dylib` (Swift).

use crate::arrange::RibbonState;
use crate::chart_host::{example_frames, ChartContextPayload};
use crate::dialog::Dialog;
use crate::figures::TAG_FIGURE;
use crate::elements::{symbol_context, SymbolContext};
use crate::export::SlidePictures;
use crate::frameworks::{dlopen, dlsym, sibling_dylib_dir};
use crate::grips::AgendaList;
use crate::sources::SourceBadge;
use crate::steps::{self, Step};
use crate::take_over::{forget_charts, forget_looks, is_taking_over};
use crate::tints::ColorContext;
use crate::waiting::{self, WaitingFor};
use crate::{axis, links, sheet, tools, with_host, with_host_quiet, write_log_line};
use cc_office_com::{
    MiniToolbarSpec, OfficeHost, RectPt, RectPx, SelectionSnapshot, ShapeOp,
    ShapeSnapshot, SlideTransform,
};
use cc_ooxml::reconcile::ExternalEdit;
use serde::Serialize;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::sync::Mutex;

const RTLD_NOW: c_int = 0x2;
const RTLD_LOCAL: c_int = 0x4;
static LAST_POLL_ERR: Mutex<Option<String>> = Mutex::new(None);
static LAST_RECONCILE_SIG: Mutex<Option<String>> = Mutex::new(None);

fn log_poll_err_once(err: String) {
    if let Ok(mut last) = LAST_POLL_ERR.lock() {
        if last.as_deref() != Some(err.as_str()) {
            write_log_line(&format!("event=poll_scene_err {err}"));
            *last = Some(err);
        }
    }
}

fn clear_poll_err() {
    if let Ok(mut last) = LAST_POLL_ERR.lock() {
        *last = None;
    }
}

pub(crate) fn log_reconcile_once(slide_id: u32, edits: &[ExternalEdit]) {
    if edits.is_empty() {
        if let Ok(mut last) = LAST_RECONCILE_SIG.lock() {
            *last = None;
        }
        return;
    }
    let sig = format!(
        "{slide_id}:{}",
        edits
            .iter()
            .map(|e| e.summary.as_str())
            .collect::<Vec<_>>()
            .join("|")
    );
    if let Ok(mut last) = LAST_RECONCILE_SIG.lock() {
        if last.as_deref() != Some(sig.as_str()) {
            write_log_line(&format!("event=reconcile_external_edit slide_id={slide_id} count={}", edits.len()));
            *last = Some(sig);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CcHostCallbacks {
    pub poll_scene_json: extern "C" fn() -> *mut c_char,
    pub apply_shape_op_json: extern "C" fn(op_json: *const c_char) -> i32,
    pub open_datasheet_json: extern "C" fn(slide_id: u32, shape_id: u32) -> *mut c_char,
    pub datasheet_action_json: extern "C" fn(action_json: *const c_char) -> *mut c_char,
    pub log_message: extern "C" fn(msg: *const c_char),
    pub free_string: extern "C" fn(ptr: *mut c_char),
    pub snap_guides_json: extern "C" fn(request_json: *const c_char) -> *mut c_char,
    pub link_preview_json: extern "C" fn(drag_json: *const c_char) -> *mut c_char,
    pub answer_dialog_json: extern "C" fn(answer_json: *const c_char),
    pub open_figure_json: extern "C" fn(slide_id: u32, shape_id: u32) -> *mut c_char,
    pub figure_action_json: extern "C" fn(action_json: *const c_char) -> *mut c_char,
    pub show_link: extern "C" fn(right: f64, up: f64, width: f64, is_click: bool) -> bool,
    /// What the column at the side asks, see `tools::Question`. It runs a tool with the answer "tool".
    pub help_json: extern "C" fn(question_json: *const c_char) -> *mut c_char,
    /// While the hand has the ruler of an axis: what would stand there, see `axis::Way`. `null` when it lets go.
    pub axis_preview_json: extern "C" fn(way_json: *const c_char) -> *mut c_char,
    /// What the Library asks, see `library::answer`. `null` when there is no answer.
    pub library_json: extern "C" fn(question_json: *const c_char) -> *mut c_char,
    /// What is asked about converting think-cell charts, see `convert`. `null` when there is no answer.
    pub convert_json: extern "C" fn(question_json: *const c_char) -> *mut c_char,
    /// What the column of checks and references asks, see `review`. `null` when there is no answer.
    pub review_json: extern "C" fn(action_json: *const c_char) -> *mut c_char,
    /// What the page with icons asks, see `icons::answer`. `null` when there is no answer.
    pub icons_json: extern "C" fn(question_json: *const c_char) -> *mut c_char,
}

type OverlayInitFn = unsafe extern "C" fn(callbacks: *const CcHostCallbacks) -> i32;
type OverlayShutdownFn = unsafe extern "C" fn();
type OverlayRefreshFn = unsafe extern "C" fn();
type OverlaySetModeFn = unsafe extern "C" fn(mode: i32);
type OverlayShowPanelFn = unsafe extern "C" fn(panel: i32);
type OverlayShowDialogFn = unsafe extern "C" fn(dialog_json: *const c_char);
type OverlayShowNoteFn = unsafe extern "C" fn(text: *const c_char, sign: i32, button: *const c_char, answer: *const c_char);
type OverlayJobStepFn = unsafe extern "C" fn(done: i32, total: i32) -> bool;
type OverlayExportPdfFn = unsafe extern "C" fn(path: *const c_char, pages: *const u32, count: i32) -> bool;
type OverlayOpenFileFn = unsafe extern "C" fn(path: *const c_char) -> bool;
type OverlayOpenAccessFn = unsafe extern "C" fn(path: *const c_char, is_new: bool) -> bool;
type OverlayOpenDatasheetFn = unsafe extern "C" fn(slide_id: u32, shape_id: u32);
type OverlayOpenFigureFn = unsafe extern "C" fn(slide_id: u32, shape_id: u32);

struct OverlayApi {
    _handle: *mut c_void,
    init: OverlayInitFn,
    shutdown: OverlayShutdownFn,
    refresh: OverlayRefreshFn,
    set_mode: Option<OverlaySetModeFn>,
    open_datasheet: Option<OverlayOpenDatasheetFn>,
    show_panel: Option<OverlayShowPanelFn>,
    show_dialog: Option<OverlayShowDialogFn>,
    show_note: Option<OverlayShowNoteFn>,
    job_step: Option<OverlayJobStepFn>,
    export_pdf: Option<OverlayExportPdfFn>,
    open_file: Option<OverlayOpenFileFn>,
    open_access: Option<OverlayOpenAccessFn>,
    open_figure: Option<OverlayOpenFigureFn>,
}

unsafe impl Send for OverlayApi {}

static OVERLAY: Mutex<Option<OverlayApi>> = Mutex::new(None);
static ACCESS_GATE: std::sync::RwLock<()> = std::sync::RwLock::new(());
static CALLBACKS: CcHostCallbacks = CcHostCallbacks {
    poll_scene_json,
    apply_shape_op_json,
    open_datasheet_json,
    datasheet_action_json,
    log_message,
    free_string,
    snap_guides_json: cc_core::ffi::cc_snap_guides_json,
    link_preview_json,
    answer_dialog_json,
    open_figure_json,
    figure_action_json,
    show_link,
    help_json,
    axis_preview_json,
    library_json,
    convert_json,
    review_json,
    icons_json,
};

#[derive(Serialize)]
pub(crate) struct ExternalEditSummary {
    element_id: String,
    cc_shape_id: String,
    role: String,
    summary: String,
}

#[derive(Serialize)]
struct ScenePayload {
    ok: bool,
    transform: SlideTransform,
    selection: SelectionSnapshot,
    /// `transform` is wrong while the slide list or the notes have the focus.
    is_slide_active: bool,
    is_in_notes: bool,
    mini_toolbar: Option<MiniToolbarSpec>,
    chart_context: Option<ChartContextPayload>,
    symbols: Option<SymbolContext>,
    /// `deck_colors`, `ground_rgb`, `tint` and `note`.
    #[serde(flatten)]
    colors: ColorContext,
    /// The next press on the slide draws a text box. The other draw tools show a crosshair, this one does not.
    text_box_tool: bool,
    /// Grids with more text than fits between the margins.
    squeezed_grids: Vec<RectPt>,
    linked_shape_ids: Vec<u32>,
    source_badges: Vec<SourceBadge>,
    /// The frames of the charts that still have their example numbers.
    example_shape_ids: Vec<u32>,
    /// Its lines can be dragged by their grips.
    agenda: Option<AgendaList>,
    /// A tool goes on after a click on this. `answer_dialog` ends it with "stop_waiting".
    waiting: Option<WaitingFor>,
    /// What the line at the bottom offers by itself, whenever nothing else stands there. `answer_dialog` gets "step" with
    /// the id of the step and "do": "main", "hide", "never", or the control of another button.
    step: Option<Step>,
    /// Comes once, as soon as all are made, and belongs to the open question "send_slides".
    slide_pictures: Option<SlidePictures>,
    /// The open datasheet has to be shown again.
    sheet_changed: bool,
    /// The open diagram has to be shown again.
    figure_changed: bool,
    window_frame_px: Option<RectPx>,
    external_edits: Vec<ExternalEditSummary>,
    /// The think-cell charts of the deck: the question, the result, the badges and the selected one.
    #[serde(skip_serializing_if = "Option::is_none")]
    convert: Option<serde_json::Value>,
    /// A message with an Undo button is still true.
    can_take_back: bool,
}

pub(crate) fn summarize_edits(edits: &[ExternalEdit]) -> Vec<ExternalEditSummary> {
    edits
        .iter()
        .map(|e| ExternalEditSummary {
            element_id: e.element_id.clone(),
            cc_shape_id: e.cc_shape_id.clone(),
            role: e.role.clone(),
            summary: e.summary.clone(),
        })
        .collect()
}

fn to_cstring_raw<T: Serialize>(value: &T) -> *mut c_char {
    serde_json::to_string(value)
        .ok()
        .and_then(|s| CString::new(s).ok())
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

pub(crate) extern "C" fn poll_scene_json() -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let scene = with_host(|host| {
            // A job shows its steps, and nothing may follow what is half done.
            if host.is_editing() {
                return None;
            }
            let _pkg_cache = host.pin_package_cache();
            let transform = match host.active_slide_transform() {
                Ok(t) => t,
                Err(err) => {
                    log_poll_err_once(format!("stage=transform err=\"{err}\""));
                    host.forget_decks_if_none_is_open();
                    forget_looks();
                    return None;
                }
            };
            let changes = crate::com::CHANGES.get();
            let selection = match host.selection_snapshot() {
                Ok(s) => s,
                Err(err) => {
                    log_poll_err_once(format!("stage=selection err=\"{err}\""));
                    forget_looks();
                    return None;
                }
            };
            clear_poll_err();
            crate::note_running();
            host.watch_offer(&selection);
            let waiting = waiting::follow(host, &selection);
            let chart_context = host.chart_context_for_selection(&selection);
            let arranged = crate::arrange::ribbon_state(&selection);
            crate::set_ribbon_state(Some(RibbonState {
                decorations: chart_context.as_ref().map_or(0, |c| c.decoration_bits()),
                axes: arranged.axes | chart_context.as_ref().map_or(0, |c| c.ribbon_axes),
                ..arranged
            }));
            // One change at a time.
            let mut was_busy = host.keep_taking_over(&selection) || host.keep_ordering(&selection);
            if !was_busy {
                match host.adopt_copies(&selection) {
                    Ok(has_changed) => was_busy = has_changed,
                    Err(err) => write_log_line(&format!("event=adopt_copies_err err=\"{err}\"")),
                }
            }
            if !was_busy {
                host.adopt_ribbon_font(&selection, chart_context.as_ref());
            }
            if !was_busy && !is_taking_over() {
                if let Err(err) = host.adopt_native_arrange(&selection) {
                    write_log_line(&format!("event=adopt_native_arrange_err err=\"{err}\""));
                }
            }
            if !was_busy && !is_taking_over() {
                if let Err(err) = host.follow_boxes(&selection) {
                    write_log_line(&format!("event=follow_boxes_err err=\"{err}\""));
                }
            }
            if !was_busy && !is_taking_over() {
                if let Err(err) = host.follow_links(&selection) {
                    write_log_line(&format!("event=follow_links_err err=\"{err}\""));
                }
            }
            if !was_busy && !is_taking_over() {
                if let Err(err) = host.follow_deck(&selection) {
                    write_log_line(&format!("event=follow_deck_err err=\"{err}\""));
                }
            }
            if !was_busy && !is_taking_over() {
                host.take_excel_requests();
            }
            // With the canvas off, only the ribbon still needs the selection. After a crash the line says why it is off.
            if !crate::OVERLAY_VISIBLE.get() {
                forget_looks();
                let step = host.crash_step().filter(|_| waiting.is_none())?;
                return Some(serde_json::json!({ "ok": false, "step": step }).to_string());
            }
            let mini_toolbar = host.build_mini_toolbar_spec(&selection);
            let window_frame_px = host.active_window_frame_screen_px();

            let has_cc_shape = selection
                .shapes
                .iter()
                .any(|s| s.tags.iter().any(|(k, _)| k == cc_ooxml::TAG_SHAPE_ID));
            let mut example_shape_ids = Vec::new();
            let mut converted = Vec::new();
            let external_edits = if has_cc_shape {
                if let Some((report, pkg)) = host.reconcile_active_slide((crate::com::CHANGES.get() == changes).then_some(&selection.shapes)) {
                    example_shape_ids = example_frames(&pkg, &selection);
                    converted = host.converted_on(&pkg, &selection);
                    log_reconcile_once(selection.active_slide_id, &report.edits);
                    let typed = if was_busy || is_taking_over() { Ok(()) } else { host.follow_typed_text(&selection, &report.edits) };
                    if let Err(err) = typed {
                        write_log_line(&format!("event=follow_typed_text_err err=\"{err}\""));
                    }
                    // Until a pasted chart is drawn, two have the same parts. Nobody has changed them by hand.
                    if is_taking_over() { Vec::new() } else { summarize_edits(&report.edits) }
                } else {
                    Vec::new()
                }
            } else {
                forget_charts();
                Vec::new()
            };

            let symbols = symbol_context(&selection);
            let colors = host.colors_of(&selection, chart_context.as_ref());
            let sheet_changed = sheet::follow_slide(host, selection.active_slide_id, chart_context.as_ref());
            let source_badges = host.source_badges(&selection);
            let agenda = host.agenda_list(&selection);
            let convert = host.convert_scene(&selection, &converted);
            let objects = crate::RIBBON_STATE.get().map_or(0, |state| state.objects);
            let step = host.next_step(&selection, chart_context.as_ref(), objects).filter(|_| waiting.is_none());
            let mut selection = selection;
            let figure_changed = crate::figures::follow(host, selection.active_slide_id);
            strip_figures(&mut selection.shapes);
            let payload = ScenePayload {
                waiting,
                step,
                slide_pictures: host.slide_pictures(),
                sheet_changed,
                figure_changed,
                source_badges,
                example_shape_ids,
                agenda,
                ok: true,
                transform,
                selection,
                is_slide_active: host.is_slide_active(),
                is_in_notes: host.is_in_notes(),
                mini_toolbar,
                chart_context,
                symbols,
                colors,
                text_box_tool: host.ribbon_says("GetPressedMso", "TextBoxInsert"),
                squeezed_grids: crate::smart::squeezed_grids(),
                linked_shape_ids: links::linked_ids(),
                window_frame_px,
                external_edits,
                convert,
                can_take_back: host.has_offer(),
            };
            serde_json::to_string(&payload).ok()
        });
        waiting::go_on(|id| {
            crate::run_ribbon_action(id);
        });
        scene.flatten()
    });

    match result {
        Ok(Some(json)) => CString::new(json)
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut()),
        _ => std::ptr::null_mut(),
    }
}

/// The list of a diagram is long, and the canvas only needs to know which shapes have one.
fn strip_figures(shapes: &mut [ShapeSnapshot]) {
    let tags = shapes.iter_mut().flat_map(|shape| &mut shape.tags);
    tags.filter(|(key, _)| key == TAG_FIGURE).for_each(|(_, value)| value.clear());
}

extern "C" fn open_figure_json(slide_id: u32, shape_id: u32) -> *mut c_char {
    let result = std::panic::catch_unwind(|| with_host(|host| crate::figures::open(host, slide_id, shape_id)).flatten());
    match result {
        Ok(Some(state)) => to_cstring_raw(&state),
        _ => std::ptr::null_mut(),
    }
}

extern "C" fn figure_action_json(action_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!action_json.is_null()).then(|| unsafe { CStr::from_ptr(action_json) })?.to_str().ok()?;
        with_host(|host| crate::figures::action(host, json)).flatten()
    });
    match result {
        Ok(Some(state)) => to_cstring_raw(&state),
        _ => std::ptr::null_mut(),
    }
}

/// The connectors as they would run with the shapes dropped where they are now.
extern "C" fn link_preview_json(drag_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!drag_json.is_null()).then(|| unsafe { CStr::from_ptr(drag_json) })?;
        let drag = serde_json::from_slice(json.to_bytes()).ok()?;
        CString::new(serde_json::to_string(&links::preview(&drag)).ok()?).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn library_json(question_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!question_json.is_null()).then(|| unsafe { CStr::from_ptr(question_json) })?;
        let answer = with_host(|host| crate::library::answer(host, json.to_bytes(), &crate::library::FILE)).flatten()?;
        CString::new(answer).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn icons_json(question_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!question_json.is_null()).then(|| unsafe { CStr::from_ptr(question_json) })?;
        let answer = with_host(|host| crate::icons::answer(host, json.to_bytes(), &crate::icons::FILE)).flatten()?;
        CString::new(answer).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn convert_json(question_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!question_json.is_null()).then(|| unsafe { CStr::from_ptr(question_json) })?;
        let answer = with_host(|host| host.convert_answer(json.to_bytes(), &crate::convert::ASKED)).flatten()?;
        CString::new(answer).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn review_json(action_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!action_json.is_null()).then(|| unsafe { CStr::from_ptr(action_json) })?.to_str().ok()?;
        CString::new(with_host(|host| host.review(json))?).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn axis_preview_json(way_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!way_json.is_null()).then(|| unsafe { CStr::from_ptr(way_json) })?;
        let way: Option<axis::Way> = serde_json::from_slice(json.to_bytes()).ok()?;
        with_host_quiet(|host| host.preview_axis(way.as_ref())).flatten()
    });
    match result {
        Ok(Some(preview)) => to_cstring_raw(&preview),
        _ => std::ptr::null_mut(),
    }
}

extern "C" fn open_datasheet_json(slide_id: u32, shape_id: u32) -> *mut c_char {
    let result = std::panic::catch_unwind(|| with_host(|host| sheet::open(host, slide_id, shape_id)).flatten());
    match result {
        Ok(Some(state)) => to_cstring_raw(&state),
        _ => std::ptr::null_mut(),
    }
}

extern "C" fn datasheet_action_json(action_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!action_json.is_null()).then(|| unsafe { CStr::from_ptr(action_json) })?.to_str().ok()?;
        sheet::action(json)
    });
    match result {
        Ok(Some(answer)) => to_cstring_raw(&answer),
        _ => std::ptr::null_mut(),
    }
}

/// The rest of it may hold a text of the slide.
fn op_name(raw: &str) -> String {
    serde_json::from_str::<serde_json::Value>(raw).ok().and_then(|op| Some(op["op"].as_str()?.to_string())).unwrap_or_default()
}

extern "C" fn apply_shape_op_json(op_json: *const c_char) -> i32 {
    if op_json.is_null() {
        return -1;
    }
    let result = std::panic::catch_unwind(|| {
        let raw = unsafe { CStr::from_ptr(op_json) }.to_str().ok()?;
        let op: ShapeOp = serde_json::from_str(raw).ok()?;
        waiting::stop();
        let res = with_host(|host| match host.handle_chart_shape_op(&op) {
            Ok(Some(handles)) => Ok(handles),
            Ok(None) => host.apply_shape_batch(&[op.clone()]),
            Err(err) => Err(err),
        })?;
        match res {
            Ok(handles) => {
                write_log_line(&format!("event=apply_shape_op ok=true op={} touched={}", op_name(raw), handles.len()));
                if matches!(op, ShapeOp::MoveChartLabel { .. }) {
                    steps::done(steps::DRAG);
                }
                Some(0)
            }
            Err(err) => {
                crate::tell(&op_name(raw), &err);
                Some(-2)
            }
        }
    });
    match result {
        Ok(Some(code)) => code,
        _ => -3,
    }
}

extern "C" fn answer_dialog_json(answer_json: *const c_char) {
    let _ = std::panic::catch_unwind(|| {
        let json = (!answer_json.is_null()).then(|| unsafe { CStr::from_ptr(answer_json) });
        if let Some(answer) = json.and_then(|json| serde_json::from_slice(json.to_bytes()).ok()) {
            crate::answer_dialog(&answer);
        }
    });
}

extern "C" fn show_link(right: f64, up: f64, width: f64, is_click: bool) -> bool {
    let result = std::panic::catch_unwind(|| {
        if is_click {
            with_host(|host| host.show_link((right, up), width, is_click))
        } else {
            with_host_quiet(|host| host.show_link((right, up), width, is_click))
        }
    });
    match result {
        Ok(Some(Ok(leads))) => leads,
        Ok(Some(Err(err))) => {
            write_log_line(&format!("event=show_link_err err=\"{err}\""));
            false
        }
        _ => false,
    }
}

extern "C" fn help_json(question_json: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let json = (!question_json.is_null()).then(|| unsafe { CStr::from_ptr(question_json) })?;
        CString::new(tools::answer(&serde_json::from_slice(json.to_bytes()).ok()?).ok()?).ok()
    });
    result.ok().flatten().map_or(std::ptr::null_mut(), CString::into_raw)
}

extern "C" fn log_message(msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        if let Ok(s) = unsafe { CStr::from_ptr(msg) }.to_str() {
            write_log_line(&format!("source=overlay {s}"));
        }
    });
}

extern "C" fn free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

pub fn load_and_init_overlay(anchor_sym: *const c_void) -> bool {
    if let Some(refresh) = overlay_function(|api| Some(api.refresh)) {
        unsafe { refresh() }
        return true;
    }

    let Some(dir) = sibling_dylib_dir(anchor_sym) else {
        write_log_line("event=overlay_init ok=false reason=no_sibling_dir");
        return false;
    };
    let overlay_path = dir.join("libCCOverlayUI.dylib");
    let Ok(c_path) = CString::new(overlay_path.to_string_lossy().into_owned()) else {
        return false;
    };
    unsafe {
        let handle = dlopen(c_path.as_ptr(), RTLD_NOW | RTLD_LOCAL);
        if handle.is_null() {
            write_log_line(&format!(
                "event=overlay_init ok=false reason=dlopen_failed path=\"{}\"",
                overlay_path.display()
            ));
            return false;
        }
        let init_ptr = dlsym(handle, c"cc_overlay_init".as_ptr());
        let shutdown_ptr = dlsym(handle, c"cc_overlay_shutdown".as_ptr());
        let refresh_ptr = dlsym(handle, c"cc_overlay_refresh".as_ptr());
        let mode_ptr = dlsym(handle, c"cc_overlay_set_mode".as_ptr());
        let show_panel_ptr = dlsym(handle, c"cc_overlay_show_panel".as_ptr());
        let show_dialog_ptr = dlsym(handle, c"cc_overlay_show_dialog".as_ptr());
        let show_note_ptr = dlsym(handle, c"cc_overlay_show_note".as_ptr());
        let job_step_ptr = dlsym(handle, c"cc_overlay_job_step".as_ptr());
        let export_pdf_ptr = dlsym(handle, c"cc_overlay_export_pdf".as_ptr());
        let open_file_ptr = dlsym(handle, c"cc_overlay_open_file".as_ptr());
        let open_access_ptr = dlsym(handle, c"cc_overlay_open_access".as_ptr());
        let open_ds_ptr = dlsym(handle, c"cc_overlay_open_datasheet".as_ptr());
        let open_figure_ptr = dlsym(handle, c"cc_overlay_open_figure".as_ptr());
        if init_ptr.is_null() || shutdown_ptr.is_null() || refresh_ptr.is_null() {
            write_log_line("event=overlay_init ok=false reason=missing_symbols");
            return false;
        }
        let api = OverlayApi {
            _handle: handle,
            init: std::mem::transmute(init_ptr),
            shutdown: std::mem::transmute(shutdown_ptr),
            refresh: std::mem::transmute(refresh_ptr),
            // A symbol that is missing is null, and that is what `None` looks like.
            set_mode: std::mem::transmute(mode_ptr),
            open_datasheet: std::mem::transmute(open_ds_ptr),
            show_panel: std::mem::transmute(show_panel_ptr),
            show_dialog: std::mem::transmute(show_dialog_ptr),
            show_note: std::mem::transmute(show_note_ptr),
            job_step: std::mem::transmute(job_step_ptr),
            export_pdf: std::mem::transmute(export_pdf_ptr),
            open_file: std::mem::transmute(open_file_ptr),
            open_access: std::mem::transmute(open_access_ptr),
            open_figure: std::mem::transmute(open_figure_ptr),
        };
        let rc = (api.init)(&CALLBACKS);
        write_log_line(&format!(
            "event=overlay_init ok={} rc={rc} path=\"{}\"",
            rc == 0,
            overlay_path.display()
        ));
        if rc != 0 {
            return false;
        }
        let Ok(mut guard) = OVERLAY.lock() else { return false };
        *guard = Some(api);
        true
    }
}

pub fn shutdown_overlay() {
    sheet::close();
    crate::figures::close();
    let api = OVERLAY.lock().ok().and_then(|mut guard| guard.take());
    if let Some(api) = api {
        let _guard = ACCESS_GATE.write().ok();
        unsafe { (api.shutdown)() }
    }
}

pub fn refresh_overlay() {
    if let Some(f) = overlay_function(|api| Some(api.refresh)) {
        unsafe { f() }
    }
}

/// Lets go of the lock before the call: the overlay asks us things in return, and an answer may open a dialog.
fn overlay_function<F>(pick: impl FnOnce(&OverlayApi) -> Option<F>) -> Option<F> {
    pick(OVERLAY.lock().ok()?.as_ref()?)
}

pub fn set_overlay_mode(mode: i32) {
    if let Some(f) = overlay_function(|api| api.set_mode) {
        unsafe { f(mode) }
    }
}

pub const PANEL_SYMBOLS: i32 = 0;
pub const PANEL_ABOUT: i32 = 1;
pub const PANEL_SEARCH: i32 = 2;
/// Opens the Library, or closes it when it is open.
pub const PANEL_LIBRARY: i32 = 3;
/// The Library at *Structure*, for *All Layouts…*.
pub const PANEL_LAYOUTS: i32 = 4;
/// The column at its checks, at its references, and at the choice of a citation.
pub const PANEL_CHECKS: i32 = 5;
pub const PANEL_REFERENCES: i32 = 6;
pub const PANEL_CITE: i32 = 7;
/// The icons of the Library, for their entry in the search.
pub const PANEL_ICONS: i32 = 8;
pub const PANEL_MAPS: i32 = 9;
/// The page of the Library where the story of a deck is written.
pub const PANEL_STORYLINE: i32 = 10;

/// Opens a window that macOS already has: its symbol picker or a dialog (About).
pub fn show_panel(panel: i32) {
    if let Some(f) = overlay_function(|api| api.show_panel) {
        unsafe { f(panel) }
    }
}

pub(crate) fn show_dialog(dialog: &Dialog) {
    let Some(json) = serde_json::to_string(dialog).ok().and_then(|json| CString::new(json).ok()) else { return };
    if let Some(f) = overlay_function(|api| api.show_dialog) {
        unsafe { f(json.as_ptr()) }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Sign {
    Plain,
    Done,
    Problem,
}

/// `button` is what stands on it, and the id that `answer_dialog` gets when it is clicked.
pub(crate) fn show_note(text: &str, sign: Sign, button: Option<(&str, &str)>) {
    #[cfg(test)]
    tests::NOTES.with_borrow_mut(|notes| notes.push(format!("{} {text}{}", sign as i32, button.map(|(name, id)| format!(" [{name}: {id}]")).unwrap_or_default())));
    let Ok(text) = CString::new(text) else { return };
    let button = button.and_then(|(name, answer)| Some((CString::new(name).ok()?, CString::new(answer).ok()?)));
    let (name, answer) = button.as_ref().map_or((std::ptr::null(), std::ptr::null()), |(name, answer)| (name.as_ptr(), answer.as_ptr()));
    if let Some(f) = overlay_function(|api| api.show_note) {
        unsafe { f(text.as_ptr(), sign as i32, name, answer) }
    }
}

/// Shows how far a job is: before each slide, and once more after the last one. False after Stop.
pub(crate) fn job_step(done: i32, total: i32) -> bool {
    #[cfg(test)]
    if let Some(goes_on) = tests::STEP.with_borrow(|step| step.as_ref().map(|step| step(done, total))) {
        return goes_on;
    }
    // Not under the lock: the overlay may ask for the scene while it draws.
    overlay_function(|api| api.job_step).is_none_or(|f| unsafe { f(done, total) })
}

/// Writes these pages (from 1) of the deck to a PDF. PowerPoint needs a few seconds for it.
pub(crate) fn export_pdf(path: &Path, pages: &[usize]) -> bool {
    let Ok(path) = CString::new(path.to_string_lossy().into_owned()) else { return false };
    let pages: Vec<u32> = pages.iter().map(|p| *p as u32).collect();
    // Not under the lock: PowerPoint calls the plugin while it writes.
    let f = overlay_function(|api| api.export_pdf);
    f.is_some_and(|f| unsafe { f(path.as_ptr(), pages.as_ptr(), pages.len() as i32) })
}

/// Opens a file in the app that macOS uses for it.
pub(crate) fn open_file(path: &Path) -> bool {
    let Ok(path) = CString::new(path.to_string_lossy().into_owned()) else { return false };
    let f = overlay_function(|api| api.open_file);
    f.is_some_and(|f| unsafe { f(path.as_ptr()) })
}

/// macOS lets PowerPoint read a file only after the user chose it in a panel. This keeps that right for the next start
/// (`is_new`), or takes it up again. Any thread may call it.
/// False for a file that nobody chose on this Mac: a deck can name any file, and must not get it opened.
pub(crate) fn open_access(path: &str, is_new: bool) -> bool {
    let Ok(path) = CString::new(path) else { return false };
    let _guard = ACCESS_GATE.read().ok();
    let f = overlay_function(|api| api.open_access);
    let is_open = f.is_some_and(|f| unsafe { f(path.as_ptr(), is_new) });
    if !is_open && is_new {
        write_log_line("event=keep_access ok=false");
    }
    is_open
}

pub fn open_datasheet(slide_id: u32, shape_id: u32) {
    if let Some(f) = overlay_function(|api| api.open_datasheet) {
        unsafe { f(slide_id, shape_id) }
    }
}

pub fn open_figure(slide_id: u32, shape_id: u32) {
    if let Some(f) = overlay_function(|api| api.open_figure) {
        unsafe { f(slide_id, shape_id) }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::arrange::tests::shape;
    use crate::art::tests::{fake_host, fake_says, with_fake};
    use crate::export::SlidePicture;
    use crate::chart_host::TAG_SERIES_IDX;
    use crate::host::MacPowerPointHost;
    use crate::tints::tests::{boxes, deck_in};
    use crate::tints::{chart_colors, Picked};
    use cc_charts::gantt;
    use cc_charts::sequence::SequenceChartKind::{self, Gantt, KaplanMeier, StackedColumn, Waterfall};
    use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, SequenceChartModel, PART_DOWN};
    use cc_charts::style::Look;
    use cc_charts::tint::{tinted, Tint, OWN};
    use cc_office_com::{HostError, Needed, SelectionKind};
    use cc_ooxml::persistence::{RectPtBaseline, SlideContainerPackage, SlideModel, TrackedObject, FORMAT_VERSION};
    use cc_ooxml::xlsx::XlsxWorkbook;
    use cc_ooxml::{TAG_ELEMENT_ID, TAG_SHAPE_ID, TAG_SHAPE_ROLE};
    use serde_json::json;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering};

    type Step = Box<dyn Fn(i32, i32) -> bool>;
    thread_local! {
        /// Every message, as "sign text [button: answer]".
        pub(crate) static NOTES: RefCell<Vec<String>> = RefCell::default();
        /// Answers for the line that shows a job.
        pub(crate) static STEP: RefCell<Option<Step>> = const { RefCell::new(None) };
    }

    /// The overlay asks things in return, and an answer may show a message. With the lock still held, PowerPoint froze.
    #[test]
    fn the_overlay_can_call_back() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        fn note(call: u32) {
            if OVERLAY.try_lock().is_ok() {
                CALLS.fetch_or(call, Ordering::SeqCst);
            }
        }
        unsafe extern "C" fn init(_: *const CcHostCallbacks) -> i32 {
            0
        }
        unsafe extern "C" fn shutdown() {
            note(1);
        }
        unsafe extern "C" fn refresh() {
            note(2);
        }
        unsafe extern "C" fn open_sheet(_: u32, _: u32) {
            note(4);
        }
        *OVERLAY.lock().unwrap() = Some(OverlayApi {
            _handle: std::ptr::null_mut(),
            init,
            shutdown,
            refresh,
            set_mode: None,
            open_datasheet: Some(open_sheet),
            show_panel: None,
            show_dialog: None,
            show_note: None,
            job_step: None,
            export_pdf: None,
            open_file: None,
            open_access: None,
            open_figure: None,
        });
        assert!(load_and_init_overlay(std::ptr::null()), "it is there already");
        open_datasheet(1, 1);
        shutdown_overlay();
        assert_eq!(CALLS.load(Ordering::SeqCst), 7);
    }

    #[test]
    fn the_scene_says_which_shapes_are_diagrams_without_their_lists() {
        let tag = |key: &str| (key.to_string(), "long".to_string());
        let mut shapes = [ShapeSnapshot {
            shape_id: 1,
            name: String::new(),
            bounds_pt: RectPt { left: 0.0, top: 0.0, width: 1.0, height: 1.0 },
            z_order: 1,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: false,
            text: None,
            tags: vec![tag(TAG_FIGURE), tag("CC_CELL")],
        }];
        strip_figures(&mut shapes);
        assert_eq!(shapes[0].tags, [(TAG_FIGURE.to_string(), String::new()), tag("CC_CELL")]);
    }
    /// A slide with this chart, of which one part is selected.
    fn chart_scene(kind: SequenceChartKind, change: impl Fn(&mut SequenceChartModel), part: usize) -> (ScenePayload, String) {
        let theme = deck_in(Look::HOUSE);
        let mut model = SequenceChartModel::new("cc_chart_1", kind, RectPtBaseline { left: 60.0, top: 120.0, width: 560.0, height: 340.0 });
        model.start_in(Look::HOUSE);
        change(&mut model);
        model.refresh_tints(&theme.colors);
        let mut ds = starter_datasheet("cc_chart_1", kind);
        let drawn = compile_sequence_chart(&model, &extract_series_from_datasheet(&ds), None);
        let shapes = drawn.fallback_geometry_shapes.iter().chain(&drawn.overlay_shapes).zip(1..).map(|(s, id)| {
            let at = s.bounds_pt;
            let mut tags = vec![(TAG_ELEMENT_ID.to_string(), "cc_chart_1".to_string()), (TAG_SHAPE_ID.to_string(), s.cc_shape_id.clone()), (TAG_SHAPE_ROLE.to_string(), s.role.clone())];
            tags.extend(s.series_idx.map(|i| (TAG_SERIES_IDX.to_string(), i.to_string())));
            ShapeSnapshot { bounds_pt: RectPt { left: at.left, top: at.top, width: at.width, height: at.height }, fill_rgb: s.fill_rgb, has_text: s.text.is_some(), text: s.text.clone(), ..shape_with(id, tags) }
        });
        let shapes: Vec<ShapeSnapshot> = shapes.collect();
        let picked = drawn.fallback_geometry_shapes.iter().position(|s| s.series_idx == Some(part)).unwrap();
        let object = TrackedObject {
            element_id: "cc_chart_1".into(),
            kind: "sequence_chart".into(),
            title: model.title.clone(),
            sheet_name: None,
            chart_config: Some(serde_json::to_value(&model).unwrap()),
            linked_shapes: Vec::new(),
            shape_ids: Vec::new(),
        };
        let pkg = SlideContainerPackage {
            model: SlideModel { format_version: FORMAT_VERSION, container_id: "slide_256".into(), objects: vec![object] },
            datasheet: XlsxWorkbook::single_sheet(ds.to_xlsx_sheet()),
            meta: Default::default(),
        };
        let selection = selection(shapes, vec![picked as u32 + 1]);
        let context = MacPowerPointHost::context_in(&pkg, &selection, &selection.shapes[picked], "cc_chart_1".into()).unwrap();
        let colors = chart_colors(theme.colors, &context);
        let name = extract_series_from_datasheet(&ds).series.get(3).map(|s| s.name.clone()).unwrap_or_default();
        (scene(selection, colors, Some(context)), name)
    }

    fn shape_with(shape_id: u32, tags: Vec<(String, String)>) -> ShapeSnapshot {
        ShapeSnapshot { tags, ..shape(shape_id, &[]) }
    }

    fn selection(shapes: Vec<ShapeSnapshot>, selected_shape_ids: Vec<u32>) -> SelectionSnapshot {
        SelectionSnapshot { active_slide_id: 256, active_slide_index: 1, zoom_percent: 80.0, selection_kind: SelectionKind::Shapes, selected_shape_ids, shapes }
    }

    fn scene(selection: SelectionSnapshot, colors: ColorContext, chart_context: Option<ChartContextPayload>) -> ScenePayload {
        let mini_toolbar = with_fake(None, &[], |app| fake_host(app).build_mini_toolbar_spec(&selection)).1;
        ScenePayload {
            ok: true,
            transform: SlideTransform { slide_origin_screen_px: (400.0, 200.0), scale_px_per_pt: 1.6, slide_size_pt: (960.0, 540.0), dpi_scale: 2.0, active_slide_id: 256 },
            symbols: symbol_context(&selection),
            selection,
            is_slide_active: true,
            is_in_notes: false,
            mini_toolbar,
            chart_context,
            colors,
            text_box_tool: false,
            squeezed_grids: Vec::new(),
            convert: None,
            can_take_back: false,
            linked_shape_ids: Vec::new(),
            source_badges: Vec::new(),
            example_shape_ids: Vec::new(),
            agenda: None,
            waiting: None,
            step: None,
            slide_pictures: None,
            sheet_changed: false,
            figure_changed: false,
            window_frame_px: None,
            external_edits: Vec::new(),
        }
    }

    /// What the timer gets now.
    pub(crate) fn look() -> serde_json::Value {
        let raw = poll_scene_json();
        assert!(!raw.is_null(), "no scene");
        let scene = serde_json::from_slice(unsafe { CStr::from_ptr(raw) }.to_bytes()).unwrap();
        free_string(raw);
        scene
    }

    #[test]
    fn the_timer_runs_the_tool_that_waited_for_a_click() {
        const NOTHING: &[(&str, i32)] = &[("Count", 0), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 2), ("ViewType", 9)];
        const CHART: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 2), ("ViewType", 9), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9)];
        const TEXTS: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", TAG_ELEMENT_ID), ("Value", "a")];
        let ran = || NOTES.take().iter().filter(|note| note.contains("is running")).count();
        with_fake(None, NOTHING, |app| {
            fake_says(NOTHING, TEXTS);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            waiting::clicked("ccBtnVerifyNative", || crate::tell("x", &HostError::Missing { what: Needed::Chart, say: "Click the chart.".into() }));
            free_string(poll_scene_json());
            assert_eq!(ran(), 0);
            fake_says(CHART, TEXTS);
            free_string(poll_scene_json());
            assert_eq!(ran(), 1);
            free_string(poll_scene_json());
            assert_eq!(ran(), 0);
            crate::ACTIVE_HOST.take();
        });
    }

    #[test]
    fn a_scene_has_the_colors_of_the_deck_and_the_tint_of_the_selection() {
        // For the toolbar on the Swift side.
        let folder = std::env::var("CC_TOOLBAR_JSON").ok();
        let written = |name: &str, scene: &ScenePayload| {
            let json = serde_json::to_value(scene).unwrap();
            if let Some(folder) = &folder {
                std::fs::write(format!("{folder}/{name}.json"), serde_json::to_string_pretty(&json).unwrap()).unwrap();
            }
            json
        };
        let house = deck_in(Look::HOUSE);
        let rgb = |slot: u8| house.colors.iter().find(|(known, _)| *known == slot).unwrap().1;

        let (scene_of, _) = chart_scene(StackedColumn, |m| m.set_tint(2, Tint { slot: 7, pct: 60 }, &[]), 2);
        let chart = written("chart_series_at_60", &scene_of);
        let shown = tinted(rgb(7), 60, house.ground);
        assert_eq!((&chart["tint"], &chart["note"]), (&json!({ "slot": 7, "pct": 60 }), &json!(null)));
        assert_eq!((&chart["chart_context"]["selected_series_fill_rgb"], &chart["mini_toolbar"]["fill_rgb"]), (&json!(shown), &json!(shown)));
        assert_eq!((chart["deck_colors"].as_array().unwrap().len(), &chart["ground_rgb"]), (7, &json!(house.ground)), "Text 2 is accent 1");
        let third = &chart["deck_colors"][2];
        assert_eq!((&third["slot"], &third["rgb"], &third["steps"][2]), (&json!(7), &json!(rgb(7)), &json!(shown)));
        assert!(third["name"].as_str().unwrap().starts_with("Color 3, "), "{third}");

        let (alike, other) = chart_scene(StackedColumn, |m| m.set_part_color(2, m.part_color(3)), 2);
        assert_eq!(alike.colors.note, Some(format!("Looks like “{other}”")));
        assert_eq!(chart_scene(StackedColumn, |_| (), 0).0.colors.tint, Some(Picked::One { slot: 5, pct: Some(100) }), "a color of the theme nobody picked");
        let fixed = chart_scene(StackedColumn, |m| m.set_part_color(0, 0x123456), 0).0.colors;
        assert_eq!((fixed.tint, fixed.deck_colors.len()), (None, 7), "its own color is in the row already");

        // The fourth series, and losses: a dot more, or nobody could give them a tint or go back.
        let (rest, loss) = (Look::HOUSE.style().series[3], Look::HOUSE.style().loss);
        for (kind, part, pct, own) in [(StackedColumn, 3, 100, rest), (StackedColumn, 3, 60, rest), (Waterfall, PART_DOWN, 40, loss)] {
            let (scene_of, _) = chart_scene(kind, |m| if pct < 100 { m.set_tint(part, Tint { slot: OWN, pct }, &[]) }, part);
            let last = scene_of.colors.deck_colors.last().unwrap();
            assert_eq!((last.slot, last.rgb, scene_of.colors.tint), (OWN, own, Some(Picked::One { slot: OWN, pct: Some(pct) })), "{kind:?} {pct}");
        }
        let drug = chart_scene(KaplanMeier, |_| (), 0).0.colors;
        assert_eq!((drug.tint, drug.deck_colors.len()), (None, 7), "a curve has the accent, not the first color of the deck");

        let bar = gantt::ITEM + 1;
        let (scene_of, _) = chart_scene(Gantt, |m| m.set_tint(bar, Tint { slot: 6, pct: 40 }, &[]), bar);
        let plan = written("plan_bar", &scene_of);
        assert_eq!((&plan["tint"], &plan["mini_toolbar"]["fill_rgb"]), (&json!({ "slot": 6, "pct": 40 }), &json!(tinted(rgb(6), 40, house.ground))));

        let (fills, colors) = boxes(Look::HOUSE, &[Tint { slot: 5, pct: 100 }, Tint { slot: 6, pct: 60 }, Tint { slot: 9, pct: 20 }]);
        let shapes = fills.into_iter().zip(1..).map(|(rgb, id)| ShapeSnapshot {
            name: format!("Box {id}"),
            bounds_pt: RectPt { left: 60.0 + 200.0 * f64::from(id - 1), top: 200.0, width: 180.0, height: 90.0 },
            fill_rgb: Some(rgb),
            has_text: true,
            text: Some(["North", "South", "Rest"][id as usize - 1].into()),
            font_name: Some("Aptos".into()),
            font_size_pt: Some(16.0),
            ..shape_with(id, Vec::new())
        });
        let three = written("three_boxes", &scene(selection(shapes.collect(), vec![1, 2, 3]), colors, None));
        assert_eq!((&three["tint"], &three["mini_toolbar"]["shape_ids"], &three["waiting"]), (&json!("different"), &json!([1, 2, 3]), &json!(null)));

        let shapes = chart_scene(StackedColumn, |_| (), 0).0.selection.shapes;
        let waiting = Some(WaitingFor { what: Needed::Chart, say: "Click the chart you want to link.".into() });
        let waits = written("waiting_for_a_chart", &ScenePayload { waiting, ..scene(selection(shapes, Vec::new()), ColorContext::default(), None) });
        assert_eq!(waits["waiting"], json!({ "what": "chart", "say": "Click the chart you want to link." }));

        // A picture of one white point.
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGP4DwABAQEAsTj2FAAAAABJRU5ErkJggg==";
        let slides = [2, 3, 4, 5, 8].map(|number| SlidePicture { number, png: png.into() }).into();
        let sends = written("slides_to_send", &ScenePayload { slide_pictures: Some(SlidePictures { slides, more: 7 }), ..scene(selection(Vec::new(), Vec::new()), ColorContext::default(), None) });
        assert_eq!((&sends["slide_pictures"]["slides"][4], &sends["slide_pictures"]["more"]), (&json!({ "number": 8, "png": png }), &json!(7)));
        assert_eq!(waits["slide_pictures"], json!(null));
    }
}
