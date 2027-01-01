//! Minimal safe wrapper around PowerPoint's arm64 `IDispatch` / `VARIANT` / `BSTR` ABI.

use crate::frameworks::{
    to_utf16_z, OleAutomationApi, SafeArrayCreateFn, SafeArrayCreateVectorFn, SafeArrayDestroyFn,
    SafeArrayPutElementFn,
};
use cc_office_com::HostError;
use std::cell::Cell;
#[cfg(not(test))]
use std::cell::RefCell;
#[cfg(not(test))]
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

pub const VT_EMPTY: u16 = 0;
pub const VT_NULL: u16 = 1;
pub const VT_I2: u16 = 2;
pub const VT_I4: u16 = 3;
pub const VT_R4: u16 = 4;
pub const VT_R8: u16 = 5;
pub const VT_BSTR: u16 = 8;
pub const VT_DISPATCH: u16 = 9;
pub const VT_BOOL: u16 = 11;
#[allow(dead_code)]
pub const VT_VARIANT: u16 = 12;
pub const VT_I1: u16 = 16;
pub const VT_UI1: u16 = 17;
pub const VT_UI2: u16 = 18;
pub const VT_UI4: u16 = 19;
pub const VT_I8: u16 = 20;
pub const VT_UI8: u16 = 21;
pub const VT_INT: u16 = 22;
pub const VT_UINT: u16 = 23;
pub const VT_ARRAY: u16 = 0x2000;

pub const DISPATCH_METHOD: u16 = 0x1;
pub const DISPATCH_PROPERTYGET: u16 = 0x2;
pub const DISPATCH_PROPERTYPUT: u16 = 0x4;

pub const DISPID_PROPERTYPUT: i32 = -3;
pub const LOCALE_USER_DEFAULT: u32 = 0x0400;
pub const LOCALE_ENGLISH_US: u32 = 0x0409;
/// The language of what is asked and answered. Excel is asked in English, as its own macros do.
pub static LCID: AtomicU32 = AtomicU32::new(LOCALE_USER_DEFAULT);

#[cfg(not(test))]
const DISP_E_MEMBERNOTFOUND: i32 = 0x8002_0003u32 as i32;
#[cfg(not(test))]
const DISPID_CACHE_CAP: usize = 4096;

thread_local! {
    /// How often something was written or a command given. While it stays the same, what was read is still true.
    pub static CHANGES: Cell<u64> = const { Cell::new(0) };
}

// Skipped under cfg(test): fake IDispatch mocks share static vtables with dynamically assigned dispids.
#[cfg(not(test))]
thread_local! {
    static DISPID_CACHE: RefCell<(usize, HashMap<usize, HashMap<String, i32>>)> = RefCell::new((0, HashMap::new()));
}

#[cfg(not(test))]
fn cached_dispid(vtbl_ptr: usize, name: &str) -> Option<i32> {
    DISPID_CACHE.with(|cache| cache.borrow().1.get(&vtbl_ptr)?.get(name).copied())
}

#[cfg(not(test))]
fn cache_dispid(vtbl_ptr: usize, name: &str, dispid: i32) {
    DISPID_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        if guard.0 >= DISPID_CACHE_CAP {
            guard.1.clear();
            guard.0 = 0;
        }
        let inner = guard.1.entry(vtbl_ptr).or_default();
        if inner.insert(name.to_owned(), dispid).is_none() {
            guard.0 += 1;
        }
    });
}

#[cfg(not(test))]
fn evict_dispid(vtbl_ptr: usize, name: &str) {
    DISPID_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        if let Some(inner) = guard.1.get_mut(&vtbl_ptr) {
            if inner.remove(name).is_some() {
                guard.0 = guard.0.saturating_sub(1);
            }
        }
    });
}

/// Clears cached COM DISPID lookups when the add-in unloads.
pub(crate) fn clear_dispid_cache() {
    #[cfg(not(test))]
    DISPID_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        guard.1.clear();
        guard.0 = 0;
    });
}

type SafeArrayGetDimFn = unsafe extern "C" fn(psa: *mut c_void) -> u32;
type SafeArrayGetBoundFn = unsafe extern "C" fn(psa: *mut c_void, n_dim: u32, pl_bound: *mut i32) -> i32;
type SafeArrayAccessDataFn = unsafe extern "C" fn(psa: *mut c_void, ppv_data: *mut *mut c_void) -> i32;
type SafeArrayUnaccessDataFn = unsafe extern "C" fn(psa: *mut c_void) -> i32;

struct SafeArrayReadApi {
    get_dim: SafeArrayGetDimFn,
    get_lbound: SafeArrayGetBoundFn,
    get_ubound: SafeArrayGetBoundFn,
    access_data: SafeArrayAccessDataFn,
    unaccess_data: SafeArrayUnaccessDataFn,
}

