mod about;
mod arrange;
mod art;
mod axis;
mod chart_host;
mod com;
mod convert;
mod copies;
mod deck;
mod deck_checks;
mod review;
mod references_slide;
mod dialog;
mod elements;
mod export;
mod figures;
mod frameworks;
mod grips;
mod host;
mod icons;
mod layout;
mod layouts;
mod library;
mod links;
mod looks;
mod mailbox;
mod maps;
mod ole_storage;
mod order;
mod overlay_bridge;
mod own_styles;
mod own_themes;
mod parts;
mod pull;
mod sheet;
mod smart;
mod sources;
mod steps;
mod storyline;
mod table;
mod take_over;
mod texts;
mod thinkcell;
mod tints;
mod tools;
mod undo;
mod waiting;
mod window;
mod xl;
mod zotero;

use crate::arrange::{Arrange, Layer, RibbonState};
use crate::com::{ComDispatch, VariantOps};
use crate::dialog::{Answer, Dialog};
use crate::frameworks::{is_live_powerpoint_process, PowerPointFrameworks};
use crate::host::MacPowerPointHost;
use crate::overlay_bridge::Sign;
use cc_charts::decorations::KINDS;
use cc_charts::figure::Family;
use cc_charts::sequence::SequenceChartKind;
use cc_charts::style::Look;
use cc_core::decimals::DecimalMode;
use cc_core::smartgrid::GridKind;
use cc_office_com::{HostError, Needed, OfficeHost, SelectionSnapshot, SymbolEdit};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const HOST_VERSION_BYTES: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();
const HOST_VERSION: &CStr = match CStr::from_bytes_with_nul(HOST_VERSION_BYTES) {
    Ok(v) => v,
    Err(_) => panic!("CARGO_PKG_VERSION must not contain interior NUL bytes"),
};
const BRAND_NAVY_RGB: u32 = 0x1B365D;
const MSO_LINE_SOLID: i32 = 1;
const MSO_LINE_DASH: i32 = 4;
static APP_PTR: AtomicUsize = AtomicUsize::new(0);

// PowerPoint COM/AppKit runs strictly on the main thread; thread-local avoids Send issues with raw COM objects.
thread_local! {
    static ACTIVE_HOST: RefCell<Option<MacPowerPointHost>> = const { RefCell::new(None) };
    static RIBBON: RefCell<Option<ComDispatch>> = const { RefCell::new(None) };
    /// `None` while the overlay is off and nobody watches the selection: every button stays enabled.
    static RIBBON_STATE: Cell<Option<RibbonState>> = const { Cell::new(None) };
    static OVERLAY_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static IS_STARTING: Cell<bool> = const { Cell::new(false) };
    /// The session before this one never ended.
    static HAS_CRASHED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn with_host<T>(f: impl FnOnce(&MacPowerPointHost) -> T) -> Option<T> {
    ACTIVE_HOST.with(|cell| {
        let borrow = cell.borrow();
        let host = borrow.as_ref()?;
        // Another deck may be in front now, and nothing may be drawn before its themes and styles are known.
        host.follow_themes();
        host.follow_styles();
        Some(f(host))
    })
}

/// Same as [`with_host`], skipping `follow_themes`/`follow_styles` for high-frequency hover and drag preview callbacks.
pub(crate) fn with_host_quiet<T>(f: impl FnOnce(&MacPowerPointHost) -> T) -> Option<T> {
    ACTIVE_HOST.with(|cell| Some(f(cell.borrow().as_ref()?)))
}

#[cfg(unix)]
#[repr(C)]
struct Passwd {
    pw_name: *mut c_char,
    pw_passwd: *mut c_char,
    pw_uid: u32,
    pw_gid: u32,
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    pw_change: isize,
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    pw_class: *mut c_char,
    pw_gecos: *mut c_char,
    pw_dir: *mut c_char,
    pw_shell: *mut c_char,
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    pw_expire: isize,
}

#[cfg(unix)]
extern "C" {
    fn getuid() -> u32;
    fn getpwuid(uid: u32) -> *const Passwd;
    fn kill(pid: i32, signal: i32) -> i32;
    fn atexit(at_the_end: extern "C" fn()) -> i32;
}

/// Whether a program with this number runs. When macOS does not say, it may.
pub(crate) fn is_running(pid: i32) -> bool {
    const NO_SUCH_PROCESS: i32 = 3;
    // Signal 0 is never sent, only the number is looked up.
    unsafe { kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(NO_SUCH_PROCESS) }
}

pub(crate) fn real_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    unsafe {
        let pw = getpwuid(getuid());
        if !pw.is_null() && !(*pw).pw_dir.is_null() {
            if let Ok(dir) = CStr::from_ptr((*pw).pw_dir).to_str() {
                if !dir.is_empty() {
                    return Some(PathBuf::from(dir));
                }
            }
        }
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
mod cf {
    use std::ffi::{c_char, c_void, CStr};

    pub type CFTypeRef = *const c_void;
    pub type CFBundleRef = *const c_void;
    pub type CFStringRef = *const c_void;
    pub type CFStringEncoding = u32;

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFBundleGetMainBundle() -> CFBundleRef;
        fn CFBundleGetValueForInfoDictionaryKey(bundle: CFBundleRef, key: CFStringRef) -> CFTypeRef;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: CFStringEncoding,
        ) -> CFStringRef;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: CFStringEncoding,
        ) -> u8;
        fn CFRelease(cf: CFTypeRef);
        fn CFLocaleCreateLocaleIdentifierFromWindowsLocaleCode(alloc: *const c_void, code: u32) -> CFStringRef;
        fn CFLocaleCreate(alloc: *const c_void, identifier: CFStringRef) -> CFTypeRef;
        fn CFDateFormatterCreate(alloc: *const c_void, locale: CFTypeRef, date_style: isize, time_style: isize) -> CFTypeRef;
        fn CFDateFormatterCreateStringWithAbsoluteTime(alloc: *const c_void, formatter: CFTypeRef, at: f64) -> CFStringRef;
    }

    fn text_of(string: CFStringRef) -> Option<String> {
        let mut buf = [0i8; 256];
        unsafe {
            (CFStringGetCString(string, buf.as_mut_ptr(), buf.len() as isize, K_CF_STRING_ENCODING_UTF8) != 0)
                .then(|| CStr::from_ptr(buf.as_ptr()).to_str().ok().map(str::to_string))?
        }
    }

    /// A date with its month written out, in a language as Office numbers them. `None` for one it does not know.
    pub fn long_date(language: u32, at: f64) -> Option<String> {
        const LONG: isize = 3;
        let none = std::ptr::null();
        unsafe {
            let name = CFLocaleCreateLocaleIdentifierFromWindowsLocaleCode(none, language);
            if name.is_null() {
                return None;
            }
            // For a text that is not to be spell-checked.
            if text_of(name).as_deref() == Some("root") {
                CFRelease(name);
                return None;
            }
            let locale = CFLocaleCreate(none, name);
            let format = if locale.is_null() { none } else { CFDateFormatterCreate(none, locale, LONG, 0) };
            let date = if format.is_null() { none } else { CFDateFormatterCreateStringWithAbsoluteTime(none, format, at) };
            let text = (!date.is_null()).then(|| text_of(date)).flatten();
            for made in [date, format, locale, name] {
                if !made.is_null() {
                    CFRelease(made);
                }
            }
            text
        }
    }

    pub fn bundle_info_string(key: &CStr) -> Option<String> {
        unsafe {
            let bundle = CFBundleGetMainBundle();
            if bundle.is_null() {
                return None;
            }
            let cf_key =
                CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), K_CF_STRING_ENCODING_UTF8);
            if cf_key.is_null() {
                return None;
            }
            let val = CFBundleGetValueForInfoDictionaryKey(bundle, cf_key);
            CFRelease(cf_key);
            if val.is_null() {
                return None;
            }
            text_of(val)
        }
    }

    pub fn host_bundle_version() -> String {
        let short = bundle_info_string(c"CFBundleShortVersionString");
        let build = bundle_info_string(c"CFBundleVersion");
        match (short, build) {
            (Some(s), Some(b)) if s != b => format!("{s} ({b})"),
            (Some(s), _) => s,
            (None, Some(b)) => b,
            (None, None) => "unknown".to_string(),
        }
    }
}

fn ppt_version() -> String {
    #[cfg(target_os = "macos")]
    {
        cf::host_bundle_version()
    }
    #[cfg(not(target_os = "macos"))]
    {
        "unknown".to_string()
    }
}

/// Today as "December 23, 2026", in a language as Office numbers them.
pub(crate) fn today_in(language: u32) -> Option<String> {
    date_in(language, timestamp_epoch_ms().0)
}

/// The same for a day in seconds since 1970.
pub(crate) fn date_in(language: u32, seconds: u64) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        // Apple counts from 2001.
        cf::long_date(language, seconds as f64 - 978_307_200.0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (language, seconds);
        None
    }
}

fn timestamp_epoch_ms() -> (u64, u32) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs(), d.subsec_millis()),
        Err(_) => (0, 0),
    }
}

const MAX_LOG_BYTES: u64 = 1 << 20;

/// Where our own files are. PowerPoint's App Sandbox allows writes in the UBF8T346G9.Office app group container, whereas
/// ~/Library/Application Support/Microsoft/ is read-only inside the sandbox.
fn our_folder() -> Option<PathBuf> {
    Some(real_home_dir()?.join("Library/Group Containers/UBF8T346G9.Office/ConsultingCraft"))
}

/// The first one that can be written is our log.
fn log_files() -> Vec<PathBuf> {
    if let Ok(explicit) = std::env::var("CC_BOOT_LOG_PATH") {
        return vec![explicit.into()];
    }
    let other = real_home_dir().map(|home| home.join("Library/Application Support/Microsoft/ConsultingCraft"));
    [our_folder(), other].into_iter().flatten().map(|folder| folder.join("boot.log")).collect()
}

pub(crate) fn write_log_line(line: &str) {
    let _ = log_files().iter().any(|file| append_log(file, line));
}

fn log_text() -> String {
    log_files().iter().find_map(|file| fs::read(file).ok()).map_or(String::new(), |text| String::from_utf8_lossy(&text).into_owned())
}

/// A full log becomes the old one. Names in our messages stand in “…” and stay out: they can be those of clients.
fn append_log(path: &Path, line: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::metadata(path).is_ok_and(|file| file.len() >= MAX_LOG_BYTES) {
        let _ = fs::rename(path, path.with_extension("old.log"));
    }
    let line = line.replace('\n', " ");
    let mut parts = line.split('“');
    let first = parts.next().unwrap_or_default().to_string();
    let line = parts.fold(first, |line, part| line + "“…”" + part.split_once('”').map_or("", |(_, rest)| rest));
    let (secs, ms) = timestamp_epoch_ms();
    let file = OpenOptions::new().create(true).append(true).open(path);
    file.is_ok_and(|mut file| writeln!(file, "ts={secs}.{ms:03} {line}").is_ok())
}

fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        "<null>".to_string()
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }
}

#[no_mangle]
pub extern "C" fn cc_host_version() -> *const c_char {
    HOST_VERSION.as_ptr()
}

// What the add-in is told about the start. It then tells the user, because our own dialogs may be what is missing.
const START_FAILED: i32 = 0;
const START_OK: i32 = 1;
const START_BROKE_OFF: i32 = 2;

fn start_marker() -> Option<PathBuf> {
    Some(our_folder()?.join("starting"))
}

/// How the session before this one went.
#[derive(Debug, PartialEq)]
enum Before {
    Fine,
    /// PowerPoint went away in the middle of the start, and would again.
    BrokeOff,
    Crashed,
}

