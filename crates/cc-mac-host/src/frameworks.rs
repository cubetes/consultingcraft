//! Dynamic resolution of PowerPoint's embedded COM/OLE frameworks and type libraries.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

#[cfg(unix)]
const RTLD_LAZY: c_int = 0x1;
#[cfg(unix)]
const RTLD_LOCAL: c_int = 0x4;
#[cfg(unix)]
const RTLD_NOLOAD: c_int = 0x10;

#[cfg(unix)]
#[repr(C)]
pub struct DlInfo {
    pub dli_fname: *const c_char,
    pub dli_fbase: *mut c_void,
    pub dli_sname: *const c_char,
    pub dli_saddr: *mut c_void,
}

#[cfg(unix)]
extern "C" {
    pub fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    pub fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
}

pub type LoadTypeLibFn = unsafe extern "C" fn(sz_file: *const u16, pptlib: *mut *mut c_void) -> i32;
pub type SysAllocStringFn = unsafe extern "C" fn(psz: *const u16) -> *mut u16;
pub type SysAllocStringLenFn = unsafe extern "C" fn(pch: *const u16, cch: u32) -> *mut u16;
pub type SysFreeStringFn = unsafe extern "C" fn(bstr: *mut u16);
pub type SysStringLenFn = unsafe extern "C" fn(bstr: *mut u16) -> u32;
pub type VariantInitFn = unsafe extern "C" fn(pvarg: *mut c_void);
pub type VariantClearFn = unsafe extern "C" fn(pvarg: *mut c_void) -> i32;
pub type SafeArrayCreateVectorFn =
    unsafe extern "C" fn(vt: u16, l_lbound: i32, c_elements: u32) -> *mut c_void;
/// The kind of its values, how many dimensions, and for each its length and first index.
pub type SafeArrayCreateFn = unsafe extern "C" fn(vt: u16, dims: u32, bounds: *const [u32; 2]) -> *mut c_void;
pub type SafeArrayPutElementFn =
    unsafe extern "C" fn(psa: *mut c_void, rg_indices: *const i32, pv: *const c_void) -> i32;
pub type SafeArrayDestroyFn = unsafe extern "C" fn(psa: *mut c_void) -> i32;