fn safe_array_read_api() -> Option<&'static SafeArrayReadApi> {
    static API: OnceLock<Option<SafeArrayReadApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let handle = crate::frameworks::dlopen(c"@rpath/OLEAutomation.framework/OLEAutomation".as_ptr(), 0x10 | 0x1);
        if handle.is_null() {
            return None;
        }
        let get_dim = crate::frameworks::dlsym(handle, c"SafeArrayGetDim".as_ptr());
        let get_lbound = crate::frameworks::dlsym(handle, c"SafeArrayGetLBound".as_ptr());
        let get_ubound = crate::frameworks::dlsym(handle, c"SafeArrayGetUBound".as_ptr());
        let access_data = crate::frameworks::dlsym(handle, c"SafeArrayAccessData".as_ptr());
        let unaccess_data = crate::frameworks::dlsym(handle, c"SafeArrayUnaccessData".as_ptr());
        if [get_dim, get_lbound, get_ubound, access_data, unaccess_data].iter().any(|p| p.is_null()) {
            return None;
        }
        Some(SafeArrayReadApi {
            get_dim: std::mem::transmute(get_dim),
            get_lbound: std::mem::transmute(get_lbound),
            get_ubound: std::mem::transmute(get_ubound),
            access_data: std::mem::transmute(access_data),
            unaccess_data: std::mem::transmute(unaccess_data),
        })
    })
    .as_ref()
}

/// Reads a borrowed `VT_BSTR` `RawVariant` without taking ownership or calling `VariantClear`.
pub fn raw_bstr_string(raw: RawVariant, ops: VariantOps) -> Option<String> {
    if raw.vt != VT_BSTR {
        return None;
    }
    let bstr = raw.data[0] as usize as *mut u16;
    if bstr.is_null() {
        return Some(String::new());
    }
    unsafe {
        let len = (ops.sys_string_len)(bstr) as usize;
        let slice = std::slice::from_raw_parts(bstr, len);
        Some(String::from_utf16_lossy(slice))
    }
}

/// IID_IDispatch = {00020400-0000-0000-C000-000000000046}
pub const IID_IDISPATCH: [u8; 16] = [
    0x00, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

/// Verified 24-byte arm64 OLE `VARIANT` layout matching PowerPoint's `OLEAutomation.framework`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawVariant {
    pub vt: u16,
    pub w_reserved1: u16,
    pub w_reserved2: u16,
    pub w_reserved3: u16,
    pub data: [u64; 2],
}

impl Default for RawVariant {
    fn default() -> Self {
        Self {
            vt: VT_EMPTY,
            w_reserved1: 0,
            w_reserved2: 0,
            w_reserved3: 0,
            data: [0, 0],
        }
    }
}

#[repr(C)]
pub struct DispParams {
    pub rgvarg: *mut RawVariant,
    pub rgdispid_named_args: *mut i32,
    pub c_args: u32,
    pub c_named_args: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct ExcepInfo {
    pub w_code: u16,
    pub w_reserved: u16,
    pub bstr_source: *mut u16,
    pub bstr_description: *mut u16,
    pub bstr_help_file: *mut u16,
    pub dw_help_context: u32,
    pub pv_reserved: *mut c_void,
    pub pfn_deferred_fill_in: *mut c_void,
    pub scode: i32,
}

#[repr(C)]
pub struct IDispatchVtbl {
    pub query_interface:
        unsafe extern "C" fn(this: *mut c_void, riid: *const [u8; 16], ppv: *mut *mut c_void) -> i32,
    pub add_ref: unsafe extern "C" fn(this: *mut c_void) -> u32,
    pub release: unsafe extern "C" fn(this: *mut c_void) -> u32,
    pub get_type_info_count: unsafe extern "C" fn(this: *mut c_void, pctinfo: *mut u32) -> i32,
    pub get_type_info: unsafe extern "C" fn(
        this: *mut c_void,
        i_tinfo: u32,
        lcid: u32,
        pp_tinfo: *mut *mut c_void,
    ) -> i32,
    pub get_ids_of_names: unsafe extern "C" fn(
        this: *mut c_void,
        riid: *const [u8; 16],
        rgsz_names: *const *const u16,
        c_names: u32,
        lcid: u32,
        rg_dispid: *mut i32,
    ) -> i32,
    pub invoke: unsafe extern "C" fn(
        this: *mut c_void,
        dispid_member: i32,
        riid: *const [u8; 16],
        lcid: u32,
        w_flags: u16,
        p_disp_params: *mut DispParams,
        p_var_result: *mut RawVariant,
        p_excep_info: *mut ExcepInfo,
        pu_arg_err: *mut u32,
    ) -> i32,
}

/// Converts canonical `0x00RRGGBB` into PowerPoint OLE `COLORREF` (`0x00BBGGRR`).
pub fn rgb_to_ole_color(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (b << 16) | (g << 8) | r
}

/// Converts PowerPoint OLE `COLORREF` (`0x00BBGGRR`) into canonical `0x00RRGGBB`.
pub fn ole_color_to_rgb(ole: u32) -> u32 {
    let b = (ole >> 16) & 0xFF;
    let g = (ole >> 8) & 0xFF;
    let r = ole & 0xFF;
    (r << 16) | (g << 8) | b
}

#[derive(Clone, Copy)]
pub struct VariantOps {
    pub sys_alloc_string_len: unsafe extern "C" fn(*const u16, u32) -> *mut u16,
    pub sys_free_string: unsafe extern "C" fn(*mut u16),
    pub sys_string_len: unsafe extern "C" fn(*mut u16) -> u32,
    pub variant_clear: unsafe extern "C" fn(*mut c_void) -> i32,
    pub safe_array_create_vector: Option<SafeArrayCreateVectorFn>,
    pub safe_array_create: Option<SafeArrayCreateFn>,
    pub safe_array_put_element: Option<SafeArrayPutElementFn>,
    pub safe_array_destroy: Option<SafeArrayDestroyFn>,
}

impl From<OleAutomationApi> for VariantOps {
    fn from(api: OleAutomationApi) -> Self {
        Self {
            sys_alloc_string_len: api.sys_alloc_string_len,
            sys_free_string: api.sys_free_string,
            sys_string_len: api.sys_string_len,
            variant_clear: api.variant_clear,
            safe_array_create_vector: api.safe_array_create_vector,
            safe_array_create: api.safe_array_create,
            safe_array_put_element: api.safe_array_put_element,
            safe_array_destroy: api.safe_array_destroy,
        }
    }
}

pub struct ComVariant {
    raw: RawVariant,
    ops: VariantOps,
}

#[allow(dead_code)]
impl ComVariant {
    pub fn empty(ops: VariantOps) -> Self {
        Self {
            raw: RawVariant::default(),
            ops,
        }
    }