/// Leaves a mark that stays until [`end_session`]. It is empty until [`note_running`] fills it, and what is still there
/// is from a session that never ended. Of one with another version nothing is said: it was updated in between.
fn begin_session(marker: &Path) -> Before {
    let before = match fs::read_to_string(marker).as_deref() {
        Ok("") => {
            let _ = fs::remove_file(marker);
            return Before::BrokeOff;
        }
        // lean: one mark for all copies of PowerPoint, and a number that is used again hides a crash; one mark each, with its time, if a crash goes unnoticed.
        Ok(mark) if mark.split_once(' ').is_some_and(|(version, pid)| Ok(version) == HOST_VERSION.to_str() && pid.parse().is_ok_and(|pid| !is_running(pid))) => Before::Crashed,
        _ => Before::Fine,
    };
    let _ = fs::write(marker, "");
    before
}

fn mark_of(pid: u32) -> String {
    format!("{} {pid}", HOST_VERSION.to_string_lossy())
}

/// The slide has been read once, so the start is over.
pub(crate) fn note_running() {
    if IS_STARTING.replace(false) {
        if let Some(marker) = start_marker() {
            let _ = fs::write(marker, mark_of(std::process::id()));
        }
    }
}

extern "C" fn end_session() {
    let _ = catch_unwind(|| {
        if let Some(marker) = start_marker() {
            let _ = fs::remove_file(marker);
        }
    });
}

#[no_mangle]
pub extern "C" fn cc_ppt_auto_open(app: *mut c_void) -> i32 {
    let result = catch_unwind(|| {
        let addr = app as usize;
        APP_PTR.store(addr, Ordering::SeqCst);
        let pid = std::process::id();
        let host_ver = HOST_VERSION.to_str().unwrap_or(env!("CARGO_PKG_VERSION"));
        let pver = ppt_version();
        let non_null = !app.is_null();
        write_log_line(&format!(
            "event=cc_ppt_auto_open pid={pid} version={host_ver} ppt_version=\"{pver}\" app_ptr=0x{addr:x} app_non_null={non_null}"
        ));

        if !is_live_powerpoint_process() || app.is_null() {
            return START_FAILED;
        }
        let before = start_marker().map_or(Before::Fine, |marker| begin_session(&marker));
        write_log_line(&format!("event=session_before was={before:?}"));
        if before == Before::BrokeOff {
            return START_BROKE_OFF;
        }
        HAS_CRASHED.set(before == Before::Crashed);
        IS_STARTING.set(true);
        // PowerPoint may close without cc_ppt_auto_close. A crash does neither.
        static ATEXIT_ONCE: std::sync::Once = std::sync::Once::new();
        ATEXIT_ONCE.call_once(|| unsafe {
            atexit(end_session);
        });
        // The last mail draft holds slides, and so does what was being made when PowerPoint crashed.
        let _ = fs::remove_file(export::draft_path());
        let _ = fs::remove_file(export::picture_path());
        export::clear_deck_copies(&std::env::temp_dir());
        if let Some(folder) = our_folder() {
            steps::start(folder.join("seen.json"));
        }

        let fail_start = || {
            ACTIVE_HOST.set(None);
            IS_STARTING.set(false);
            end_session();
            START_FAILED
        };

        let fw = PowerPointFrameworks::load_live();
        write_log_line(&format!(
            "event=frameworks_loaded count={} names=\"{}\" typelibs=\"{}\"",
            fw.loaded_names.len(),
            fw.loaded_names.join(","),
            fw.typelib_summary()
        ));

        let Some(ole_auto) = fw.ole_auto else {
            write_log_line("event=com_init ok=false reason=missing_ole_automation");
            return fail_start();
        };

        let dispatch = unsafe {
            ComDispatch::acquire_from_borrowed(app, VariantOps::from(ole_auto))
        };
        match dispatch {
            Ok(owned_app) => {
                let host = MacPowerPointHost::new(owned_app, fw);
                ACTIVE_HOST.with(|cell| {
                    *cell.borrow_mut() = Some(host);
                });
                let overlay_ok =
                    overlay_bridge::load_and_init_overlay(cc_ppt_auto_open as *const c_void);
                write_log_line(&format!("event=overlay_initialized ok={overlay_ok}"));
                if !overlay_ok {
                    return fail_start();
                }
                if HAS_CRASHED.get() {
                    OVERLAY_VISIBLE.set(false);
                    overlay_bridge::set_overlay_mode(-1);
                    steps::after_crash();
                }
                START_OK
            }
            Err(err) => {
                write_log_line(&format!("event=com_init ok=false err=\"{err}\""));
                fail_start()
            }
        }
    });
    match result {
        Ok(code) => code,
        Err(_) => {
            if IS_STARTING.replace(false) {
                ACTIVE_HOST.set(None);
                end_session();
            }
            START_FAILED
        }
    }
}

#[no_mangle]
pub extern "C" fn cc_ppt_auto_close() {
    let _ = catch_unwind(|| {
        IS_STARTING.set(false);
        if is_live_powerpoint_process() {
            end_session();
        }
        overlay_bridge::shutdown_overlay();
        take_over::forget_looks();
        take_over::forget_charts();
        waiting::stop();
        host::spare::reset();
        own_themes::reset();
        com::clear_dispid_cache();
        ACTIVE_HOST.with(|cell| {
            if let Some(host) = cell.borrow_mut().take() {
                host.clear_caches();
            }
        });
        RIBBON.with(|cell| {
            let _ = cell.borrow_mut().take();
        });
        let prev = APP_PTR.swap(0, Ordering::SeqCst);
        let pid = std::process::id();
        let pver = ppt_version();
        write_log_line(&format!(
            "event=cc_ppt_auto_close pid={pid} ppt_version=\"{pver}\" prev_app_ptr=0x{prev:x}"
        ));
    });
}

#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_load(ribbon: *mut c_void) {
    let _ = catch_unwind(|| {
        let addr = ribbon as usize;
        let pid = std::process::id();
        let non_null = !ribbon.is_null();
        write_log_line(&format!(
            "event=cc_ppt_ribbon_load pid={pid} ribbon_ptr=0x{addr:x} ribbon_non_null={non_null}"
        ));
        if is_live_powerpoint_process() && non_null {
            if let Some(ole_auto) = PowerPointFrameworks::load_live().ole_auto {
                match unsafe { ComDispatch::acquire_from_borrowed(ribbon, VariantOps::from(ole_auto)) } {
                    Ok(owned) => RIBBON.with(|cell| *cell.borrow_mut() = Some(owned)),
                    Err(err) => write_log_line(&format!("event=ribbon_load_err {err}")),
                }
            }
        }
        overlay_bridge::refresh_overlay();
    });
}

/// Runs an edit on the host and tells the user when it did not work.
fn edit(id: &str, f: impl FnOnce(&MacPowerPointHost) -> Result<(), HostError>) {
    if let Some(Err(err)) = with_host(f) {
        tell(id, &err);
    }
}

/// An edit that puts something new on the slide and selects it. The cursor leaves the text in any case.
fn insert(id: &str, f: impl FnOnce(&MacPowerPointHost) -> Result<(), HostError>) {
    edit(id, |host| if host.leave_text() && waiting::put_off() { Ok(()) } else { f(host) });
}

fn toggle_same(id: &str, action: Arrange) {
    edit(id, |host| host.toggle_same(action).map(|()| steps::done(steps::SIZE)));
    // PowerPoint has flipped the button by itself. Asked again, it shows how things are.
    RIBBON_STATE.set(None);
}

fn show_dialog(f: impl FnOnce(&MacPowerPointHost) -> Result<Dialog, HostError>) {
    let ask = |host: &MacPowerPointHost| {
        host.no_more_pictures();
        let deck = host.deck_path().unwrap_or_default();
        host.asked.borrow_mut().deck = deck;
        f(host)
    };
    match with_host(ask) {
        Some(Ok(dialog)) => overlay_bridge::show_dialog(&dialog),
        Some(Err(err)) => tell("dialog", &err),
        None => {}
    }
}

pub(crate) fn hint(why: &str) -> HostError {
    HostError::Hint(why.into())
}

/// What went wrong and what to do about it. The details are in the log.
pub(crate) fn reason(err: &HostError) -> String {
    match err {
        HostError::InvalidArgument(why) | HostError::Unsupported(why) | HostError::Hint(why) | HostError::Missing { say: why, .. } => return why.clone(),
        HostError::NoActivePresentation => "No presentation is open. Open one first.",
        HostError::NoActiveWindow => "No slide is in view. Switch to the normal view of PowerPoint first.",
        HostError::Io(_) => "The copy could not be made. The open deck stays as it is.",
        HostError::NotConnected => "ConsultingCraft lost its connection to PowerPoint. Save your work and open PowerPoint again.",
        HostError::ComFailure { .. } | HostError::Internal(_) => {
            "PowerPoint did not accept this change. Undo what looks half done, then try again. If it keeps happening, open the presentation again."
        }
    }
    .into()
}

fn is_hint(err: &HostError) -> bool {
    matches!(err, HostError::Hint(_) | HostError::Missing { .. } | HostError::NoActiveWindow)
}

/// The line of the log. About reads those of a failure, up to `err`.
fn told(id: &str, err: &HostError) -> String {
    let event = if is_hint(err) { "told" } else { "failed" };
    let at = match err {
        // After the colon PowerPoint says it in its own words.
        HostError::ComFailure { operation, hresult } => format!("{} 0x{:08x}", operation.split(':').next().unwrap_or_default(), *hresult as u32),
        _ => String::new(),
    };
    format!("event={event} id={id} at=\"{at}\" say=\"{}\" err=\"{err}\"", reason(err))
}

/// Every click gets an answer. It goes away by itself when only a step is missing, and stays when something went wrong.
pub(crate) fn tell(id: &str, err: &HostError) {
    write_log_line(&told(id, err));
    if let HostError::Missing { what, say } = err {
        waiting::begin(*what, say);
    }
    overlay_bridge::show_note(&reason(err), if is_hint(err) { Sign::Plain } else { Sign::Problem }, None);
}

/// A line over the slide that goes away by itself.
pub(crate) fn note(text: &str) {
    overlay_bridge::show_note(text, Sign::Plain, None);
}

/// Something is done, and one button goes on from there. `answer` is the id that `answer_dialog` gets.
pub(crate) fn note_with(text: &str, button: &str, answer: &str) {
    overlay_bridge::show_note(text, Sign::Done, Some((button, answer)));
}

/// Switches the decimal symbol, or shows what the other way round would change.
fn answer_decimals(answer: &Answer, mode: DecimalMode, other: DecimalMode) {
    if answer.is_other {
        show_dialog(|host| host.decimal_dialog(Some(other)));
    } else {
        edit(&answer.id, |host| host.switch_deck_decimals(answer, mode));
    }
}

