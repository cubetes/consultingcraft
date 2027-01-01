//! OLE compound-storage helper bridging macOS `OLE.framework` and pure-Rust CFB v3 fallback.

use crate::frameworks::PowerPointFrameworks;
use crate::write_log_line;
use cc_ooxml::persistence::SlideContainerPackage;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

const STGM_READWRITE: u32 = 0x0000_0002;
const STGM_CREATE: u32 = 0x0000_1000;
const STGM_SHARE_EXCLUSIVE: u32 = 0x0000_0010;

static LOGGED_OLE_PROBE: AtomicBool = AtomicBool::new(false);

/// Probes PowerPoint's live `OLE.framework` (`CreateILockBytesOnHGlobal` +
/// `StgCreateDocfileOnILockBytes`) once per session for native storage readiness, and encodes
/// the canonical cross-platform CFB v3 container bytes via `cc-ooxml`.
pub fn create_ole_container_bytes(
    frameworks: &PowerPointFrameworks,
    pkg: &SlideContainerPackage,
) -> Result<Vec<u8>, String> {
    if !LOGGED_OLE_PROBE.swap(true, Ordering::SeqCst) {
        let native_ok = probe_native_ole_docfile(frameworks);
        write_log_line(&format!("event=ole_storage_probe native_ok={native_ok}"));
    }
    pkg.encode_cfb().map_err(|e| e.to_string())
}

fn probe_native_ole_docfile(frameworks: &PowerPointFrameworks) -> bool {
    let Some(ref ole) = frameworks.ole else {
        return false;
    };
    let (Some(create_ilock), Some(stg_create)) = (
        ole.create_ilock_bytes_on_hglobal,
        ole.stg_create_docfile_on_ilock_bytes,
    ) else {
        return false;
    };

    unsafe {
        let mut lock_bytes: *mut c_void = std::ptr::null_mut();
        let hr1 = create_ilock(std::ptr::null_mut(), 1, &mut lock_bytes);
        if hr1 < 0 || lock_bytes.is_null() {
            return false;
        }
        let mut stg: *mut c_void = std::ptr::null_mut();
        let hr2 = stg_create(
            lock_bytes,
            STGM_READWRITE | STGM_CREATE | STGM_SHARE_EXCLUSIVE,
            0,
            &mut stg,
        );
        if !stg.is_null() {
            let vtbl = *(stg as *const *const usize);
            let release: unsafe extern "C" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl.add(2));
            release(stg);
        }
        let lb_vtbl = *(lock_bytes as *const *const usize);
        let lb_release: unsafe extern "C" fn(*mut c_void) -> u32 =
            std::mem::transmute(*lb_vtbl.add(2));
        lb_release(lock_bytes);
        hr2 >= 0
    }
}