    pub fn from_i32(val: i32, ops: VariantOps) -> Self {
        let mut raw = RawVariant::default();
        raw.vt = VT_I4;
        raw.data[0] = (val as u32) as u64;
        Self { raw, ops }
    }

    pub fn from_u32(val: u32, ops: VariantOps) -> Self {
        Self::from_i32(val as i32, ops)
    }

    pub fn from_f32(val: f32, ops: VariantOps) -> Self {
        let mut raw = RawVariant::default();
        raw.vt = VT_R4;
        raw.data[0] = val.to_bits() as u64;
        Self { raw, ops }
    }

    pub fn from_f64(val: f64, ops: VariantOps) -> Self {
        let mut raw = RawVariant::default();
        raw.vt = VT_R8;
        raw.data[0] = val.to_bits();
        Self { raw, ops }
    }

    pub fn from_bool(val: bool, ops: VariantOps) -> Self {
        let mut raw = RawVariant::default();
        raw.vt = VT_BOOL;
        raw.data[0] = if val { 0xFFFF } else { 0 };
        Self { raw, ops }
    }

    pub fn from_dispatch(val: &ComDispatch) -> Self {
        // Dropping the variant releases it again.
        unsafe { (val.vtbl().add_ref)(val.ptr) };
        let mut raw = RawVariant::default();
        raw.vt = VT_DISPATCH;
        raw.data[0] = val.ptr as usize as u64;
        Self { raw, ops: val.ops }
    }

    pub fn from_str(val: &str, ops: VariantOps) -> Self {
        let units: Vec<u16> = val.encode_utf16().collect();
        let bstr = unsafe { (ops.sys_alloc_string_len)(units.as_ptr(), units.len() as u32) };
        let mut raw = RawVariant::default();
        raw.vt = VT_BSTR;
        raw.data[0] = bstr as usize as u64;
        Self { raw, ops }
    }

    pub fn from_f64_array(vals: &[f64], ops: VariantOps) -> Option<Self> {
        let create = ops.safe_array_create_vector?;
        let put = ops.safe_array_put_element?;
        let destroy = ops.safe_array_destroy?;
        unsafe {
            let psa = create(VT_R8, 1, vals.len() as u32);
            if psa.is_null() {
                return None;
            }
            for (i, &v) in vals.iter().enumerate() {
                let idx = (i + 1) as i32;
                let hr = put(psa, &idx, &v as *const f64 as *const c_void);
                if hr < 0 {
                    let _ = destroy(psa);
                    return None;
                }
            }
            let mut raw = RawVariant::default();
            raw.vt = VT_ARRAY | VT_R8;
            raw.data[0] = psa as usize as u64;
            Some(Self { raw, ops })
        }
    }

    /// A table with x and y of each point, as `AddPolyline` takes it.
    pub fn from_points(points: &[(f64, f64)], ops: VariantOps) -> Option<Self> {
        let (create, put, destroy) = (ops.safe_array_create?, ops.safe_array_put_element?, ops.safe_array_destroy?);
        let psa = unsafe { create(VT_R4, 2, [[points.len() as u32, 1], [2, 1]].as_ptr()) };
        if psa.is_null() {
            return None;
        }
        for (row, (x, y)) in (1..).zip(points) {
            for (col, v) in [(1, *x as f32), (2, *y as f32)] {
                let at: [i32; 2] = [row, col];
                if unsafe { put(psa, at.as_ptr(), &v as *const f32 as *const c_void) } < 0 {
                    unsafe { destroy(psa) };
                    return None;
                }
            }
        }
        let mut raw = RawVariant::default();
        raw.vt = VT_ARRAY | VT_R4;
        raw.data[0] = psa as usize as u64;
        // From here on `drop` frees it.
        Some(Self { raw, ops })
    }