/// Carries out what was entered into a dialog.
pub(crate) fn answer_dialog(answer: &Answer) {
    waiting::stop();
    let edits = || with_host(|host| host.edits.get());
    let before = edits();
    with_host(MacPowerPointHost::no_more_pictures);
    let is_question = !["", "undo", "show_file", "stop_waiting", "close_trace", "step", "tool", "link_badge"].contains(&answer.id.as_str());
    if is_question && with_host(MacPowerPointHost::is_in_another_deck) == Some(true) {
        return tell(&answer.id, &hint("Another presentation is in front now. Go back to the one you were asked about and start again there."));
    }
    match answer.id.as_str() {
        "text_field" => edit(&answer.id, |host| host.insert_text_field(answer)),
        "export_claims" => edit(&answer.id, |host| host.export_claims(answer)),
        "scale" => edit(&answer.id, |host| {
            if !host.scale_selection(answer)? {
                overlay_bridge::show_dialog(&host.scale_dialog());
            }
            Ok(())
        }),
        "decimal_comma" => answer_decimals(answer, DecimalMode::DotToComma, DecimalMode::CommaToDot),
        "decimal_point" => answer_decimals(answer, DecimalMode::CommaToDot, DecimalMode::DotToComma),
        "language" => edit(&answer.id, |host| host.set_language(answer)),
        "font" => edit(&answer.id, |host| host.replace_font(answer)),
        "clean_up" => edit(&answer.id, |host| host.clean_up(answer)),
        "save_slides" => edit(&answer.id, |host| host.save_slides(answer)),
        "send_slides" => edit(&answer.id, |host| host.send_slides(answer)),
        "csv" => edit(&answer.id, |host| host.fill_from_csv(answer)),
        "excel_link" => edit(&answer.id, |host| host.link_chart(answer)),
        "data_links" => edit(&answer.id, |host| host.update_links(answer)),
        "choose_cells" | "link_badge" => show_dialog(|host| host.choose_cells(answer)),
        "new_theme" => edit(&answer.id, |host| host.make_theme(answer)),
        "replace_theme" => edit(&answer.id, |host| host.replace_theme(answer)),
        "add_style" => edit(&answer.id, |host| host.add_style(answer)),
        "replace_style" => edit(&answer.id, MacPowerPointHost::replace_style),
        "undo" => edit(&answer.id, MacPowerPointHost::take_back),
        "add_break" => edit(&answer.id, MacPowerPointHost::add_break),
        "close_trace" => drop(with_host(|host| host.close_trace(answer.values.get("element_id").map_or("", String::as_str)))),
        "show_file" => edit(&answer.id, |_| export::show_saved()),
        "stop_waiting" => {}
        "convert_chart" => edit(&answer.id, MacPowerPointHost::convert_here),
        "step" => {
            if let Some(control) = steps::answer(answer) {
                click(control);
            }
        }
        // Found in the search, or its keys were pressed.
        "tool" => click(answer.values.get("tool").map_or("", String::as_str)),
        id => write_log_line(&format!("event=dialog_unhandled id={id}")),
    }
    // Only then, as the column reads the whole deck again.
    if answer.id == "undo" || edits() != before {
        review::forget(answer.id == "undo");
    }
    overlay_bridge::refresh_overlay();
}

/// Runs a control of the ribbon, also when something else stands for it.
fn click(id: &str) {
    if !waiting::clicked(id, || run_ribbon_action(id)) {
        write_log_line(&format!("event=ribbon_action_unhandled control_id={id}"));
    }
}

/// Returns `false` when no button action has this id.
fn run_ribbon_action(id: &str) -> bool {
    let chart = |kind: SequenceChartKind| insert(id, |host| host.insert_sequence_chart(kind).map(|_| ()));
    match id {
        "ccBtnToggleOverlay" => {
            let next = !OVERLAY_VISIBLE.get();
            OVERLAY_VISIBLE.set(next);
            overlay_bridge::set_overlay_mode(if next { 0 } else { -1 });
        }
        "ccBtnTabLasso" => {
            // Good for one drag: the overlay leaves this mode by itself when the mouse goes up.
            OVERLAY_VISIBLE.set(true);
            overlay_bridge::set_overlay_mode(1);
        }
        // Every action ends with a canvas refresh, which is all this one needs.
        "ccBtnRefreshScene" => note("The slide was read again."),
        "ccBtnVerifyNative" => note("ConsultingCraft is running."),
        "ccBtnInsertContainer" => edit(id, |host| host.insert_test_container_object().map(|_| ())),
        "ccBtnChartStackedCol" | "ccMenuChartStackedCol" => chart(SequenceChartKind::StackedColumn),
        "ccBtnChartStackedBar" | "ccMenuChartStackedBar" => chart(SequenceChartKind::StackedBar),
        "ccBtnChartStacked100Col" | "ccMenuChartStacked100Col" => chart(SequenceChartKind::Stacked100Column),
        "ccBtnChartStacked100Bar" | "ccMenuChartStacked100Bar" => chart(SequenceChartKind::Stacked100Bar),
        "ccBtnChartClusteredCol" | "ccMenuChartClusteredCol" => chart(SequenceChartKind::ClusteredColumn),
        "ccBtnChartClusteredBar" | "ccMenuChartClusteredBar" => chart(SequenceChartKind::ClusteredBar),
        "ccBtnChartLine" | "ccMenuChartLine" => chart(SequenceChartKind::Line),
        "ccBtnChartLineCombo" | "ccMenuChartLineCombo" => chart(SequenceChartKind::Combo),
        "ccBtnChartArea" | "ccMenuChartArea" => chart(SequenceChartKind::Area),
        "ccBtnChartWaterfall" | "ccMenuChartWaterfall" => chart(SequenceChartKind::Waterfall),
        "ccBtnChartMekko" | "ccMenuChartMekko" => chart(SequenceChartKind::Mekko),
        "ccBtnChartPie" | "ccMenuChartPie" => chart(SequenceChartKind::Pie),
        "ccBtnChartDoughnut" | "ccMenuChartDoughnut" => chart(SequenceChartKind::Doughnut),
        "ccBtnChartScatter" | "ccMenuChartScatter" => chart(SequenceChartKind::Scatter),
        "ccBtnChartBubble" | "ccMenuChartBubble" => chart(SequenceChartKind::Bubble),
        "ccBtnChartGantt" | "ccMenuChartGantt" => chart(SequenceChartKind::Gantt),
        "ccBtnChartForest" | "ccMenuChartForest" => chart(SequenceChartKind::ForestPlot),
        "ccBtnChartKm" | "ccMenuChartKm" => chart(SequenceChartKind::KaplanMeier),
        "ccBtnChartMap" | "ccMenuChartMap" => overlay_bridge::show_panel(overlay_bridge::PANEL_MAPS),
        "ccBtnOpenDatasheet" => {
            match with_host(|host| workbook_of(&host.selection_snapshot()?)) {
                Some(Ok((slide_id, shape_id, true))) => overlay_bridge::open_figure(slide_id, shape_id),
                Some(Ok((slide_id, shape_id, false))) => overlay_bridge::open_datasheet(slide_id, shape_id),
                Some(Err(err)) => tell(id, &err),
                None => {}
            }
        }
        "ccBtnSameWidth" | "ccBtnTabSameWidth" => toggle_same(id, Arrange::SameWidth),
        "ccBtnSameHeight" | "ccBtnTabSameHeight" => toggle_same(id, Arrange::SameHeight),
        "ccBtnSameSize" | "ccBtnTabSameSize" => toggle_same(id, Arrange::SameSize),
        "ccBtnSwap" | "ccBtnTabSwap" => edit(id, |host| host.arrange_selection(Arrange::Swap)),
        "ccBtnAlignLeft" => edit(id, |host| host.arrange_selection(Arrange::Left)),
        "ccBtnAlignCenter" => edit(id, |host| host.arrange_selection(Arrange::Center)),
        "ccBtnAlignRight" => edit(id, |host| host.arrange_selection(Arrange::Right)),
        "ccBtnAlignTop" => edit(id, |host| host.arrange_selection(Arrange::Top)),
        "ccBtnAlignMiddle" => edit(id, |host| host.arrange_selection(Arrange::Middle)),
        "ccBtnAlignBottom" => edit(id, |host| host.arrange_selection(Arrange::Bottom)),
        "ccBtnDistributeH" => edit(id, |host| host.arrange_selection(Arrange::DistributeHorizontally)),
        "ccBtnDistributeV" => edit(id, |host| host.arrange_selection(Arrange::DistributeVertically)),
        "ccBtnPentagon" => insert(id, |host| host.insert_box(GridKind::Flow)),
        "ccBtnSmartText" => insert(id, |host| host.insert_box(GridKind::Boxes)),
        "ccBtnSmartTable" => insert(id, |host| host.insert_box(GridKind::Table)),
        "ccBtnSmartConnector" => edit(id, |host| host.insert_links()),
        "ccBtnHarveyBall" => insert(id, |host| host.change_symbols(&host.selected_shape_ids(), SymbolEdit::Ball)),
        "ccBtnCheckbox" => insert(id, |host| host.change_symbols(&host.selected_shape_ids(), SymbolEdit::Checkbox)),
        "ccBtnFitText" => edit(id, |host| host.fit_selected_text()),
        "ccBtnSymbol" => overlay_bridge::show_panel(overlay_bridge::PANEL_SYMBOLS),
        "ccBtnLibrary" => overlay_bridge::show_panel(overlay_bridge::PANEL_LIBRARY),
        "ccBtnStoryline" => overlay_bridge::show_panel(overlay_bridge::PANEL_STORYLINE),
        "ccBtnAllLayouts" | "ccMenuAllLayouts" => overlay_bridge::show_panel(overlay_bridge::PANEL_LAYOUTS),
        "ccBtnLibraryIcons" => overlay_bridge::show_panel(overlay_bridge::PANEL_ICONS),
        "ccBtnTitleSlide" | "ccMenuTitleSlide" => insert(id, |host| host.insert_title_slide()),
        "ccBtnAgenda" | "ccBtnAgendaSlide" | "ccMenuAgenda" => insert(id, |host| host.insert_agenda()),
        "ccBtnSectionChapter" | "ccMenuNewSection" => insert(id, |host| host.insert_chapter(0)),
        "ccBtnSectionSub" => insert(id, |host| host.insert_chapter(1)),
        "ccBtnSectionUp" => edit(id, |host| host.set_chapter_level(0)),
        "ccBtnSectionDown" => edit(id, |host| host.set_chapter_level(1)),
        "ccBtnSmartPainter" => edit(id, |host| host.paint_selection()),
        "ccBtnScale" => show_dialog(|host| Ok(host.scale_dialog())),
        "ccBtnTextField" => show_dialog(|host| Ok(host.text_field_dialog())),
        "ccBtnCleanUp" => show_dialog(MacPowerPointHost::clean_up_dialog),
        "ccBtnSaveSlides" => show_dialog(MacPowerPointHost::save_slides_dialog),
        "ccBtnSendSlides" | "ccBtnSendSlidesSelected" => show_dialog(MacPowerPointHost::send_slides_dialog),
        "ccBtnExternalData" => show_dialog(MacPowerPointHost::csv_dialog),
        "ccBtnNewExcelLink" => show_dialog(MacPowerPointHost::excel_dialog),
        "ccBtnDataLinks" => show_dialog(MacPowerPointHost::data_links_dialog),
        "ccBtnCopyForThinkCell" => edit(id, MacPowerPointHost::copy_for_thinkcell),
        "ccBtnConvertChart" | "ccMenuConvertChart" => show_dialog(|host| host.convert_dialog(true)),
        "ccBtnConvertSlide" | "ccMenuConvertSlide" => show_dialog(|host| host.convert_dialog(false)),
        "ccBtnConvertDeck" | "ccMenuConvertDeck" => edit(id, MacPowerPointHost::ask_to_convert),
        "ccBtnDecimal" => show_dialog(|host| host.decimal_dialog(None)),
        "ccBtnLanguage" | "ccBtnLanguageDeck" => show_dialog(|host| Ok(host.language_dialog())),
        "ccBtnReplaceFont" | "ccBtnReplaceFontDeck" => show_dialog(|host| host.font_dialog()),
        "ccBtnHighlight" | "ccMenuHighlight" => edit(id, MacPowerPointHost::highlight_selection),
        "ccBtnNewTheme" => show_dialog(|host| Ok(host.theme_dialog())),
        "ccBtnThemesFolder" => edit(id, MacPowerPointHost::open_themes_folder),
        "ccBtnAddStyle" => show_dialog(|host| Ok(host.style_dialog())),
        "ccBtnAbout" => overlay_bridge::show_panel(overlay_bridge::PANEL_ABOUT),
        "ccBtnHelp" => overlay_bridge::show_panel(overlay_bridge::PANEL_SEARCH),
        "ccBtnCheck" => overlay_bridge::show_panel(overlay_bridge::PANEL_CHECKS),
        "ccBtnCite" => overlay_bridge::show_panel(overlay_bridge::PANEL_REFERENCES),
        "ccBtnCiteAdd" => overlay_bridge::show_panel(overlay_bridge::PANEL_CITE),
        "ccBtnTips" => steps::bring_back(),
        "ccLineNone" => edit(id, |host| host.set_selection_line(Some(0.0), None)),
        "ccLineSolid" => edit(id, |host| host.set_selection_line(None, Some(MSO_LINE_SOLID))),
        "ccLineDashed" => edit(id, |host| host.set_selection_line(None, Some(MSO_LINE_DASH))),
        "ccBtnHostStatus" => {
            with_host(|host| {
                let t = host.active_slide_transform();
                let snap = host.selection_snapshot();
                write_log_line(&format!(
                    "event=host_status transform={t:?} shapes={}",
                    snap.as_ref().map(|s| s.shapes.len()).unwrap_or(0)
                ));
                let version = HOST_VERSION.to_string_lossy();
                note(&format!("ConsultingCraft {version} is running in PowerPoint {}. The details are in its log.", ppt_version()));
            });
        }
        // `ccLineW150` sets a 1.5 pt line; `ccSym_2713` types a tick; `ccMap_europe` comes from the panel of the maps.
        _ => {
            if let Some(look) = id.strip_prefix("ccLook_").map(Look::from_id).filter(|look| look.is_known()) {
                edit(id, |host| host.set_look(look, false));
            } else if id.starts_with("ccLookOwn_") {
                match own_themes::shown(id) {
                    Some(look) => edit(id, |host| host.set_look(look, false)),
                    None => tell(id, &hint("This theme is not in the menu any more. Open the menu again.")),
                }
            } else if let Some(style) = own_styles::behind(id) {
                edit(id, |host| host.set_style(&style));
            } else if let Some((part, ..)) = parts::PARTS.into_iter().find(|(_, end, ..)| id.strip_prefix("ccBtnPart").or(id.strip_prefix("ccMenuPart")) == Some(*end)) {
                insert(id, |host| host.insert_part(part));
            } else if let Some(family) = figure_family(id) {
                insert_figure(id, family);
            } else if let Some(layout) = slide_layout(id) {
                insert(id, |host| host.insert_layouts(&[layout.id().into()]).map(|_| ()));
            } else if let Some(place) = id.strip_prefix("ccMap_") {
                insert(id, |host| host.insert_map(place));
            } else if let Some(symbol) = id.strip_prefix("ccSym_").and_then(|hex| char::from_u32(u32::from_str_radix(hex, 16).ok()?)) {
                edit(id, |host| host.insert_symbol(&symbol.to_string()));
            } else if let Some(i) = decoration_button(id) {
                insert(id, |host| host.decorate_selection(KINDS[i]));
            } else if let Some((what, _)) = axis_button(id) {
                edit(id, |host| host.axes_from_ribbon(what));
            } else if let Some(w) = id.strip_prefix("ccLineW").and_then(|n| n.parse::<f64>().ok()) {
                edit(id, |host| host.set_selection_line(Some(w / 100.0), None));
            } else if let Some((name, group)) = tools::of_powerpoint(id) {
                // A list or a field cannot be opened from here.
                edit(id, |host| if host.press(id) { Ok(()) } else { Err(hint(&format!("{name} is in the ConsultingCraft tab, under {group}."))) });
            } else if let Some(name) = tools::not_ready(id) {
                note(&format!("{name} is not ready yet."));
            } else {
                return false;
            }
        }
    }
    true
}

