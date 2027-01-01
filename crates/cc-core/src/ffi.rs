use crate::connectors::{route_connector, ConnectorStyle};
use crate::geometry::{compute_snap_guides, Rect};
use crate::indicators::{harvey_wedge_svg_path, IndicatorState};
use crate::ocr::{reconstruct_chart_from_ocr, DetectedRect, OcrTextBox};
use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::catch_unwind;

#[derive(Deserialize)]
struct SnapRequest {
    moving: Rect,
    #[serde(default)]
    others: Vec<Rect>,
    slide_bounds: Rect,
    #[serde(default = "default_thresh")]
    threshold_pt: f64,
}
fn default_thresh() -> f64 {
    6.0
}

#[derive(Deserialize)]
struct RouteRequest {
    source: Rect,
    target: Rect,
    #[serde(default)]
    obstacles: Vec<Rect>,
    #[serde(default = "default_style")]
    style: ConnectorStyle,
    #[serde(default = "default_clearance")]
    clearance_pt: f64,
}
fn default_style() -> ConnectorStyle {
    ConnectorStyle::Orthogonal
}
fn default_clearance() -> f64 {
    12.0
}

#[derive(Deserialize)]
struct OcrRequest {
    #[serde(default)]
    ocr_boxes: Vec<OcrTextBox>,
    #[serde(default)]
    rects: Vec<DetectedRect>,
}

#[derive(Deserialize)]
struct IndicatorRequest {
    state: IndicatorState,
    #[serde(default)]
    swap: bool,
    #[serde(default = "default_segments")]
    target_segments: u8,
}
fn default_segments() -> u8 {
    4
}

#[derive(Serialize)]
struct IndicatorResponse {
    state: IndicatorState,
    tag_value: String,
    svg_wedge_path: String,
}

fn cstr_to_string(ptr: *const c_char) -> Result<String, String> {
    if ptr.is_null() {
        return Err("null input pointer".to_string());
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map(|s| s.to_string())
        .map_err(|e| format!("invalid utf-8: {e}"))
}

fn to_c_json<T: Serialize>(res: Result<T, String>) -> *mut c_char {
    let payload = match res {
        Ok(val) => serde_json::to_string(&val).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}")),
        Err(msg) => serde_json::json!({ "error": msg }).to_string(),
    };
    CString::new(payload)
        .unwrap_or_else(|_| CString::new("{\"error\":\"nul byte in output\"}").unwrap())
        .into_raw()
}

/// Frees a C string previously returned by any `cc_*_json` function.
#[no_mangle]
pub extern "C" fn cc_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn cc_snap_guides_json(input_json: *const c_char) -> *mut c_char {
    let res = catch_unwind(|| {
        let s = cstr_to_string(input_json)?;
        let req: SnapRequest = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        Ok(compute_snap_guides(&req.moving, &req.others, &req.slide_bounds, req.threshold_pt))
    })
    .unwrap_or_else(|_| Err("panic in cc_snap_guides_json".to_string()));
    to_c_json(res)
}

#[no_mangle]
pub extern "C" fn cc_route_connector_json(input_json: *const c_char) -> *mut c_char {
    let res = catch_unwind(|| {
        let s = cstr_to_string(input_json)?;
        let req: RouteRequest = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        Ok(route_connector(
            &req.source,
            &req.target,
            &req.obstacles,
            req.style,
            req.clearance_pt,
        ))
    })
    .unwrap_or_else(|_| Err("panic in cc_route_connector_json".to_string()));
    to_c_json(res)
}

#[no_mangle]
pub extern "C" fn cc_reconstruct_chart_json(input_json: *const c_char) -> *mut c_char {
    let res = catch_unwind(|| {
        let s = cstr_to_string(input_json)?;
        let req: OcrRequest = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        Ok(reconstruct_chart_from_ocr(&req.ocr_boxes, &req.rects))
    })
    .unwrap_or_else(|_| Err("panic in cc_reconstruct_chart_json".to_string()));
    to_c_json(res)
}

#[no_mangle]
pub extern "C" fn cc_indicator_cycle_json(input_json: *const c_char) -> *mut c_char {
    let res = catch_unwind(|| {
        let s = cstr_to_string(input_json)?;
        let req: IndicatorRequest = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        let next = if req.swap {
            req.state.swap_type(req.target_segments)
        } else {
            req.state.cycle()
        };
        let svg_wedge_path = match next {
            IndicatorState::HarveyBall { filled, segments } => {
                harvey_wedge_svg_path(12.0, 12.0, 10.0, filled, segments)
            }
            IndicatorState::Checkbox { .. } => String::new(),
        };
        Ok(IndicatorResponse {
            tag_value: next.to_tag_value(),
            state: next,
            svg_wedge_path,
        })
    })
    .unwrap_or_else(|_| Err("panic in cc_indicator_cycle_json".to_string()));
    to_c_json(res)
}