    pub fn from_str_array(vals: &[String], ops: VariantOps) -> Option<Self> {
        let create = ops.safe_array_create_vector?;
        let put = ops.safe_array_put_element?;
        let destroy = ops.safe_array_destroy?;
        unsafe {
            let psa = create(VT_BSTR, 1, vals.len() as u32);
            if psa.is_null() {
                return None;
            }
            for (i, s) in vals.iter().enumerate() {
                let units: Vec<u16> = s.encode_utf16().collect();
                let bstr = (ops.sys_alloc_string_len)(units.as_ptr(), units.len() as u32);
                let idx = (i + 1) as i32;
                let hr = put(psa, &idx, bstr as *const c_void);
                (ops.sys_free_string)(bstr);
                if hr < 0 {
                    let _ = destroy(psa);
                    return None;
                }
            }
            let mut raw = RawVariant::default();
            raw.vt = VT_ARRAY | VT_BSTR;
            raw.data[0] = psa as usize as u64;
            Some(Self { raw, ops })
        }
    }

    pub fn as_raw(&self) -> RawVariant {
        self.raw
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self.raw.vt {
            VT_I2 => Some((self.raw.data[0] as u16 as i16) as i32),
            VT_I4 | VT_INT => Some(self.raw.data[0] as u32 as i32),
            VT_I1 => Some((self.raw.data[0] as u8 as i8) as i32),
            VT_UI1 => Some((self.raw.data[0] as u8) as i32),
            VT_UI2 => Some((self.raw.data[0] as u16) as i32),
            VT_UI4 | VT_UINT => Some(self.raw.data[0] as u32 as i32),
            VT_I8 | VT_UI8 => Some(self.raw.data[0] as i64 as i32),
            VT_R4 => Some(f32::from_bits(self.raw.data[0] as u32) as i32),
            VT_R8 => Some(f64::from_bits(self.raw.data[0]) as i32),
            VT_BOOL => Some(if (self.raw.data[0] as u16) != 0 { -1 } else { 0 }),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self.raw.vt {
            VT_I4 | VT_UI4 | VT_INT | VT_UINT => Some(self.raw.data[0] as u32),
            VT_I8 | VT_UI8 => Some(self.raw.data[0] as u32),
            VT_R8 => Some(f64::from_bits(self.raw.data[0]) as u32),
            _ => self.as_i32().map(|v| v as u32),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self.raw.vt {
            VT_R4 => Some(f32::from_bits(self.raw.data[0] as u32) as f64),
            VT_R8 => Some(f64::from_bits(self.raw.data[0])),
            VT_UI1 => Some((self.raw.data[0] as u8) as f64),
            VT_UI4 | VT_UINT => Some((self.raw.data[0] as u32) as f64),
            VT_I8 => Some((self.raw.data[0] as i64) as f64),
            VT_UI8 => Some(self.raw.data[0] as f64),
            VT_I1 | VT_I2 | VT_I4 | VT_INT | VT_UI2 => self.as_i32().map(|v| v as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.raw.vt {
            VT_BOOL => Some((self.raw.data[0] as u16) != 0),
            VT_I2 | VT_I4 | VT_INT | VT_UI4 => Some(self.as_i32().unwrap_or(0) != 0),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<String> {
        raw_bstr_string(self.raw, self.ops)
    }

    /// Gives temporary read-only access to the column-major `RawVariant` slice of a 2D `VT_ARRAY | VT_VARIANT`.
    /// Element `(r, c)` (0-based) sits at index `c * rows + r`.
    pub fn with_variant_matrix<R>(&self, f: impl FnOnce(usize, usize, &[RawVariant], VariantOps) -> R) -> Option<R> {
        if self.raw.vt != (VT_ARRAY | VT_VARIANT) {
            return None;
        }
        let psa = self.raw.data[0] as usize as *mut c_void;
        if psa.is_null() {
            return None;
        }
        let api = safe_array_read_api()?;
        unsafe {
            if (api.get_dim)(psa) != 2 {
                return None;
            }
            let (mut rlo, mut rhi, mut clo, mut chi) = (0i32, 0i32, 0i32, 0i32);
            if (api.get_lbound)(psa, 1, &mut rlo) < 0
                || (api.get_ubound)(psa, 1, &mut rhi) < 0
                || (api.get_lbound)(psa, 2, &mut clo) < 0
                || (api.get_ubound)(psa, 2, &mut chi) < 0
            {
                return None;
            }
            let rows = i64::from(rhi) - i64::from(rlo) + 1;
            let cols = i64::from(chi) - i64::from(clo) + 1;
            if rows <= 0 || cols <= 0 {
                return None;
            }
            let total = usize::try_from(rows.checked_mul(cols)?).ok()?;
            let mut data: *mut c_void = ptr::null_mut();
            if (api.access_data)(psa, &mut data) < 0 || data.is_null() {
                return None;
            }
            struct UnaccessGuard {
                psa: *mut c_void,
                unaccess: SafeArrayUnaccessDataFn,
            }
            impl Drop for UnaccessGuard {
                fn drop(&mut self) {
                    unsafe {
                        let _ = (self.unaccess)(self.psa);
                    }
                }
            }
            let _guard = UnaccessGuard { psa, unaccess: api.unaccess_data };
            let slice = std::slice::from_raw_parts(data as *const RawVariant, total);
            Some(f(rows as usize, cols as usize, slice, self.ops))
        }
    }

    pub fn into_dispatch(mut self) -> Option<ComDispatch> {
        if self.raw.vt != VT_DISPATCH {
            return None;
        }
        let ptr = self.raw.data[0] as usize as *mut c_void;
        if ptr.is_null() {
            return None;
        }
        // Transfer ownership without VariantClear calling Release.
        self.raw.vt = VT_EMPTY;
        self.raw.data = [0, 0];
        Some(ComDispatch {
            ptr,
            ops: self.ops,
        })
    }
}

impl Drop for ComVariant {
    fn drop(&mut self) {
        if self.raw.vt != VT_EMPTY && self.raw.vt != VT_NULL {
            unsafe {
                let _ = (self.ops.variant_clear)(&mut self.raw as *mut RawVariant as *mut c_void);
            }
            self.raw.vt = VT_EMPTY;
            self.raw.data = [0, 0];
        }
    }
}

pub struct ComDispatch {
    ptr: *mut c_void,
    ops: VariantOps,
}

// PowerPoint macOS COM automation runs strictly on the main AppKit thread; callers serialize access.
unsafe impl Send for ComDispatch {}
unsafe impl Sync for ComDispatch {}

#[allow(dead_code)]
impl ComDispatch {
    /// Acquires an owned `IDispatch` reference via `QueryInterface(IID_IDispatch)`.
    /// Required when VBA passes `ByVal obj As Object` because VBA releases its borrowed ref on return.
    pub unsafe fn acquire_from_borrowed(raw_obj: *mut c_void, ops: VariantOps) -> Result<Self, HostError> {
        if raw_obj.is_null() {
            return Err(HostError::NotConnected);
        }
        let vtbl = *(raw_obj as *const *const IDispatchVtbl);
        if vtbl.is_null() {
            return Err(HostError::NotConnected);
        }
        let mut owned: *mut c_void = ptr::null_mut();
        let hr = ((*vtbl).query_interface)(raw_obj, &IID_IDISPATCH, &mut owned);
        if hr < 0 || owned.is_null() {
            // Fall back to AddRef if caller already passed an IDispatch without QI match.
            let _ = ((*vtbl).add_ref)(raw_obj);
            return Ok(Self { ptr: raw_obj, ops });
        }
        Ok(Self { ptr: owned, ops })
    }

    pub fn ops(&self) -> VariantOps {
        self.ops
    }

    pub fn raw_ptr(&self) -> *mut c_void {
        self.ptr
    }

    fn vtbl(&self) -> &IDispatchVtbl {
        unsafe { &*(*(self.ptr as *const *const IDispatchVtbl)) }
    }

    fn vtbl_ptr(&self) -> usize {
        unsafe { *(self.ptr as *const usize) }
    }

    fn dispid_of_uncached(&self, name: &str) -> Result<i32, HostError> {
        let name_w = to_utf16_z(name);
        let names = [name_w.as_ptr()];
        let mut dispid: i32 = 0;
        let null_iid = [0u8; 16];
        let hr = unsafe {
            (self.vtbl().get_ids_of_names)(
                self.ptr,
                &null_iid,
                names.as_ptr(),
                1,
                LCID.load(Ordering::Relaxed),
                &mut dispid,
            )
        };
        if hr < 0 {
            return Err(HostError::ComFailure {
                operation: format!("GetIDsOfNames({name})"),
                hresult: hr,
            });
        }
        Ok(dispid)
    }

    pub fn dispid_of(&self, name: &str) -> Result<i32, HostError> {
        #[cfg(not(test))]
        {
            let vtbl = self.vtbl_ptr();
            if let Some(id) = cached_dispid(vtbl, name) {
                return Ok(id);
            }
            let id = self.dispid_of_uncached(name)?;
            cache_dispid(vtbl, name, id);
            return Ok(id);
        }
        #[cfg(test)]
        self.dispid_of_uncached(name)
    }

    fn invoke_raw(
        &self,
        name: &str,
        flags: u16,
        args: &[ComVariant],
        is_put: bool,
    ) -> Result<ComVariant, HostError> {
        #[cfg(not(test))]
        let (vtbl, dispid, was_cached) = {
            let vtbl = self.vtbl_ptr();
            match cached_dispid(vtbl, name) {
                Some(id) => (vtbl, id, true),
                None => {
                    let id = self.dispid_of_uncached(name)?;
                    cache_dispid(vtbl, name, id);
                    (vtbl, id, false)
                }
            }
        };
        #[cfg(test)]
        let (dispid, was_cached) = (self.dispid_of_uncached(name)?, false);
        if flags & DISPATCH_PROPERTYGET == 0 {
            CHANGES.set(CHANGES.get() + 1);
        }
        let res = self.invoke_with_dispid(dispid, name, flags, args, is_put);
        #[cfg(not(test))]
        if let Err(HostError::ComFailure { hresult, .. }) = &res {
            if was_cached && *hresult == DISP_E_MEMBERNOTFOUND {
                evict_dispid(vtbl, name);
                let fresh = self.dispid_of_uncached(name)?;
                cache_dispid(vtbl, name, fresh);
                return self.invoke_with_dispid(fresh, name, flags, args, is_put);
            }
        }
        #[cfg(test)]
        let _ = was_cached;
        res
    }

    fn invoke_with_dispid(
        &self,
        dispid: i32,
        name: &str,
        flags: u16,
        args: &[ComVariant],
        is_put: bool,
    ) -> Result<ComVariant, HostError> {
        // OLE IDispatch requires arguments in reverse order.
        let mut raw_args: Vec<RawVariant> = args.iter().rev().map(ComVariant::as_raw).collect();
        let mut named_put = DISPID_PROPERTYPUT;
        let mut params = DispParams {
            rgvarg: if raw_args.is_empty() {
                ptr::null_mut()
            } else {
                raw_args.as_mut_ptr()
            },
            rgdispid_named_args: if is_put { &mut named_put } else { ptr::null_mut() },
            c_args: raw_args.len() as u32,
            c_named_args: if is_put { 1 } else { 0 },
        };
        let mut result = ComVariant::empty(self.ops);
        let mut excep = ExcepInfo::default();
        let mut arg_err: u32 = 0;
        let null_iid = [0u8; 16];
        let hr = unsafe {
            (self.vtbl().invoke)(
                self.ptr,
                dispid,
                &null_iid,
                LCID.load(Ordering::Relaxed),
                flags,
                &mut params,
                if is_put { ptr::null_mut() } else { &mut result.raw },
                &mut excep,
                &mut arg_err,
            )
        };
        let why = if excep.bstr_description.is_null() {
            String::new()
        } else {
            let len = unsafe { (self.ops.sys_string_len)(excep.bstr_description) } as usize;
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(excep.bstr_description, len) })
        };
        // Free any BSTRs returned in ExcepInfo.
        unsafe {
            if !excep.bstr_source.is_null() {
                (self.ops.sys_free_string)(excep.bstr_source);
            }
            if !excep.bstr_description.is_null() {
                (self.ops.sys_free_string)(excep.bstr_description);
            }
            if !excep.bstr_help_file.is_null() {
                (self.ops.sys_free_string)(excep.bstr_help_file);
            }
        }
        if hr < 0 {
            return Err(HostError::ComFailure {
                operation: if why.is_empty() { format!("Invoke({name})") } else { format!("Invoke({name}): {why}") },
                hresult: hr,
            });
        }
        Ok(result)
    }

    pub fn get_prop(&self, name: &str) -> Result<ComVariant, HostError> {
        self.invoke_raw(name, DISPATCH_PROPERTYGET, &[], false)
    }

    pub fn get_dispatch(&self, name: &str) -> Result<ComDispatch, HostError> {
        let v = self.get_prop(name)?;
        v.into_dispatch().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected IDispatch"),
            hresult: -2147352571,
        })
    }

    pub fn get_f64(&self, name: &str) -> Result<f64, HostError> {
        let v = self.get_prop(name)?;
        v.as_f64().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected numeric"),
            hresult: -2147352571,
        })
    }