pub type CoInitializeExFn = unsafe extern "C" fn(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
pub type CoCreateGuidFn = unsafe extern "C" fn(pguid: *mut [u8; 16]) -> i32;
pub type CoTaskMemFreeFn = unsafe extern "C" fn(pv: *mut c_void);

pub type CreateILockBytesOnHGlobalFn =
    unsafe extern "C" fn(h_global: *mut c_void, f_delete_on_release: i32, pplkbyt: *mut *mut c_void) -> i32;
pub type StgCreateDocfileOnILockBytesFn =
    unsafe extern "C" fn(plkbyt: *mut c_void, grf_mode: u32, reserved: u32, ppstg: *mut *mut c_void) -> i32;

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct OleAutomationApi {
    pub load_type_lib: LoadTypeLibFn,
    pub sys_alloc_string: SysAllocStringFn,
    pub sys_alloc_string_len: SysAllocStringLenFn,
    pub sys_free_string: SysFreeStringFn,
    pub sys_string_len: SysStringLenFn,
    pub variant_init: VariantInitFn,
    pub variant_clear: VariantClearFn,
    pub safe_array_create_vector: Option<SafeArrayCreateVectorFn>,
    pub safe_array_create: Option<SafeArrayCreateFn>,
    pub safe_array_put_element: Option<SafeArrayPutElementFn>,
    pub safe_array_destroy: Option<SafeArrayDestroyFn>,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct ComBaseApi {
    pub co_initialize_ex: Option<CoInitializeExFn>,
    pub co_create_guid: Option<CoCreateGuidFn>,
    pub co_task_mem_free: Option<CoTaskMemFreeFn>,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct OleApi {
    pub create_ilock_bytes_on_hglobal: Option<CreateILockBytesOnHGlobalFn>,
    pub stg_create_docfile_on_ilock_bytes: Option<StgCreateDocfileOnILockBytesFn>,
}

pub struct LoadedTypeLib {
    pub name: String,
    pub ptr: *mut c_void,
    pub type_info_count: u32,
}

// TypeLib interfaces are read-only metadata loaded inside PowerPoint's main process.
unsafe impl Send for LoadedTypeLib {}
unsafe impl Sync for LoadedTypeLib {}

impl Drop for LoadedTypeLib {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let vtbl = *(self.ptr as *const *const usize);
                let release: extern "C" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
                release(self.ptr);
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

#[allow(dead_code)]
pub struct PowerPointFrameworks {
    pub loaded_names: Vec<String>,
    pub com_base: Option<ComBaseApi>,
    pub ole: Option<OleApi>,
    pub ole_auto: Option<OleAutomationApi>,
    pub type_libs: Vec<LoadedTypeLib>,
}

unsafe impl Send for PowerPointFrameworks {}
unsafe impl Sync for PowerPointFrameworks {}

#[cfg(target_os = "macos")]
mod cf_bundle {
    use std::ffi::{c_char, c_void, CStr};
    use std::path::PathBuf;

    type CFBundleRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFURLRef = *const c_void;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFBundleGetMainBundle() -> CFBundleRef;
        fn CFBundleGetIdentifier(bundle: CFBundleRef) -> CFStringRef;
        fn CFBundleCopyBundleURL(bundle: CFBundleRef) -> CFURLRef;
        fn CFURLGetFileSystemRepresentation(
            url: CFURLRef,
            resolve_against_base: u8,
            buffer: *mut u8,
            max_buf_len: isize,
        ) -> u8;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    pub fn main_bundle_identifier() -> Option<String> {
        unsafe {
            let bundle = CFBundleGetMainBundle();
            if bundle.is_null() {
                return None;
            }
            let ident = CFBundleGetIdentifier(bundle);
            if ident.is_null() {
                return None;
            }
            let mut buf = [0i8; 256];
            if CFStringGetCString(ident, buf.as_mut_ptr(), buf.len() as isize, K_CF_STRING_ENCODING_UTF8) == 0 {
                return None;
            }
            CStr::from_ptr(buf.as_ptr()).to_str().ok().map(String::from)
        }
    }

    pub fn main_bundle_path() -> Option<PathBuf> {
        unsafe {
            let bundle = CFBundleGetMainBundle();
            if bundle.is_null() {
                return None;
            }
            let url = CFBundleCopyBundleURL(bundle);
            if url.is_null() {
                return None;
            }
            let mut buf = [0u8; 4096];
            let ok = CFURLGetFileSystemRepresentation(url, 1, buf.as_mut_ptr(), buf.len() as isize);
            CFRelease(url);
            if ok == 0 {
                return None;
            }
            let end = buf.iter().position(|&b| b == 0)?;
            std::str::from_utf8(&buf[..end]).ok().map(PathBuf::from)
        }
    }
}

pub fn is_live_powerpoint_process() -> bool {
    main_bundle_is("com.microsoft.Powerpoint")
}

pub fn is_live_excel_process() -> bool {
    main_bundle_is("com.microsoft.Excel")
}

fn main_bundle_is(id: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        cf_bundle::main_bundle_identifier().as_deref() == Some(id)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = id;
        false
    }
}

fn app_bundle_root() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if is_live_powerpoint_process() || is_live_excel_process() {
            if let Some(p) = cf_bundle::main_bundle_path() {
                return p;
            }
        }
    }
    PathBuf::from("/Applications/Microsoft PowerPoint.app")
}

unsafe fn open_framework(name: &str, bundle_root: &Path) -> *mut c_void {
    let rpath = format!("@rpath/{name}.framework/{name}");
    let bundle_path = bundle_root
        .join("Contents/Frameworks")
        .join(format!("{name}.framework"))
        .join(name);
    let fallback_path = PathBuf::from("/Applications/Microsoft PowerPoint.app/Contents/Frameworks")
        .join(format!("{name}.framework"))
        .join(name);

    let candidates: Vec<(String, c_int)> = vec![
        (rpath.clone(), RTLD_NOLOAD | RTLD_LAZY),
        (bundle_path.to_string_lossy().into_owned(), RTLD_NOLOAD | RTLD_LAZY),
        (rpath, RTLD_LAZY | RTLD_LOCAL),
        (fallback_path.to_string_lossy().into_owned(), RTLD_NOLOAD | RTLD_LAZY),
    ];

    for (path, flags) in candidates {
        if let Ok(c_path) = CString::new(path) {
            let handle = dlopen(c_path.as_ptr(), flags);
            if !handle.is_null() {
                return handle;
            }
        }
    }
    std::ptr::null_mut()
}

unsafe fn resolve_sym<T: Copy>(handle: *mut c_void, name: &CStr) -> Option<T> {
    if handle.is_null() {
        return None;
    }
    let ptr = dlsym(handle, name.as_ptr());
    if ptr.is_null() {
        return None;
    }
    Some(std::mem::transmute_copy(&ptr))
}

pub fn to_utf16_z(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

unsafe fn load_type_lib(ole_auto: &OleAutomationApi, bundle_root: &Path, file_name: &str) -> Option<LoadedTypeLib> {
    let primary = bundle_root
        .join("Contents/SharedSupport/Type Libraries")
        .join(file_name);
    let fallback = PathBuf::from("/Applications/Microsoft PowerPoint.app/Contents/SharedSupport/Type Libraries")
        .join(file_name);
    let path = if primary.exists() { primary } else { fallback };
    if !path.exists() {
        return None;
    }
    let path_w = to_utf16_z(&path.to_string_lossy());
    let mut tlib: *mut c_void = std::ptr::null_mut();
    let hr = (ole_auto.load_type_lib)(path_w.as_ptr(), &mut tlib);
    if hr < 0 || tlib.is_null() {
        return None;
    }
    // ITypeLib::GetTypeInfoCount is vtable slot 3 (after IUnknown QI/AddRef/Release).
    let vtbl = *(tlib as *const *const usize);
    let get_count: unsafe extern "C" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(3));
    let count = get_count(tlib);
    Some(LoadedTypeLib {
        name: file_name.to_string(),
        ptr: tlib,
        type_info_count: count,
    })
}

pub fn sibling_dylib_dir(anchor_sym: *const c_void) -> Option<PathBuf> {
    #[cfg(unix)]
    unsafe {
        let mut info = DlInfo {
            dli_fname: std::ptr::null(),
            dli_fbase: std::ptr::null_mut(),
            dli_sname: std::ptr::null(),
            dli_saddr: std::ptr::null_mut(),
        };
        if dladdr(anchor_sym, &mut info) != 0 && !info.dli_fname.is_null() {
            if let Ok(path_str) = CStr::from_ptr(info.dli_fname).to_str() {
                return Path::new(path_str).parent().map(Path::to_path_buf);
            }
        }
    }
    None
}

impl PowerPointFrameworks {
    pub fn load_live() -> Self {
        let root = app_bundle_root();
        let mut loaded_names = Vec::new();

        const NAMES: [&str; 3] = [
            "COMBase",
            "OLE",
            "OLEAutomation",
        ];

        let mut com_base_h = std::ptr::null_mut();
        let mut ole_h = std::ptr::null_mut();
        let mut ole_auto_h = std::ptr::null_mut();

        unsafe {
            for name in NAMES {
                let h = open_framework(name, &root);
                if !h.is_null() {
                    loaded_names.push(name.to_string());
                    match name {
                        "COMBase" => com_base_h = h,
                        "OLE" => ole_h = h,
                        "OLEAutomation" => ole_auto_h = h,
                        _ => {}
                    }
                }
            }

            let com_base = if !com_base_h.is_null() {
                Some(ComBaseApi {
                    co_initialize_ex: resolve_sym(com_base_h, c"CoInitializeEx"),
                    co_create_guid: resolve_sym(com_base_h, c"CoCreateGuid"),
                    co_task_mem_free: resolve_sym(com_base_h, c"CoTaskMemFree"),
                })
            } else {
                None
            };

            let ole = if !ole_h.is_null() {
                Some(OleApi {
                    create_ilock_bytes_on_hglobal: resolve_sym(ole_h, c"CreateILockBytesOnHGlobal"),
                    stg_create_docfile_on_ilock_bytes: resolve_sym(ole_h, c"StgCreateDocfileOnILockBytes"),
                })
            } else {
                None
            };

            let ole_auto = match (
                resolve_sym::<LoadTypeLibFn>(ole_auto_h, c"LoadTypeLib"),
                resolve_sym::<SysAllocStringFn>(ole_auto_h, c"SysAllocString"),
                resolve_sym::<SysAllocStringLenFn>(ole_auto_h, c"SysAllocStringLen"),
                resolve_sym::<SysFreeStringFn>(ole_auto_h, c"SysFreeString"),
                resolve_sym::<SysStringLenFn>(ole_auto_h, c"SysStringLen"),
                resolve_sym::<VariantInitFn>(ole_auto_h, c"VariantInit"),
                resolve_sym::<VariantClearFn>(ole_auto_h, c"VariantClear"),
            ) {
                (Some(ltl), Some(sas), Some(sasl), Some(sfs), Some(ssl), Some(vi), Some(vc)) => {
                    Some(OleAutomationApi {
                        load_type_lib: ltl,
                        sys_alloc_string: sas,
                        sys_alloc_string_len: sasl,
                        sys_free_string: sfs,
                        sys_string_len: ssl,
                        variant_init: vi,
                        variant_clear: vc,
                        safe_array_create_vector: resolve_sym(ole_auto_h, c"SafeArrayCreateVector"),
                        safe_array_create: resolve_sym(ole_auto_h, c"SafeArrayCreate"),
                        safe_array_put_element: resolve_sym(ole_auto_h, c"SafeArrayPutElement"),
                        safe_array_destroy: resolve_sym(ole_auto_h, c"SafeArrayDestroy"),
                    })
                }
                _ => None,
            };

            let mut type_libs = Vec::new();
            // PowerPoint's type libraries have no business in Excel.
            if let Some(ref oa) = ole_auto.filter(|_| !is_live_excel_process()) {
                for tlb in ["Microsoft PowerPoint.tlb", "mso.tlb"] {
                    if let Some(loaded) = load_type_lib(oa, &root, tlb) {
                        type_libs.push(loaded);
                    }
                }
            }

            Self {
                loaded_names,
                com_base,
                ole,
                ole_auto,
                type_libs,
            }
        }
    }

    pub fn typelib_summary(&self) -> String {
        if self.type_libs.is_empty() {
            return "none".to_string();
        }
        self.type_libs
            .iter()
            .map(|t| format!("{}({})", t.name, t.type_info_count))
            .collect::<Vec<_>>()
            .join(",")
    }
}