/// The slide, the chart or diagram to show the numbers or the list of, and whether it is a diagram: the selected one, or
/// the only one of the slide. 0 when there is none.
fn workbook_of(snap: &SelectionSnapshot) -> Result<(u32, u32, bool), HostError> {
    let what = Needed::ChartOrDiagram;
    let selected = snap.selected_shape_ids.iter().filter_map(|id| snap.shapes.iter().find(|s| s.shape_id == *id));
    let selected = waiting::those_that_do(what, selected);
    let found = match (selected.first(), &waiting::those_that_do(what, &snap.shapes)[..]) {
        (Some(one), _) | (None, [one]) => (one.shape_id, arrange::tag(one, figures::TAG_FIGURE).is_some()),
        (None, []) => (0, false),
        _ => return Err(HostError::Missing { what, say: "Click the chart or the diagram you want to edit.".into() }),
    };
    Ok((snap.active_slide_id, found.0, found.1))
}

/// Position in `KINDS` of what a button of the "Add to Chart" menus adds.
fn decoration_button(id: &str) -> Option<usize> {
    let name = id.strip_prefix("ccBtnDeco").or(id.strip_prefix("ccMenuDeco"))?;
    ["Cagr", "Diff", "SeriesDiff", "ValueLine", "Bracket", "SeriesBracket", "AxisBreak"].iter().position(|n| *n == name)
}

/// The entry of the submenu *Axes and Legend* behind `ccBtnAxis…` of the tab and `ccMenuAxis…` of the Insert tab, and
/// the bit of `RibbonState::axes` it needs.
fn axis_button(id: &str) -> Option<(&str, u8)> {
    use axis::*;
    let name = id.strip_prefix("ccBtnAxis").or(id.strip_prefix("ccMenuAxis"))?;
    let needs = match name {
        "Value" | "Largest" | "Smallest" | "Step" => HAS_SCALE,
        "Legend" => HAS_SERIES,
        "Automatic" => SET_BY_HAND,
        "SameScale" => TWO_CHARTS,
        "Unit0" | "Unit1" | "Unit2" | "Unit3" | "Unit6" => HAS_AMOUNTS,
        _ => return None,
    };
    Some((name, needs))
}

/// Whether an on/off button is on.
fn ribbon_pressed(id: &str, state: Option<RibbonState>) -> bool {
    let RibbonState { same: [width, height], axes, .. } = state.unwrap_or_default();
    match id {
        "ccBtnSameWidth" | "ccBtnTabSameWidth" => width,
        "ccBtnSameHeight" | "ccBtnTabSameHeight" => height,
        "ccBtnSameSize" | "ccBtnTabSameSize" => width && height,
        "ccBtnAxisValue" | "ccMenuAxisValue" => axes & axis::AXIS_ON != 0,
        "ccBtnAxisLegend" | "ccMenuAxisLegend" => axes & axis::LEGEND_ON != 0,
        _ => false,
    }
}

/// The layout behind `ccBtnSlide…` of the tab and `ccMenuSlide…` of the Insert tab.
fn slide_layout(id: &str) -> Option<layouts::SlideLayout> {
    let end = id.strip_prefix("ccBtnSlide").or(id.strip_prefix("ccMenuSlide"))?;
    layouts::SlideLayout::ALL.into_iter().find(|layout| format!("{layout:?}") == end)
}

/// The figure behind `ccBtnDiagram…` of the tab and `ccMenuDiagram…` of the Insert tab.
fn figure_family(id: &str) -> Option<Family> {
    let end = id.strip_prefix("ccBtnDiagram").or(id.strip_prefix("ccMenuDiagram"))?;
    Family::ALL.into_iter().find(|family| format!("{family:?}") == end)
}

/// A new figure, and its panel.
fn insert_figure(id: &str, family: Family) {
    let new = |host: &MacPowerPointHost| if host.leave_text() && waiting::put_off() { Ok(None) } else { host.insert_figure(family).map(Some) };
    match with_host(new) {
        Some(Ok(Some((slide_id, shape_id)))) => overlay_bridge::open_figure(slide_id, shape_id),
        Some(Err(err)) => tell(id, &err),
        _ => {}
    }
}

fn ribbon_enabled(id: &str, state: Option<RibbonState>) -> bool {
    let Some(state) = state else { return true };
    if let Some(i) = decoration_button(id) {
        return state.decorations & (1 << i) != 0;
    }
    if let Some((_, needs)) = axis_button(id) {
        return state.axes & needs != 0;
    }
    match id {
        "ccBtnSwap" | "ccBtnTabSwap" => state.objects == 2,
        "ccBtnSameWidth" | "ccBtnTabSameWidth" | "ccBtnSameHeight" | "ccBtnTabSameHeight" | "ccBtnSameSize"
        | "ccBtnTabSameSize" => state.objects >= 2 || ribbon_pressed(id, Some(state)),
        "ccBtnSmartPainter" => state.plain >= 2,
        "ccBtnScale" => state.objects >= 1,
        "ccBtnDistributeH" | "ccBtnDistributeV" => state.objects >= 3,
        "ccBtnAlignLeft" | "ccBtnAlignCenter" | "ccBtnAlignRight" | "ccBtnAlignTop"
        | "ccBtnAlignMiddle" | "ccBtnAlignBottom" => state.objects >= 1,
        "ccMenuLine" => state.plain >= 1,
        "ccBtnSmartConnector" => state.plain >= 2,
        "ccMenuTabDecor" | "ccMenuDecor" => state.decorations != 0,
        "ccMenuTabAxes" | "ccMenuAxes" => state.axes != 0,
        "ccMenuTabUnit" | "ccMenuUnit" => state.axes & axis::HAS_AMOUNTS != 0,
        "ccBtnFitText" => state.text,
        "ccBtnOpenDatasheet" => state.has_data || state.figure,
        "ccBtnExternalData" | "ccBtnNewExcelLink" | "ccBtnHighlight" | "ccMenuHighlight" | "ccBtnCopyForThinkCell" => state.has_data,
        "ccBtnConvertChart" | "ccMenuConvertChart" => state.thinkcell,
        "ccBtnSectionUp" => !state.is_fixed && state.chapter != Some(0),
        "ccBtnSectionDown" => !state.is_fixed && state.chapter != Some(1),
        _ => true,
    }
}

/// Asks PowerPoint to redraw the ribbon only when a button would change.
pub(crate) fn set_ribbon_state(state: Option<RibbonState>) {
    if RIBBON_STATE.with(|cell| cell.replace(state)) != state {
        redraw_ribbon();
    }
}

pub(crate) fn redraw_ribbon() {
    RIBBON.with(|cell| {
        if let Some(ribbon) = cell.borrow().as_ref() {
            if let Err(err) = ribbon.call_method("Invalidate", &[]) {
                write_log_line(&format!("event=ribbon_invalidate_err {err}"));
            }
        }
    });
}

#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_enabled(control_id: *const c_char) -> i32 {
    catch_unwind(|| ribbon_enabled(&cstr_to_string(control_id), RIBBON_STATE.with(Cell::get)) as i32).unwrap_or(1)
}

#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_pressed(control_id: *const c_char) -> i32 {
    catch_unwind(|| ribbon_pressed(&cstr_to_string(control_id), RIBBON_STATE.with(Cell::get)) as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_visible(control_id: *const c_char) -> i32 {
    let is_shown = |id: &str| own_themes::at_place(id).is_some() || own_styles::is_shown(id);
    catch_unwind(|| is_shown(&cstr_to_string(control_id)) as i32).unwrap_or(0)
}

/// Fills `units` with the label in UTF-16 and returns how many of its `room` places it took.
#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_label(control_id: *const c_char, units: *mut u16, room: i32) -> i32 {
    let result = catch_unwind(|| {
        let id = cstr_to_string(control_id);
        let label = own_themes::label(&id).or_else(|| own_styles::label(&id))?;
        Some(put_units(&label, units, room))
    });
    result.ok().flatten().unwrap_or(0)
}

/// VBA takes a text back letter by letter, so that no accent gets lost.
fn put_units(text: &str, units: *mut u16, room: i32) -> i32 {
    if units.is_null() || room <= 0 {
        return 0;
    }
    let units = unsafe { std::slice::from_raw_parts_mut(units, room as usize) };
    units.iter_mut().zip(text.encode_utf16()).map(|(place, unit)| *place = unit).count() as i32
}

