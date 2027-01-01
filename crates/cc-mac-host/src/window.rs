//! The document window of PowerPoint, asked from AppKit.

#[cfg(not(target_os = "macos"))]
use std::ffi::c_void;

#[cfg(target_os = "macos")]
mod objc_rt {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSApp: *mut c_void;
    }

    pub fn active_document_ns_window() -> *mut c_void {
        unsafe {
            if NSApp.is_null() {
                return std::ptr::null_mut();
            }
            let send_id: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let send_cstr: extern "C" fn(*mut c_void, *mut c_void) -> *const c_char =
                std::mem::transmute(objc_msgSend as *const ());
            let send_count: extern "C" fn(*mut c_void, *mut c_void) -> usize =
                std::mem::transmute(objc_msgSend as *const ());
            let send_at: extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());

            let sel_ordered = sel_registerName(c"orderedWindows".as_ptr());
            let sel_count = sel_registerName(c"count".as_ptr());
            let sel_at = sel_registerName(c"objectAtIndex:".as_ptr());
            let sel_class_name = sel_registerName(c"className".as_ptr());
            let sel_utf8 = sel_registerName(c"UTF8String".as_ptr());
            let _ = objc_getClass(c"NSWindow".as_ptr());

            let windows = send_id(NSApp, sel_ordered);
            if windows.is_null() {
                return std::ptr::null_mut();
            }
            let count = send_count(windows, sel_count);
            for i in 0..count {
                let win = send_at(windows, sel_at, i);
                if win.is_null() {
                    continue;
                }
                let cls_str = send_id(win, sel_class_name);
                if cls_str.is_null() {
                    continue;
                }
                let utf8 = send_cstr(cls_str, sel_utf8);
                if utf8.is_null() {
                    continue;
                }
                if let Ok(name) = std::ffi::CStr::from_ptr(utf8).to_str() {
                    if name.contains("CUIDocumentShellWindow") {
                        return win;
                    }
                }
            }
            std::ptr::null_mut()
        }
    }

    /// Opens the folder of a file with the file selected.
    pub fn show_in_finder(path: &std::path::Path) {
        let Ok(path) = std::ffi::CString::new(path.to_string_lossy().into_owned()) else { return };
        unsafe {
            let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let send_with: extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let make = |class: &std::ffi::CStr, how: &std::ffi::CStr, from: *const c_void| send_with(objc_getClass(class.as_ptr()), sel_registerName(how.as_ptr()), from);
            let name = make(c"NSString", c"stringWithUTF8String:", path.as_ptr().cast());
            if name.is_null() {
                return;
            }
            let url = make(c"NSURL", c"fileURLWithPath:", name);
            if url.is_null() {
                return;
            }
            let files = make(c"NSArray", c"arrayWithObject:", url);
            let finder = send(objc_getClass(c"NSWorkspace".as_ptr()), sel_registerName(c"sharedWorkspace".as_ptr()));
            if files.is_null() || finder.is_null() {
                return;
            }
            send_with(finder, sel_registerName(c"activateFileViewerSelectingURLs:".as_ptr()), files);
        }
    }

    /// The running app with this bundle id, or null.
    unsafe fn running_app(bundle_id: &std::ffi::CStr) -> *mut c_void {
        let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
        let send_with: extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
        let id = send_with(objc_getClass(c"NSString".as_ptr()), sel_registerName(c"stringWithUTF8String:".as_ptr()), bundle_id.as_ptr().cast());
        let apps = send_with(objc_getClass(c"NSRunningApplication".as_ptr()), sel_registerName(c"runningApplicationsWithBundleIdentifier:".as_ptr()), id);
        send(apps, sel_registerName(c"firstObject".as_ptr()))
    }

    pub fn is_app_running(bundle_id: &std::ffi::CStr) -> bool {
        unsafe { !running_app(bundle_id).is_null() }
    }

    /// Brings another app to the front, when it runs.
    pub fn bring_forward(bundle_id: &std::ffi::CStr) {
        unsafe {
            let app = running_app(bundle_id);
            if app.is_null() {
                return;
            }
            let responds: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool = std::mem::transmute(objc_msgSend as *const ());
            let give_way: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) = std::mem::transmute(objc_msgSend as *const ());
            let activate: extern "C" fn(*mut c_void, *mut c_void, usize) -> bool = std::mem::transmute(objc_msgSend as *const ());
            let yields = sel_registerName(c"yieldActivationToApplication:".as_ptr());
            // Since macOS 14 the app in front has to give way first.
            if !NSApp.is_null() && responds(NSApp, sel_registerName(c"respondsToSelector:".as_ptr()), yields) {
                give_way(NSApp, yields, app);
            }
            activate(app, sel_registerName(c"activateWithOptions:".as_ptr()), 0);
        }
    }

    unsafe fn ns_string(text: &std::ffi::CStr) -> *mut c_void {
        let send_with: extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
        send_with(objc_getClass(c"NSString".as_ptr()), sel_registerName(c"stringWithUTF8String:".as_ptr()), text.as_ptr().cast())
    }

    /// The pasteboard of this name, or without one the clipboard.
    unsafe fn pasteboard(name: Option<&std::ffi::CStr>) -> *mut c_void {
        let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
        let send_with: extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
        let class = objc_getClass(c"NSPasteboard".as_ptr());
        match name {
            None => send(class, sel_registerName(c"generalPasteboard".as_ptr())),
            Some(name) => {
                let name = ns_string(name);
                if name.is_null() {
                    return std::ptr::null_mut();
                }
                send_with(class, sel_registerName(c"pasteboardWithName:".as_ptr()), name)
            }
        }
    }

    /// Puts text there, and tells whether it was taken.
    pub fn copy_text(board: Option<&std::ffi::CStr>, text: &str) -> bool {
        let Ok(text) = std::ffi::CString::new(text) else { return false };
        unsafe {
            let send: extern "C" fn(*mut c_void, *mut c_void) -> isize = std::mem::transmute(objc_msgSend as *const ());
            let set: extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> bool = std::mem::transmute(objc_msgSend as *const ());
            let board = pasteboard(board);
            let value = ns_string(&text);
            let kind = ns_string(c"public.utf8-plain-text");
            if board.is_null() || value.is_null() || kind.is_null() {
                return false;
            }
            send(board, sel_registerName(c"clearContents".as_ptr()));
            set(board, sel_registerName(c"setString:forType:".as_ptr()), value, kind)
        }
    }

    /// The text of a test's own pasteboard, which is gone after it.
    #[cfg(test)]
    pub fn take_text(board: &std::ffi::CStr) -> Option<String> {
        unsafe {
            let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let send_with: extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let send_cstr: extern "C" fn(*mut c_void, *mut c_void) -> *const c_char = std::mem::transmute(objc_msgSend as *const ());
            let board = pasteboard(Some(board));
            let text = send_with(board, sel_registerName(c"stringForType:".as_ptr()), ns_string(c"public.utf8-plain-text"));
            let text = (!text.is_null()).then(|| std::ffi::CStr::from_ptr(send_cstr(text, sel_registerName(c"UTF8String".as_ptr()))).to_string_lossy().into_owned());
            send(board, sel_registerName(c"releaseGlobally".as_ptr()));
            text
        }
    }

    /// Whether this Mac writes one and a half as `1,5`.
    pub fn writes_decimal_comma() -> bool {
        unsafe {
            let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let send_cstr: extern "C" fn(*mut c_void, *mut c_void) -> *const c_char = std::mem::transmute(objc_msgSend as *const ());
            let locale = send(objc_getClass(c"NSLocale".as_ptr()), sel_registerName(c"currentLocale".as_ptr()));
            let separator = send_cstr(send(locale, sel_registerName(c"decimalSeparator".as_ptr())), sel_registerName(c"UTF8String".as_ptr()));
            !separator.is_null() && std::ffi::CStr::from_ptr(separator).to_bytes() == b","
        }
    }

    pub fn window_backing_scale(ns_window: *mut c_void) -> f64 {
        if ns_window.is_null() {
            return 1.0;
        }
        unsafe {
            let sel = sel_registerName(c"backingScaleFactor".as_ptr());
            let send_f64: extern "C" fn(*mut c_void, *mut c_void) -> f64 =
                std::mem::transmute(objc_msgSend as *const ());
            let s = send_f64(ns_window, sel);
            if s > 0.0 && s.is_finite() { s } else { 1.0 }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CgPoint {
        pub x: f64,
        pub y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CgSize {
        pub width: f64,
        pub height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CgRect {
        pub origin: CgPoint,
        pub size: CgSize,
    }

    pub fn window_frame_cocoa(ns_window: *mut c_void) -> Option<CgRect> {
        if ns_window.is_null() {
            return None;
        }
        unsafe {
            let sel = sel_registerName(c"frame".as_ptr());
            let send_rect: extern "C" fn(*mut c_void, *mut c_void) -> CgRect =
                std::mem::transmute(objc_msgSend as *const ());
            Some(send_rect(ns_window, sel))
        }
    }

    pub fn primary_screen_height_pt() -> f64 {
        unsafe {
            let cls = objc_getClass(c"NSScreen".as_ptr());
            if cls.is_null() {
                return 900.0;
            }
            let send_id: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let send_count: extern "C" fn(*mut c_void, *mut c_void) -> usize =
                std::mem::transmute(objc_msgSend as *const ());
            let send_at: extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let send_rect: extern "C" fn(*mut c_void, *mut c_void) -> CgRect =
                std::mem::transmute(objc_msgSend as *const ());

            let screens = send_id(cls, sel_registerName(c"screens".as_ptr()));
            if screens.is_null() || send_count(screens, sel_registerName(c"count".as_ptr())) == 0 {
                return 900.0;
            }
            let first = send_at(screens, sel_registerName(c"objectAtIndex:".as_ptr()), 0);
            if first.is_null() {
                return 900.0;
            }
            send_rect(first, sel_registerName(c"frame".as_ptr())).size.height
        }
    }
}

#[cfg(target_os = "macos")]
pub use objc_rt::{
    active_document_ns_window, bring_forward, copy_text, is_app_running, primary_screen_height_pt, show_in_finder, window_backing_scale,
    window_frame_cocoa, writes_decimal_comma,
};
#[cfg(all(test, target_os = "macos"))]
pub use objc_rt::take_text;

#[cfg(not(target_os = "macos"))]
pub fn copy_text(_board: Option<&std::ffi::CStr>, _text: &str) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn writes_decimal_comma() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn active_document_ns_window() -> *mut c_void {
    std::ptr::null_mut()
}