    pub fn get_i32(&self, name: &str) -> Result<i32, HostError> {
        let v = self.get_prop(name)?;
        v.as_i32().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected integer"),
            hresult: -2147352571,
        })
    }

    pub fn get_u32(&self, name: &str) -> Result<u32, HostError> {
        let v = self.get_prop(name)?;
        v.as_u32().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected u32"),
            hresult: -2147352571,
        })
    }

    pub fn get_bool(&self, name: &str) -> Result<bool, HostError> {
        let v = self.get_prop(name)?;
        v.as_bool().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected bool"),
            hresult: -2147352571,
        })
    }

    pub fn get_string(&self, name: &str) -> Result<String, HostError> {
        let v = self.get_prop(name)?;
        v.as_string().ok_or_else(|| HostError::ComFailure {
            operation: format!("{name} expected BSTR"),
            hresult: -2147352571,
        })
    }

    pub fn put_prop(&self, name: &str, value: ComVariant) -> Result<(), HostError> {
        let _ = self.invoke_raw(name, DISPATCH_PROPERTYPUT, &[value], true)?;
        Ok(())
    }

    /// Writes one entry of a numbered collection, like `Adjustments.Item(1) = value`.
    pub fn put_item(&self, idx: i32, value: ComVariant) -> Result<(), HostError> {
        self.invoke_raw("Item", DISPATCH_PROPERTYPUT, &[ComVariant::from_i32(idx, self.ops), value], true).map(|_| ())
    }

    pub fn call_method(&self, name: &str, args: &[ComVariant]) -> Result<ComVariant, HostError> {
        self.invoke_raw(name, DISPATCH_METHOD, args, false)
    }

    pub fn call_get_with_args(&self, name: &str, args: &[ComVariant]) -> Result<ComVariant, HostError> {
        self.invoke_raw(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, args, false)
    }
}