#[no_mangle]
pub extern "C" fn cc_xl_auto_open(app: *mut c_void) -> i32 {
    catch_unwind(|| i32::from(xl::open(app))).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cc_xl_auto_close() {
    let _ = catch_unwind(xl::close);
}

#[no_mangle]
pub extern "C" fn cc_xl_workbook_changed(book: *mut c_void) {
    let _ = catch_unwind(|| xl::changed(book));
}

#[no_mangle]
pub extern "C" fn cc_xl_workbook_closing(book: *mut c_void) {
    let _ = catch_unwind(|| xl::closing(book));
}

/// Returns how many letters of what went wrong are in `units`, 0 when nothing did.
#[no_mangle]
pub extern "C" fn cc_xl_ribbon_action(control_id: *const c_char, units: *mut u16, room: i32) -> i32 {
    catch_unwind(|| {
        let id = cstr_to_string(control_id);
        write_log_line(&format!("event=cc_xl_ribbon_action control_id={id}"));
        xl::click(&id).map_or_else(|why| put_units(&why, units, room), |()| 0)
    })
    .unwrap_or(0)
}

/// Excel's `=TCROUND`: `values` and `rounded` hold the range row by row. Returns 1 when done.
#[no_mangle]
pub extern "C" fn cc_xl_tcround(values: *const f64, rows: i32, columns: i32, digits: i32, rounded: *mut f64) -> i32 {
    let size = i64::from(rows) * i64::from(columns);
    if values.is_null() || rounded.is_null() || rows < 1 || columns < 1 || size > 100_000 {
        return 0;
    }
    catch_unwind(|| {
        let values = unsafe { std::slice::from_raw_parts(values, size as usize) };
        let out = xl::tc_round(values, columns as usize, digits);
        unsafe { std::ptr::copy_nonoverlapping(out.as_ptr(), rounded, out.len()) };
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cc_ppt_ribbon_action(control_id: *const c_char, control: *mut c_void) {
    let _ = catch_unwind(|| {
        let id = cstr_to_string(control_id);
        let pid = std::process::id();
        let pver = ppt_version();
        let app_ptr = APP_PTR.load(Ordering::SeqCst);
        let ctrl_ptr = control as usize;
        let ctrl_non_null = !control.is_null();
        write_log_line(&format!(
            "event=cc_ppt_ribbon_action control_id={id} pid={pid} ppt_version=\"{pver}\" app_ptr=0x{app_ptr:x} control_ptr=0x{ctrl_ptr:x} control_non_null={ctrl_non_null}"
        ));

        click(&id);
        overlay_bridge::refresh_overlay();
    });
}

/// PowerPoint's own layer and align commands would pull a chart apart.
/// Returns `true` when a chart is selected and the command was carried out on it as a whole.
fn run_command_on_chart(id: &str) -> bool {
    type Command = Box<dyn FnOnce(&MacPowerPointHost) -> Result<(), HostError>>;
    let layer = |l: Layer| -> Command { Box::new(move |host| host.layer_selection(l)) };
    let arrange = |a: Arrange| -> Command { Box::new(move |host| host.arrange_selection(a)) };
    let command = match id {
        "ObjectBringToFront" => layer(Layer::Front),
        "ObjectSendToBack" => layer(Layer::Back),
        "ObjectBringForward" => layer(Layer::Forward),
        "ObjectSendBackward" => layer(Layer::Backward),
        "ObjectsAlignLeftSmart" => arrange(Arrange::Left),
        "ObjectsAlignCenterHorizontalSmart" => arrange(Arrange::Center),
        "ObjectsAlignRightSmart" => arrange(Arrange::Right),
        "ObjectsAlignTopSmart" => arrange(Arrange::Top),
        "ObjectsAlignMiddleVerticalSmart" => arrange(Arrange::Middle),
        "ObjectsAlignBottomSmart" => arrange(Arrange::Bottom),
        "AlignDistributeHorizontally" => arrange(Arrange::DistributeHorizontally),
        "AlignDistributeVertically" => arrange(Arrange::DistributeVertically),
        _ => return false,
    };
    if !with_host(|host| host.chart_is_selected().unwrap_or(false)).unwrap_or(false) {
        return false;
    }
    edit(id, command);
    true
}

#[no_mangle]
pub extern "C" fn cc_ppt_command_repurpose(control_id: *const c_char, control: *mut c_void) -> i32 {
    let result = catch_unwind(|| {
        let id = cstr_to_string(control_id);
        let pid = std::process::id();
        let ctrl_ptr = control as usize;
        write_log_line(&format!(
            "event=cc_ppt_command_repurpose control_id={id} pid={pid} control_ptr=0x{ctrl_ptr:x}"
        ));
        waiting::stop();
        let handled = run_command_on_chart(&id);
        overlay_bridge::refresh_overlay();
        handled as i32
    });
    result.unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cc_ppt_context_menu_action(control_id: *const c_char, control: *mut c_void) {
    let _ = catch_unwind(|| {
        let id = cstr_to_string(control_id);
        let pid = std::process::id();
        let ctrl_ptr = control as usize;
        write_log_line(&format!(
            "event=cc_ppt_context_menu_action control_id={id} pid={pid} control_ptr=0x{ctrl_ptr:x}"
        ));

        waiting::stop();
        with_host(|host| match id.as_str() {
            "ccCtxShapeStyle" | "ccCtxGroupStyle" => {
                if let Err(err) = host.color_selection(BRAND_NAVY_RGB) {
                    tell(&id, &err);
                }
            }
            _ => {}
        });
        overlay_bridge::refresh_overlay();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{attr, ribbon};
    use crate::art::tests::{fake_host, times, with_fake};
    use crate::overlay_bridge::tests::NOTES;
    use cc_charts::figure::Make;

    #[test]
    #[cfg(target_os = "macos")]
    fn a_date_is_written_in_the_language_of_the_deck() {
        let noon = 819_720_000.0;
        let dates = [1033, 2057, 1031, 3082].map(|language| cf::long_date(language, noon).unwrap());
        assert_eq!(dates, ["December 23, 2026", "23 December 2026", "23. Dezember 2026", "23 de diciembre de 2026"]);
        assert_eq!([0, 1024].map(|language| cf::long_date(language, noon)), [None, None], "a text without a language");
        assert!(today_in(1033).unwrap().contains(", 2"));
    }
    use std::ffi::CStr;

    #[test]
    fn host_version_returns_expected_semver() {
        let ptr = cc_host_version();
        assert!(!ptr.is_null());
        let ver = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap();
        assert_eq!(ver, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_axis_menu_follows_the_selected_chart() {
        use crate::axis::{AXIS_ON, HAS_AMOUNTS, HAS_SCALE, HAS_SERIES, LEGEND_ON, SET_BY_HAND, TWO_CHARTS};
        let state = |axes| Some(RibbonState { axes, ..RibbonState::default() });
        let needs = [("Value", HAS_SCALE), ("Largest", HAS_SCALE), ("Smallest", HAS_SCALE), ("Step", HAS_SCALE), ("Legend", HAS_SERIES), ("Automatic", SET_BY_HAND), ("SameScale", TWO_CHARTS), ("Unit0", HAS_AMOUNTS), ("Unit6", HAS_AMOUNTS)];
        for (name, bit) in needs {
            for id in [format!("ccBtnAxis{name}"), format!("ccMenuAxis{name}")] {
                assert!(ribbon_enabled(&id, state(bit)) && !ribbon_enabled(&id, state(!bit)), "{id}");
            }
        }
        for (menu, unit) in [("ccMenuTabAxes", "ccMenuTabUnit"), ("ccMenuAxes", "ccMenuUnit")] {
            assert!(ribbon_enabled(menu, state(HAS_SERIES)) && !ribbon_enabled(menu, state(0)));
            assert!(ribbon_enabled(unit, state(HAS_AMOUNTS)) && !ribbon_enabled(unit, state(!HAS_AMOUNTS)));
        }
        assert!(ribbon_pressed("ccBtnAxisValue", state(AXIS_ON)) && !ribbon_pressed("ccBtnAxisValue", state(HAS_SCALE)));
        assert!(ribbon_pressed("ccMenuAxisLegend", state(LEGEND_ON)) && !ribbon_pressed("ccMenuAxisLegend", state(HAS_SERIES)));
        assert!(!run_ribbon_action("ccBtnAxisNoSuchThing"));
    }

    #[test]
    fn every_ribbon_control_has_an_action_a_label_and_a_tooltip() {
        let elements = ribbon();
        let mut ids = std::collections::BTreeSet::new();
        let mut actions = 0;
        for (name, attrs) in &elements {
            let Some(id) = attr(attrs, "id") else { continue };
            assert!(ids.insert(id), "id used twice: {id}");
            if matches!(*name, "button" | "toggleButton" | "menu") {
                // With both, PowerPoint does not load the ribbon.
                assert!(attr(attrs, "label").is_some() != attr(attrs, "getLabel").is_some(), "{id} has no label for VoiceOver");
                assert!(attr(attrs, "screentip").is_some() && attr(attrs, "supertip").is_some(), "{id} has no tooltip");
            }
            if *name == "button" {
                // A button for a later milestone is greyed out and says so.
                let planned = attr(attrs, "enabled") == Some("false");
                assert_eq!(planned, attr(attrs, "onAction").is_none(), "{id}");
                assert_eq!(planned, attr(attrs, "screentip").unwrap().ends_with("(not ready yet)"), "{id}");
            }
            // PowerPoint for Mac calls a macro with other arguments for an on/off button.
            let is_toggle = *name == "toggleButton";
            assert_eq!(is_toggle, attr(attrs, "getPressed") == Some("CC_GetPressed"), "{id}");
            if attr(attrs, "onAction") == Some(if is_toggle { "CC_OnRibbonToggle" } else { "CC_OnRibbonAction" }) {
                assert!(run_ribbon_action(id), "{id} does nothing when clicked");
                actions += 1;
            }
            // A button that can be greyed out must have a rule, and the other way round.
            let states = [RibbonState::default(), RibbonState { is_fixed: true, ..RibbonState::default() }];
            let has_rule = states.into_iter().any(|state| !ribbon_enabled(id, Some(state)));
            assert_eq!(attr(attrs, "getEnabled").is_some(), has_rule, "{id}");
        }
        assert!(actions > 30, "only {actions} actions found, the reader is broken");
        // Dropped as duplicates or without a visible effect; see docs/RIBBON-EVALUATION.md.
        for id in ["ccBtnInsertOverlay", "ccBtnFmtBrandNavy", "ccBtnFmtSameSize", "ccCtxShapeInspector", "ccCtxTextStyle"] {
            assert!(!ids.contains(id) && !run_ribbon_action(id), "{id} is back");
        }
        assert!(!run_ribbon_action("ccBtnNoSuchThing"));
    }

    /// The picture that the user picked on 2026-12-24, control by control. Duplicates of other tabs are on purpose:
    /// this tab must hold everything needed to format a slide, and fit a screen of 1,440 points.
    #[test]
    fn main_tab_matches_the_approved_picture() {
        let picture: &[(&str, &[&str])] = &[
            // The user, 2026-12-24: agenda and section slides share a button.
            // The user, 2026-12-25: Slide Layouts and Library became one button.
            ("Structure", &["SlideNewGallery", "Paste", "FormatPainter", "ccSplitAgenda", "ccBtnLibrary", "ccMenuTabParts", "ccBtnCite", "ccBtnCiteAdd"]),
            (
                "Elements",
                &[
                    "ccMenuTabCharts", "ccMenuTabDiagrams", "TextBoxInsert", "ccBtnSmartText", "ccBtnPentagon",
                    "ShapeRoundedRectangle", "ShapeElbowConnector", "ccBtnSmartConnector", "ccBtnHarveyBall", "ccBtnCheckbox",
                    "ShapeStraightConnectorArrow", "ShapeStraightConnector", "ccBtnSmartTable", "PictureInsertFromFilePowerPoint",
                    "ccMenuLine", "TableInsertGallery", "ShapesInsertGallery",
                ],
            ),
            (
                "Data",
                &["ccBtnDataLinks", "ccBtnOpenDatasheet", "ccBtnNewExcelLink", "ccBtnExternalData", "ccBtnLinkedSlide", "ccBtnTextField"],
            ),
            (
                "Text",
                &[
                    "Font", "FontSize", "BulletsGallery", "NumberingGallery", "Bold", "Italic", "Underline", "Subscript", "Superscript",
                    "ccMenuSymbol", "AlignLeft", "AlignCenter", "AlignRight", "IndentDecrease", "IndentIncrease",
                    "LineSpacingGalleryPowerPoint", "TextAlignGallery", "ParagraphDialog",
                ],
            ),
            (
                "Layout",
                &[
                    "ObjectBringForwardMenu", "ccBtnTabSameWidth", "ShapeHeight", "ccBtnAlignLeft", "ccBtnAlignCenter", "ccBtnAlignRight",
                    "ObjectSendBackwardMenu", "ccBtnTabSameHeight", "ShapeWidth", "ccBtnAlignTop", "ccBtnAlignMiddle", "ccBtnAlignBottom",
                    "SelectionPane", "ccBtnTabSameSize", "ccBtnFitText", "ccBtnTabSwap", "ccBtnScale", "ccBtnSmartPainter",
                    "ccBtnDistributeH", "ccBtnDistributeV",
                ],
            ),
            (
                "Color and Quality",
                &[
                    "ccMenuTheme", "ShapeFillColorPicker", "ShapeOutlineColorPicker", "FontColorPicker", "ccBtnCleanUp", "ccBtnCheck", "ccBtnDecimal",
                    "ccSplitLanguage", "ccSplitReplaceFont",
                ],
            ),
            (
                "Share and Help",
                &[
                    "ReviewNewComment", "ccSplitSend", "ccBtnSendSlides", "ccBtnSendSlidesSelected", "ccBtnCopyForThinkCell", "ccBtnSaveSlides", "ccBtnVideo", "ccBtnHelp", "ccBtnTips", "ccBtnAbout",
                    "ccBtnToggleOverlay", "ccMenuTraining",
                ],
            ),
        ];
        let elements = ribbon();
        let start = elements.iter().position(|(_, a)| attr(a, "id") == Some("ccTabMain")).unwrap();
        let mut tab: Vec<(&str, Vec<&str>)> = Vec::new();
        for (name, attrs) in elements[start + 1..].iter().take_while(|(name, _)| *name != "tab" && *name != "tabSet") {
            if *name == "group" {
                tab.push((attr(attrs, "label").unwrap(), Vec::new()));
            } else if let Some(id) = attr(attrs, "idMso").or(attr(attrs, "id")) {
                tab.last_mut().unwrap().1.push(id);
            }
        }
        // Words beside the small ones made it too wide.
        let ours = elements[start + 1..].iter().take_while(|(name, _)| *name != "tabSet");
        let with_words = ours.filter(|(_, a)| attr(a, "size") == Some("normal") && attr(a, "showLabel") != Some("false"));
        assert_eq!(with_words.count(), 0);
        assert_eq!(tab.iter().map(|g| g.0).collect::<Vec<_>>(), picture.iter().map(|g| g.0).collect::<Vec<_>>());
        for ((group, wanted), (_, have)) in picture.iter().zip(&tab) {
            // Extra controls may sit in between; those of the picture keep its order.
            let mut rest = have.iter();
            for id in *wanted {
                assert!(rest.any(|h| h == id), "{group}: {id} is missing or out of order in {have:?}");
            }
        }
    }

    #[test]
    fn both_chart_menus_offer_the_same_charts() {
        let elements = ribbon();
        let charts = |prefix: &str| -> Vec<(String, &str, &str)> {
            let own = elements.iter().filter_map(|(_, a)| Some((attr(a, "id")?.strip_prefix(prefix)?.to_string(), attr(a, "label")?, attr(a, "image")?)));
            own.collect()
        };
        assert_eq!(charts("ccMenuChart").iter().filter(|c| c.0 != "s").collect::<Vec<_>>(), charts("ccBtnChart").iter().collect::<Vec<_>>());
        for label in ["Pie", "Doughnut", "Scatter", "Bubble", "Gantt", "Forest Plot", "Kaplan-Meier", "Map…"] {
            assert!(charts("ccBtnChart").iter().any(|c| c.1 == label), "{label} is missing");
        }
    }

    #[test]
    fn the_theme_button_offers_every_theme_and_nothing_else() {
        let elements = ribbon();
        let start = elements.iter().position(|(_, a)| attr(a, "id") == Some("ccMenuTheme")).unwrap();
        let menu = elements[start + 1..].iter().take_while(|(name, _)| *name != "/menu>");
        let ids: Vec<&str> = menu.filter_map(|(_, a)| attr(a, "id")).collect();
        let (ids, styles) = ids.split_at(ids.iter().position(|id| *id == "ccSepDiagramStyle").unwrap());
        let (ours, rest) = ids.split_at(Look::ALL.len());
        for (look, id) in Look::ALL.iter().zip(ours) {
            assert_eq!(*id, format!("ccLook_{}", look.id()));
            let (_, attrs) = elements.iter().find(|(_, a)| attr(a, "id") == Some(id)).unwrap();
            assert_eq!(attr(attrs, "label"), Some(look.style().name.as_str()));
            assert!(ribbon_enabled(id, Some(RibbonState::default())), "the whole deck changes with nothing selected");
        }
        assert!(rest.iter().all(|id| id.starts_with("ccLookOwn_") || ["ccBtnNewTheme", "ccBtnThemesFolder"].contains(id)), "{rest:?}");
        let makes = ["theme"].into_iter().chain(Make::ours().iter().map(|(id, _)| *id)).chain(["plain"]).map(|id| format!("ccMake_{id}"));
        let places = (1..=own_styles::PLACES).map(|i| format!("ccMakeOwn_{i}"));
        assert_eq!(styles[1..], makes.chain(places).chain(["ccBtnAddStyle".into()]).collect::<Vec<_>>());
        // Fill, border and text color stand beside it, and they are the ones of PowerPoint.
        let after: Vec<&str> = elements[start..].iter().filter_map(|(_, a)| attr(a, "idMso")).take(3).collect();
        assert_eq!(after, ["ShapeFillColorPicker", "ShapeOutlineColorPicker", "FontColorPicker"]);
    }

    #[test]
    fn make_section_is_on_for_every_slide_that_can_become_one() {
        let on = |chapter, is_fixed| {
            let state = Some(RibbonState { chapter, is_fixed, ..RibbonState::default() });
            ["ccBtnSectionUp", "ccBtnSectionDown"].map(|id| ribbon_enabled(id, state))
        };
        assert_eq!(on(None, false), [true, true]);
        assert_eq!(on(Some(0), false), [false, true]);
        assert_eq!(on(Some(1), false), [true, false]);
        assert_eq!(on(None, true), [false, false]);
    }

    /// PowerPoint keeps the steps of a typing open until the cursor leaves the text. They would lie on top of our own.
    #[test]
    fn a_text_is_closed_before_something_new_comes_and_stays_open_for_what_goes_into_it() {
        const TYPING: &[(&str, i32)] = &[("Type", 3), ("ViewType", 9), ("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("SlideWidth", 960), ("SlideHeight", 540)];
        let before_our_step = |id: &str| {
            let (calls, _) = with_fake(None, TYPING, |app| {
                if id == "+" {
                    let _ = fake_host(app).apply_shape_batch(&[cc_office_com::ShapeOp::AddNext { shape_id: 2, axis: 1 }]);
                    return;
                }
                ACTIVE_HOST.set(Some(fake_host(app)));
                assert!(run_ribbon_action(id), "{id}");
                ACTIVE_HOST.set(None);
            });
            let step = calls.iter().position(|call| call.0 == "Run").unwrap_or_else(|| panic!("{id} opens no step"));
            times(&calls[..step], "Select")
        };
        for id in ["ccBtnChartStackedCol", "ccBtnSmartTable", "ccBtnSmartText", "ccBtnPentagon", "ccBtnCheckbox", "ccBtnHarveyBall", "ccBtnPartSticker", "+"] {
            assert_eq!(before_our_step(id), 1, "{id}");
        }
        assert_eq!(before_our_step("ccSym_2713"), 0, "a sign goes to the cursor");
    }

    /// PowerPoint writes the last step of a typing only after our call. What came in the same call lay below it.
    #[test]
    fn something_new_waits_until_powerpoint_has_closed_the_text() {
        const TYPING: &[(&str, i32)] = &[("Type", 3), ("ViewType", 9), ("Count", 0), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("SlideWidth", 960), ("SlideHeight", 540), ("FirstSlideNumber", 1)];
        const LEFT: &[(&str, i32)] = &[("Type", 2), ("ViewType", 9), ("Count", 0), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("SlideWidth", 960), ("SlideHeight", 540), ("FirstSlideNumber", 1)];
        const ELSEWHERE: &[(&str, i32)] = &[("Type", 2), ("ViewType", 9), ("Count", 0), ("SlideID", 8), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("SlideWidth", 960), ("SlideHeight", 540), ("FirstSlideNumber", 1)];
        let steps = |numbers, run: &dyn Fn()| {
            let (calls, _) = with_fake(None, numbers, |app| {
                crate::art::tests::fake_says(numbers, &[("FullName", "/Plan.pptx")]);
                ACTIVE_HOST.set(Some(fake_host(app)));
                run();
                ACTIVE_HOST.set(None);
            });
            times(&calls, "Run")
        };
        let look = || drop(overlay_bridge::tests::look());
        let settle = || std::thread::sleep(std::time::Duration::from_millis(130));
        for (id, then, runs) in [("ccBtnSmartTable", LEFT, 1), ("ccBtnDiagramWheel", LEFT, 1), ("ccBtnSmartTable", TYPING, 1), ("ccBtnSmartTable", ELSEWHERE, 0)] {
            assert_eq!(steps(TYPING, &|| click(id)), 0, "{id} comes too early");
            assert_eq!(steps(LEFT, &look), 0, "{id} comes too early");
            settle();
            let looks: Vec<usize> = (0..6).map(|_| steps(then, &look)).collect();
            assert_eq!((looks[0], looks.iter().sum::<usize>()), (0, runs), "{id}: {looks:?}");
        }
        assert_eq!(steps(LEFT, &|| click("ccBtnSmartTable")), 1, "with no open text it comes at once");
    }

    /// What was typed into the title of a title slide or a section slide, we undo and write again in a step of our own. A
    /// table that came first lay below it, and the first ⌘Z changed nothing.
    #[test]
    fn a_new_table_comes_in_a_call_of_its_own_after_the_typed_title() {
        type Texts = &'static [(&'static str, &'static str)];
        const LEFT: &[(&str, i32)] = &[("Type", 2), ("ViewType", 9), ("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("HasTextFrame", -1), ("HasText", -1), ("SlideWidth", 960), ("SlideHeight", 540), ("FirstSlideNumber", 1), ("FirstSlide", 1)];
        const TYPING: &[(&str, i32)] = &[("Type", 3), ("ViewType", 9), ("Count", 1), ("SlideID", 7), ("Id", 2), ("Left", 10), ("Top", 10), ("Width", 50), ("Height", 50), ("HasTextFrame", -1), ("HasText", -1), ("SlideWidth", 960), ("SlideHeight", 540), ("FirstSlideNumber", 1), ("FirstSlide", 1)];
        // The slide before the typing, with the typed word, and after our step. The tag holds a stamp of the text.
        const COVER: [Texts; 3] = [
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", "title"), ("Name", "CC_FIELD"), ("Value", "cover_title 60 25a2cf5e"), ("CC_FIELD", "cover_title 60 25a2cf5e"), ("Text", "Before")],
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", "title"), ("Name", "CC_FIELD"), ("Value", "cover_title 60 25a2cf5e"), ("CC_FIELD", "cover_title 60 25a2cf5e"), ("Text", "After")],
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", "title"), ("Name", "CC_FIELD"), ("Value", "cover_title 60 a7dd3a69"), ("CC_FIELD", "cover_title 60 a7dd3a69"), ("Text", "After")],
        ];
        const CHAPTER: [Texts; 3] = [
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", r#"{"name":"Before","level":0}"#), ("Name", "CC_FIELD"), ("Value", "chapter_name 60 25a2cf5e"), ("CC_FIELD", "chapter_name 60 25a2cf5e"), ("Text", "Before")],
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", r#"{"name":"Before","level":0}"#), ("Name", "CC_FIELD"), ("Value", "chapter_name 60 25a2cf5e"), ("CC_FIELD", "chapter_name 60 25a2cf5e"), ("Text", "After")],
            &[("FullName", "/Plan.pptx"), ("CC_CHAPTER", r#"{"name":"After","level":0}"#), ("Name", "CC_FIELD"), ("Value", "chapter_name 60 a7dd3a69"), ("CC_FIELD", "chapter_name 60 a7dd3a69"), ("Text", "After")],
        ];
        // The number of our steps, and whether Undo was pressed.
        let run = |numbers, texts: Texts, run: &dyn Fn()| {
            let (calls, _) = with_fake(None, numbers, |app| {
                crate::art::tests::fake_says(numbers, texts);
                ACTIVE_HOST.set(Some(fake_host(app)));
                run();
                ACTIVE_HOST.set(None);
            });
            (times(&calls, "Run"), times(&calls, "ExecuteMso") > 0)
        };
        let look = || drop(overlay_bridge::tests::look());
        for (what, [before, typed, after]) in [("title slide", COVER), ("section slide", CHAPTER)] {
            // Undo takes the word at once, or first something that nobody sees. PowerPoint has closed the text by this look.
            for (order, takes_word, settled) in [("same call", true, 1), ("table first", false, 1), ("table later", true, 6)] {
                deck::look_soon();
                assert_eq!(run(LEFT, before, &look), (0, false), "{what}: calm");
                assert_eq!(run(TYPING, typed, &look), (0, false), "{what}: nothing happens while somebody types");
                assert_eq!(run(TYPING, typed, &|| click("ccBtnSmartTable")), (0, false));
                let (mut now, mut steps, mut was_undone) = (typed, Vec::new(), false);
                for i in 0..14 {
                    if i == settled {
                        std::thread::sleep(std::time::Duration::from_millis(130));
                    }
                    let is_ours = take_over::is_taking_over();
                    let (count, is_undo) = run(LEFT, now, &look);
                    was_undone |= is_undo;
                    if count > 0 {
                        steps.push((is_ours, count));
                        now = if is_ours { after } else { now };
                    } else if is_undo && takes_word {
                        now = before;
                    }
                }
                assert!(was_undone, "{what}, {order}: the typed title was not taken over");
                assert_eq!(steps, [(true, 1), (false, 1)], "{what}, {order}: the title, then the table, each in a call of its own");
            }
        }
    }

    #[test]
    fn agenda_and_sections_share_a_button() {
        let elements = ribbon();
        let start = elements.iter().position(|(_, a)| attr(a, "id") == Some("ccSplitAgenda")).unwrap();
        let inside = elements[start + 1..].iter().filter_map(|(_, a)| attr(a, "id"));
        let ids: Vec<&str> = inside.take_while(|id| *id != "ccBtnLibrary").collect();
        let wanted = [
            "ccBtnAgenda", "ccMenuSection", "ccBtnAgendaSlide", "ccSepAgenda", "ccBtnSectionChapter", "ccBtnSectionSub", "ccSepSection",
            "ccBtnSectionUp", "ccBtnSectionDown", "ccSepStoryline", "ccBtnStoryline",
        ];
        assert_eq!(ids, wanted);
    }

    #[test]
    fn both_slide_menus_start_with_the_title_slide() {
        let xml = include_str!("../../../macos/ribbon/customUI14.xml");
        let inside = &xml[xml.find("<menu id=\"ccMenuSlides\"").unwrap()..];
        let first = &inside[inside.find("<button").unwrap()..];
        assert!(first.starts_with("<button id=\"ccMenuTitleSlide\" label=\"Title Slide\" image=\"ccIconSlideTitle\""));
        // The pane behind the Library button, which stands for the menu of our tab.
        let pane = include_str!("../../../macos/OverlayUI/Sources/CCOverlayUI/LibraryPane.swift");
        assert!(pane.split("PaneLayout(action: \"").nth(1).unwrap().starts_with("ccBtnTitleSlide\""));
    }

    #[test]
    fn own_themes_stand_after_ours_and_hide_until_there_are_some() {
        let elements = ribbon();
        let ids: Vec<&str> = elements.iter().filter_map(|(_, a)| attr(a, "id")).collect();
        let first = ids.iter().position(|id| *id == "ccLook_slate").unwrap() + 1;
        let places: Vec<String> = (1..=own_themes::PLACES).map(|i| format!("ccLookOwn_{i}")).collect();
        assert_eq!(ids[first..first + places.len()], places);
        assert_eq!(ids[first + places.len()..][..2], ["ccBtnNewTheme", "ccBtnThemesFolder"]);
        for (_, attrs) in elements.iter().filter(|(_, a)| attr(a, "id").is_some_and(|id| id.starts_with("ccLookOwn_"))) {
            assert_eq!(["getVisible", "getLabel", "image"].map(|key| attr(attrs, key)), [Some("CC_GetVisible"), Some("CC_GetLabel"), Some("ccIconLookOwn")]);
        }
        let mut units = [0; 8];
        assert_eq!((cc_ppt_ribbon_visible(c"ccLookOwn_1".as_ptr()), cc_ppt_ribbon_label(c"ccLookOwn_1".as_ptr(), units.as_mut_ptr(), 8)), (0, 0));
    }

    #[test]
    fn every_diagram_style_says_what_it_is_and_those_from_files_hide_until_there_are_some() {
        let elements = ribbon();
        let of = |id: &str| &elements.iter().find(|(_, a)| attr(a, "id") == Some(id)).unwrap_or_else(|| panic!("{id} is missing")).1;
        assert_eq!(attr(of("ccSepDiagramStyle"), "title"), Some("Diagram Style"));
        for (id, make) in Make::ours() {
            let attrs = of(&format!("ccMake_{id}"));
            assert_eq!(attr(attrs, "label"), Some(make.name.as_str()));
            assert!(attr(attrs, "supertip").unwrap().starts_with(&make.help), "{id}");
        }
        for i in 1..=own_styles::PLACES {
            assert_eq!(["getVisible", "getLabel"].map(|key| attr(of(&format!("ccMakeOwn_{i}")), key)), [Some("CC_GetVisible"), Some("CC_GetLabel")]);
        }
        let mut units = [0; 8];
        assert_eq!((cc_ppt_ribbon_visible(c"ccMakeOwn_1".as_ptr()), cc_ppt_ribbon_label(c"ccMakeOwn_1".as_ptr(), units.as_mut_ptr(), 8)), (0, 0));
        assert!(!run_ribbon_action("ccMake_no_such_style"));
    }

    /// VBA finds out only when it calls, and then it keeps quiet about it.
    #[test]
    fn every_function_the_add_in_asks_for_is_there() {
        let (vba, code) = (include_str!("../../../macos/ribbon/CCBootstrap.bas"), include_str!("lib.rs"));
        let names: Vec<&str> = vba.split("Alias \"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert!(names.len() > 9, "{names:?}");
        for name in names {
            assert!(code.contains(&format!("#[no_mangle]\npub extern \"C\" fn {name}(")), "{name}");
        }
        let xml = include_str!("../../../macos/ribbon/customUI14.xml");
        for call in xml.split('"').filter(|value| value.starts_with("CC_")) {
            assert!(vba.contains(&format!("Public Sub {call}(")), "{call}");
        }
    }

    #[test]
    fn every_function_the_excel_add_in_asks_for_is_there() {
        let vba = include_str!("../../../macos/ribbon/CCExcel.bas");
        let code = include_str!("lib.rs");
        let names: Vec<&str> = vba.split("Alias \"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert!(names.len() > 2, "{names:?}");
        for name in names {
            assert!(code.contains(&format!("#[no_mangle]\npub extern \"C\" fn {name}(")), "{name}");
        }
        let xml = include_str!("../../../macos/ribbon/customUI14.excel.xml");
        for call in xml.split('"').filter(|value| value.starts_with("CC_")) {
            assert!(vba.contains(&format!("Public Sub {call}(")), "{call}");
        }
    }

    #[test]
    fn both_diagram_menus_offer_every_figure_with_a_picture() {
        let elements = ribbon();
        for family in Family::ALL {
            let [tab, insert] = ["ccBtnDiagram", "ccMenuDiagram"].map(|start| {
                let id = format!("{start}{family:?}");
                let (_, attrs) = elements.iter().find(|(_, a)| attr(a, "id") == Some(&id)).unwrap_or_else(|| panic!("{id} is missing"));
                assert_eq!(figure_family(&id), Some(family));
                ["label", "image", "screentip", "supertip"].map(|key| attr(attrs, key).unwrap_or_else(|| panic!("{id} has no {key}")).to_string())
            });
            assert_eq!(tab, insert);
            assert_eq!([tab[0].as_str(), tab[1].as_str()], [family.name(), &format!("ccIconDiagram{family:?}")]);
        }
        let offered = elements.iter().filter(|(name, a)| *name == "button" && attr(a, "id").is_some_and(|id| id.contains("Diagram"))).count();
        assert_eq!(offered, 2 * Family::ALL.len(), "nothing but the figures");
        for menu in ["ccMenuDiagrams", "ccMenuTabDiagrams"] {
            assert_eq!(figure_family(menu), None);
            let (_, a) = elements.iter().find(|(_, a)| attr(a, "id") == Some(menu)).unwrap();
            assert_eq!(attr(a, "visible"), None, "{menu} shows");
        }
    }

    #[test]
    fn both_menus_offer_every_slide_part_with_a_picture() {
        let elements = ribbon();
        for (_, end, label, _) in parts::PARTS {
            for start in ["ccBtnPart", "ccMenuPart"] {
                let id = format!("{start}{end}");
                let (_, attrs) = elements.iter().find(|(_, a)| attr(a, "id") == Some(&id)).unwrap_or_else(|| panic!("{id} is missing"));
                assert_eq!(attr(attrs, "label"), Some(label));
                assert_eq!(attr(attrs, "image"), Some(format!("ccIconPart{end}").as_str()));
            }
        }
    }

    /// The menu of the Insert tab, and the pane behind the Library button.
    #[test]
    fn both_menus_offer_every_slide_layout_with_a_picture() {
        let elements = ribbon();
        for layout in layouts::SlideLayout::ALL {
            let [pane, insert] = ["ccBtnSlide", "ccMenuSlide"].map(|start| format!("{start}{layout:?}"));
            let (_, attrs) = elements.iter().find(|(_, a)| attr(a, "id") == Some(&insert)).unwrap_or_else(|| panic!("{insert} is missing"));
            let [label, image, ..] = ["label", "image", "screentip", "supertip"].map(|key| attr(attrs, key).unwrap_or_else(|| panic!("{insert} has no {key}")));
            assert_eq!(tools::name(&pane), Some(label));
            assert_eq!(image, format!("ccIconSlide{layout:?}"));
            assert_eq!([slide_layout(&pane), slide_layout(&insert)], [Some(layout); 2]);
        }
        assert_eq!(slide_layout("ccMenuSlides"), None);
    }

    #[test]
    fn buttons_are_enabled_only_when_they_can_work() {
        let state = |objects, plain| Some(RibbonState { objects, plain, text: false, has_data: false, decorations: 0b1, chapter: None, is_fixed: false, same: [false; 2], figure: false, axes: 0, thinkcell: false });
        assert!(!ribbon_enabled("ccBtnTabSwap", state(1, 1)));
        assert!(ribbon_enabled("ccBtnTabSwap", state(2, 2)));
        assert!(!ribbon_enabled("ccBtnTabSwap", state(3, 3)));
        assert!(!ribbon_enabled("ccBtnSmartConnector", state(2, 1)), "a chart has no sides to hold on to");
        assert!(ribbon_enabled("ccBtnSmartConnector", state(3, 3)));
        assert!(ribbon_enabled("ccBtnSameSize", state(3, 0)));
        let locked = Some(RibbonState { objects: 1, same: [true, false], ..RibbonState::default() });
        assert!(ribbon_enabled("ccBtnSameWidth", locked) && ribbon_pressed("ccBtnTabSameWidth", locked), "one shape can leave its lock");
        assert!(!ribbon_enabled("ccBtnSameHeight", locked) && !ribbon_pressed("ccBtnSameSize", locked));
        assert!(!ribbon_enabled("ccMenuLine", state(1, 0)), "line style does not apply to charts");
        assert!(!ribbon_enabled("ccBtnHighlight", state(1, 1)), "only a chart has something to highlight");
        assert!(ribbon_enabled("ccBtnHighlight", Some(RibbonState { has_data: true, ..RibbonState::default() })));
        assert!(!ribbon_enabled("ccBtnOpenDatasheet", state(1, 1)));
        assert!(ribbon_enabled("ccBtnOpenDatasheet", Some(RibbonState { figure: true, ..RibbonState::default() })), "a diagram has its list");
        assert!(!ribbon_enabled("ccBtnCopyForThinkCell", state(1, 1)), "only a chart has numbers");
        assert!(ribbon_enabled("ccBtnCopyForThinkCell", Some(RibbonState { has_data: true, ..RibbonState::default() })));
        assert!(!ribbon_enabled("ccMenuConvertChart", state(1, 1)) && !ribbon_enabled("ccBtnConvertChart", state(1, 1)), "no think-cell chart is selected");
        assert!(ribbon_enabled("ccMenuConvertChart", Some(RibbonState { thinkcell: true, ..RibbonState::default() })));
        assert!(ribbon_enabled("ccMenuConvertSlide", state(0, 0)) && ribbon_enabled("ccBtnConvertDeck", state(0, 0)));
        assert!(!ribbon_enabled("ccBtnFitText", state(1, 1)), "no text to fit");
        assert!(ribbon_enabled("ccMenuTabDecor", state(1, 0)) && ribbon_enabled("ccBtnDecoCagr", state(1, 0)));
        assert!(!ribbon_enabled("ccMenuDecoAxisBreak", state(1, 0)), "does not fit this chart");
        assert!(ribbon_enabled("ccBtnTabSwap", None), "nothing is known before the first look at the slide");
    }

    #[test]
    fn a_start_that_never_finished_is_noticed_once() {
        let marker = std::env::temp_dir().join(format!("cc-starting-{}", std::process::id()));
        let _ = fs::remove_file(&marker);
        assert_eq!(begin_session(&marker), Before::Fine);
        assert_eq!(begin_session(&marker), Before::BrokeOff, "PowerPoint went away before the end");
        assert_eq!(begin_session(&marker), Before::Fine, "the user said: try again");
        fs::remove_file(&marker).unwrap();
    }

    #[test]
    fn only_a_session_that_never_ended_is_a_crash() {
        let marker = std::env::temp_dir().join(format!("cc-session-{}", std::process::id()));
        let next = |mark: Option<&str>| {
            let _ = fs::remove_file(&marker);
            if let Some(mark) = mark {
                fs::write(&marker, mark).unwrap();
            }
            let before = begin_session(&marker);
            assert_eq!(fs::read_to_string(&marker).unwrap(), "", "the next start begins");
            before
        };
        let gone = mark_of(i32::MAX as u32);
        assert_eq!(next(None), Before::Fine, "it ended well");
        assert_eq!([next(Some(&gone)), next(Some(&gone))], [Before::Crashed, Before::Crashed], "two in a row");
        assert_eq!(next(Some(&gone.replacen("0.", "0.9", 1))), Before::Fine, "updated in between");
        assert_eq!(next(Some(&mark_of(std::process::id()))), Before::Fine, "another PowerPoint is still open");
        for broken in [
            env!("CARGO_PKG_VERSION"),
            concat!(env!("CARGO_PKG_VERSION"), " "),
            concat!(env!("CARGO_PKG_VERSION"), " x"),
            "\u{fffd}",
            " ",
        ] {
            assert_eq!(next(Some(broken)), Before::Fine, "{broken:?}");
        }
        fs::remove_file(&marker).unwrap();
    }

    #[test]
    fn the_log_holds_no_names_and_stays_small() {
        let path = std::env::temp_dir().join(format!("cc-log-{}.log", std::process::id()));
        append_log(&path, "event=told err=\"“Budget Acme.xlsx” cannot be read. The workbook has no sheet “Merger”.\"");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("“…” cannot be read. The workbook has no sheet “…”.") && !text.contains("Acme") && !text.contains("Merger"), "{text}");
        fs::write(&path, "x".repeat(MAX_LOG_BYTES as usize)).unwrap();
        append_log(&path, "event=next");
        append_log(&path, "event=last");
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 2);
        let old = path.with_extension("old.log");
        assert_eq!(fs::metadata(&old).unwrap().len(), MAX_LOG_BYTES);
        for file in [path, old] {
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn every_failure_is_told_in_plain_words() {
        let com = HostError::ComFailure { operation: "Shapes.Item".into(), hresult: -2147024809 };
        let internal = HostError::Internal("cc_chart_2 not found".into());
        for err in [HostError::NotConnected, HostError::NoActivePresentation, HostError::NoActiveWindow, HostError::Io("zip: bad header".into()), com, internal] {
            let text = reason(&err);
            assert!(text.contains(". ") && text.ends_with('.'), "{err:?} does not say what to do");
            for word in ["COM", "0x", "cc_", "zip", "Shapes", "Office host"] {
                assert!(!text.contains(word), "{word} in the message of {err:?}");
            }
        }
    }

    #[test]
    fn the_button_of_a_message_answers_with_nothing_but_its_name() {
        let answer: Answer = serde_json::from_str(r#"{"id": "undo"}"#).unwrap();
        assert!(answer.id == "undo" && !answer.is_other && answer.values.is_empty());
    }

    #[test]
    fn a_problem_stays_and_a_hint_goes() {
        NOTES.take();
        tell("x", &hint("Select a chart first."));
        tell("x", &HostError::Unsupported("The disk is full. Make room, or choose another disk.".into()));
        assert_eq!(NOTES.take(), ["0 Select a chart first.", "2 The disk is full. Make room, or choose another disk."]);
    }

    #[test]
    fn the_workbook_is_that_of_the_selected_chart_or_of_the_only_one() {
        use crate::arrange::tests::shape;
        use cc_office_com::ShapeSnapshot;
        use cc_ooxml::TAG_ELEMENT_ID;
        let (a, b, diagram, plain) = (|id| shape(id, &[(TAG_ELEMENT_ID, "a")]), |id| shape(id, &[(TAG_ELEMENT_ID, "b")]), |id| shape(id, &[(figures::TAG_FIGURE, "{}")]), |id| shape(id, &[]));
        let of = |selected: &[u32], shapes: Vec<ShapeSnapshot>| {
            let snap = SelectionSnapshot { active_slide_id: 7, active_slide_index: 1, zoom_percent: 100.0, selection_kind: cc_office_com::SelectionKind::Shapes, selected_shape_ids: selected.to_vec(), shapes };
            workbook_of(&snap)
        };
        let missing = Err(HostError::Missing { what: Needed::ChartOrDiagram, say: "Click the chart or the diagram you want to edit.".into() });
        assert_eq!(of(&[4], vec![a(1), a(2), b(3), b(4)]), Ok((7, 4, false)));
        assert_eq!(of(&[5, 4], vec![a(1), b(4), plain(5)]), Ok((7, 4, false)), "a box beside it is in nobody's way");
        assert_eq!(of(&[], vec![plain(5), a(1), a(2)]), Ok((7, 1, false)), "there is only one");
        assert_eq!(of(&[5], vec![plain(5), diagram(6)]), Ok((7, 6, true)));
        assert_eq!(of(&[], vec![plain(5)]), Ok((7, 0, false)), "the workbook says that there is none");
        assert_eq!(of(&[], vec![a(1), b(3)]), missing);
        assert_eq!(of(&[5], vec![a(1), plain(5), diagram(6)]), missing);
    }

    /// What is only for the log has a kind of error of its own.
    #[test]
    fn texts_for_the_user_are_sentences_without_internal_names() {
        let mut found = 0;
        for file in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            let code = fs::read_to_string(&path).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap();
            for start in ["HostError::Hint(", "HostError::InvalidArgument(", "HostError::Unsupported(", "cannot(", "hint(", "note(", "offer_undo(", "chart_to_fill("] {
                for (at, _) in code.match_indices(start) {
                    let rest = code[at + start.len()..].trim_start().trim_start_matches("format!(").trim_start().trim_start_matches('&').trim_start_matches("format!(");
                    let place = || format!("{}: {start}{}", path.display(), rest.chars().take(60).collect::<String>());
                    assert!(!rest.starts_with("e.to_string"), "{}", place());
                    let Some(text) = rest.strip_prefix('"').and_then(|t| t.split('"').next()) else { continue };
                    found += 1;
                    assert!(text.starts_with(|c: char| c.is_uppercase() || "“{".contains(c)), "{}", place());
                    assert!(text.ends_with('.') || text.ends_with('}'), "{}", place());
                    for word in ["cc_", "CC_", " id ", "COM ", "container", "xml"] {
                        assert!(!text.contains(word), "{word}: {}", place());
                    }
                }
            }
        }
        assert!(found > 25, "only {found} texts found, the reader is broken");
    }

    #[test]
    fn a_failed_start_says_so() {
        assert_eq!(cc_ppt_auto_open(std::ptr::null_mut()), START_FAILED);
    }

    #[test]
    fn lifecycle_ribbon_command_and_context_callbacks_log_expected_fields() {
        let log_path =
            std::env::temp_dir().join(format!("cc-mac-host-test-{}.log", std::process::id()));
        let _ = fs::remove_file(&log_path);
        std::env::set_var("CC_BOOT_LOG_PATH", &log_path);

        let fake_app = 0x1234usize as *mut c_void;
        let fake_ribbon = 0x5678usize as *mut c_void;
        let fake_ctrl = 0x9abcusize as *mut c_void;

        cc_ppt_auto_open(fake_app);
        cc_ppt_ribbon_load(fake_ribbon);
        cc_ppt_ribbon_action(c"ccBtnVerifyNative".as_ptr(), fake_ctrl);
        let cancel = cc_ppt_command_repurpose(c"ObjectsGroup".as_ptr(), fake_ctrl);
        assert_eq!(cancel, 0);
        cc_ppt_context_menu_action(c"ccCtxShapeStyle".as_ptr(), fake_ctrl);
        cc_ppt_auto_close();

        let contents = fs::read_to_string(&log_path).unwrap();
        let _ = fs::remove_file(&log_path);
        std::env::remove_var("CC_BOOT_LOG_PATH");

        let pid_tag = format!("pid={}", std::process::id());
        assert!(contents.contains("event=cc_ppt_auto_open"));
        assert!(contents.contains(&pid_tag));
        assert!(contents.contains("app_ptr=0x1234"));
        assert!(contents.contains("app_non_null=true"));
        assert!(contents.contains("event=cc_ppt_ribbon_load"));
        assert!(contents.contains("ribbon_ptr=0x5678"));
        assert!(contents.contains("event=cc_ppt_ribbon_action"));
        assert!(contents.contains("control_id=ccBtnVerifyNative"));
        assert!(contents.contains("event=cc_ppt_command_repurpose"));
        assert!(contents.contains("control_id=ObjectsGroup"));
        assert!(contents.contains("event=cc_ppt_context_menu_action"));
        assert!(contents.contains("control_id=ccCtxShapeStyle"));
        assert!(contents.contains("event=cc_ppt_auto_close"));
        assert_eq!(APP_PTR.load(Ordering::SeqCst), 0);
    }
}