impl Clone for ComDispatch {
    fn clone(&self) -> Self {
        unsafe {
            let _ = (self.vtbl().add_ref)(self.ptr);
        }
        Self {
            ptr: self.ptr,
            ops: self.ops,
        }
    }
}

impl Drop for ComDispatch {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let _ = (self.vtbl().release)(self.ptr);
            }
            self.ptr = ptr::null_mut();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn rgb_and_ole_colorref_round_trip() {
        assert_eq!(rgb_to_ole_color(0x1B365D), 0x5D361B);
        assert_eq!(rgb_to_ole_color(0x00A896), 0x96A800);
        assert_eq!(rgb_to_ole_color(0xFF0000), 0x0000FF);
        assert_eq!(ole_color_to_rgb(rgb_to_ole_color(0xD97706)), 0xD97706);
        assert_eq!(ole_color_to_rgb(rgb_to_ole_color(0x1B365D)), 0x1B365D);
    }

    #[test]
    fn variant_size_is_24_bytes_on_64bit() {
        assert_eq!(std::mem::size_of::<RawVariant>(), 24);
    }

    pub(crate) unsafe extern "C" fn mock_alloc_bstr(pch: *const u16, cch: u32) -> *mut u16 {
        let mut buf = Vec::with_capacity(cch as usize + 3);
        let byte_len = cch * 2;
        buf.push((byte_len & 0xFFFF) as u16);
        buf.push((byte_len >> 16) as u16);
        let slice = std::slice::from_raw_parts(pch, cch as usize);
        buf.extend_from_slice(slice);
        buf.push(0);
        let boxed = buf.into_boxed_slice();
        let raw = Box::into_raw(boxed) as *mut u16;
        raw.add(2)
    }

    pub(crate) unsafe extern "C" fn mock_free_bstr(bstr: *mut u16) {
        if bstr.is_null() {
            return;
        }
        let len_u16 = mock_bstr_len(bstr) as usize;
        let base = bstr.sub(2);
        let slice = std::ptr::slice_from_raw_parts_mut(base, len_u16 + 3);
        drop(Box::from_raw(slice));
    }

    pub(crate) unsafe extern "C" fn mock_bstr_len(bstr: *mut u16) -> u32 {
        if bstr.is_null() {
            return 0;
        }
        let lo = *bstr.sub(2) as u32;
        let hi = *bstr.sub(1) as u32;
        ((hi << 16) | lo) / 2
    }

    pub(crate) unsafe extern "C" fn mock_variant_clear(pvarg: *mut c_void) -> i32 {
        let v = &mut *(pvarg as *mut RawVariant);
        if v.vt == VT_BSTR && v.data[0] != 0 {
            mock_free_bstr(v.data[0] as usize as *mut u16);
        }
        v.vt = VT_EMPTY;
        v.data = [0, 0];
        0
    }

    #[repr(C)]
    struct MockObj {
        vtbl: *const IDispatchVtbl,
        ref_count: u32,
        last_args: RefCell<Vec<i32>>,
        last_named_put: RefCell<Option<i32>>,
        last_flags: RefCell<u16>,
    }

    unsafe extern "C" fn mock_qi(this: *mut c_void, riid: *const [u8; 16], ppv: *mut *mut c_void) -> i32 {
        if *riid == IID_IDISPATCH {
            mock_add_ref(this);
            *ppv = this;
            0
        } else {
            -2147467262
        }
    }

    unsafe extern "C" fn mock_add_ref(this: *mut c_void) -> u32 {
        let obj = &mut *(this as *mut MockObj);
        obj.ref_count += 1;
        obj.ref_count
    }

    unsafe extern "C" fn mock_release(this: *mut c_void) -> u32 {
        let obj = &mut *(this as *mut MockObj);
        obj.ref_count -= 1;
        obj.ref_count
    }

    unsafe extern "C" fn mock_type_info_count(_: *mut c_void, pct: *mut u32) -> i32 {
        *pct = 0;
        0
    }

    unsafe extern "C" fn mock_type_info(_: *mut c_void, _: u32, _: u32, _: *mut *mut c_void) -> i32 {
        -2147467263
    }

    unsafe extern "C" fn mock_get_ids(_: *mut c_void, _: *const [u8; 16], _: *const *const u16, _: u32, _: u32, rg: *mut i32) -> i32 {
        *rg = 42;
        0
    }

    unsafe extern "C" fn mock_invoke(
        this: *mut c_void,
        _dispid: i32,
        _: *const [u8; 16],
        _: u32,
        w_flags: u16,
        params: *mut DispParams,
        result: *mut RawVariant,
        _: *mut ExcepInfo,
        _: *mut u32,
    ) -> i32 {
        let obj = &*(this as *const MockObj);
        *obj.last_flags.borrow_mut() = w_flags;
        let p = &*params;
        let mut recorded = Vec::new();
        for i in 0..p.c_args as usize {
            let v = &*p.rgvarg.add(i);
            if v.vt == VT_I4 {
                recorded.push(v.data[0] as u32 as i32);
            }
        }
        *obj.last_args.borrow_mut() = recorded;
        if p.c_named_args == 1 && !p.rgdispid_named_args.is_null() {
            *obj.last_named_put.borrow_mut() = Some(*p.rgdispid_named_args);
        } else {
            *obj.last_named_put.borrow_mut() = None;
        }
        if !result.is_null() {
            let s: Vec<u16> = "ok".encode_utf16().collect();
            (*result).vt = VT_BSTR;
            (*result).data[0] = mock_alloc_bstr(s.as_ptr(), s.len() as u32) as usize as u64;
        }
        0
    }

    #[test]
    fn mock_dispatch_reverses_args_sets_propertyput_and_tracks_refs() {
        static VTBL: IDispatchVtbl = IDispatchVtbl {
            query_interface: mock_qi,
            add_ref: mock_add_ref,
            release: mock_release,
            get_type_info_count: mock_type_info_count,
            get_type_info: mock_type_info,
            get_ids_of_names: mock_get_ids,
            invoke: mock_invoke,
        };
        let ops = VariantOps {
            sys_alloc_string_len: mock_alloc_bstr,
            sys_free_string: mock_free_bstr,
            sys_string_len: mock_bstr_len,
            variant_clear: mock_variant_clear,
            safe_array_create_vector: None,
            safe_array_create: None,
            safe_array_put_element: None,
            safe_array_destroy: None,
        };
        let mut obj = MockObj {
            vtbl: &VTBL,
            ref_count: 1,
            last_args: RefCell::new(Vec::new()),
            last_named_put: RefCell::new(None),
            last_flags: RefCell::new(0),
        };
        {
            let disp = unsafe {
                ComDispatch::acquire_from_borrowed(&mut obj as *mut MockObj as *mut c_void, ops)
                    .unwrap()
            };
            assert_eq!(obj.ref_count, 2);

            let res = disp
                .call_method(
                    "Add",
                    &[ComVariant::from_i32(10, ops), ComVariant::from_i32(20, ops)],
                )
                .unwrap();
            assert_eq!(res.as_string().as_deref(), Some("ok"));
            assert_eq!(*obj.last_args.borrow(), vec![20, 10]);
            assert_eq!(*obj.last_named_put.borrow(), None);

            disp.put_prop("RGB", ComVariant::from_u32(0x5D361B, ops)).unwrap();
            assert_eq!(*obj.last_flags.borrow(), DISPATCH_PROPERTYPUT);
            assert_eq!(*obj.last_named_put.borrow(), Some(DISPID_PROPERTYPUT));
            assert_eq!(*obj.last_args.borrow(), vec![0x5D361B]);
        }
        assert_eq!(obj.ref_count, 1);
    }

    #[test]
    fn unsigned_and_64bit_variants_convert_without_truncation() {
        let ops = VariantOps {
            sys_alloc_string_len: mock_alloc_bstr,
            sys_free_string: mock_free_bstr,
            sys_string_len: mock_bstr_len,
            variant_clear: mock_variant_clear,
            safe_array_create_vector: None,
            safe_array_create: None,
            safe_array_put_element: None,
            safe_array_destroy: None,
        };
        let make = |vt: u16, bits: u64| ComVariant {
            raw: RawVariant { vt, data: [bits, 0], ..Default::default() },
            ops,
        };

        let ui1 = make(VT_UI1, 200);
        assert_eq!(ui1.as_i32(), Some(200));
        assert_eq!(ui1.as_f64(), Some(200.0));

        let i1 = make(VT_I1, u64::from((-56i8) as u8));
        assert_eq!(i1.as_i32(), Some(-56));
        assert_eq!(i1.as_f64(), Some(-56.0));

        let ui4 = make(VT_UI4, 3_000_000_000);
        assert_eq!(ui4.as_f64(), Some(3_000_000_000.0));

        let i8 = make(VT_I8, 5_000_000_000i64 as u64);
        assert_eq!(i8.as_f64(), Some(5_000_000_000.0));

        let ui8 = make(VT_UI8, 5_000_000_000);
        assert_eq!(ui8.as_f64(), Some(5_000_000_000.0));
    }
}
