//! CEF's one engine per process: started by the first page, pumped from the app's own loop (CEF's
//! `external_message_pump`), and the subprocesses it runs this same binary as.

#[cfg(target_os = "linux")]
use super::dmabuf::imports;
use cef::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static PROFILE: OnceLock<PathBuf> = OnceLock::new();
/// The profile Chromium started on; a host's pages keep theirs inside it, as Chromium requires.
static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// How long a host's new profile may take to set up before its page fails.
const PROFILE_SETUP: Duration = Duration::from_secs(5);
static GPU: OnceLock<fn() -> Option<Gpu>> = OnceLock::new();

/// The app's GPU device and queue, which pages hand their frames to as textures.
pub type Gpu = (Arc<wgpu::Device>, Arc<wgpu::Queue>);
static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// When CEF last asked to run next; it asks from any of its threads.
static DUE: Mutex<Option<Instant>> = Mutex::new(None);

thread_local! {
    /// Whether CEF started: unset until the first page.
    static STARTED: Cell<Option<bool>> = const { Cell::new(None) };
    /// Open pages; with none, CEF is pumped only as it asks.
    pub(super) static PAGES: Cell<usize> = const { Cell::new(0) };
    /// Set once a frame failed to import, so pages since draw through memory.
    pub(super) static NO_TEXTURES: Cell<bool> = const { Cell::new(false) };
    /// Each host's profile, made by its first page.
    static CONTEXTS: RefCell<HashMap<String, RequestContext>> = RefCell::default();
    /// Each host's SOCKS port here, as last given to `set_reach`.
    static PORTS: RefCell<HashMap<String, u16>> = RefCell::default();
}

/// The prefix of a console message that is a post to `window.ipc`, which [`SCRIPT`] defines.
pub(super) const IPC: &str = "__zoes_ipc__:";

/// Run in each main frame before its own scripts. wry defines `window.ipc`; here a post goes out as a console message,
/// through a `console.debug` taken before the page can replace it.
const IPC_SCRIPT: &str = "(() => {
    const debug = console.debug.bind(console);
    const ipc = Object.freeze({ postMessage: (m) => debug('__zoes_ipc__:' + String(m)) });
    Object.defineProperty(window, 'ipc', { value: ipc });
})();";

/// The prefix of a console message saying what a copy or cut in a frame put on the clipboard; see [`COPY_SCRIPT`].
pub(super) const COPIED: &str = "__zoes_copied__:";

/// Run in every frame before its own scripts. Chromium without a window of its own keeps its clipboard to itself, so
/// what a frame copies (the user's copy or cut, or the page's own copy button) also goes to the app: what the page set
/// as the copy's text, else the selection.
const COPY_SCRIPT: &str = "(() => {
    const debug = console.debug.bind(console);
    const post = (t) => { if (typeof t === 'string' && t) debug('__zoes_copied__:' + t); };
    const selected = () => {
        const e = document.activeElement;
        if ((e instanceof HTMLInputElement || e instanceof HTMLTextAreaElement) && typeof e.selectionStart === 'number') {
            return e.value.slice(e.selectionStart, e.selectionEnd);
        }
        return String(getSelection());
    };
    let pending = null;
    const setData = DataTransfer.prototype.setData;
    DataTransfer.prototype.setData = function (type, data) {
        if (pending && ['text', 'text/plain'].includes(String(type).toLowerCase())) pending.data = String(data);
        return setData.call(this, type, data);
    };
    for (const kind of ['copy', 'cut']) {
        addEventListener(kind, (e) => {
            const p = (pending = { data: null, selected: selected() });
            setTimeout(() => {
                if (pending === p) pending = null;
                post(p.data ?? (e.defaultPrevented ? '' : p.selected));
            });
        }, true);
    }
    const clip = navigator.clipboard;
    if (clip && clip.writeText) {
        const write = clip.writeText.bind(clip);
        clip.writeText = (t) => {
            post(String(t));
            return write(t).catch(() => {});
        };
    }
})();";

/// Where the engine keeps cookies, storage and its cache; unset, pages forget everything when the app quits.
pub fn set_profile(dir: PathBuf) {
    let _ = PROFILE.set(dir);
}

/// Where pages find the app's GPU, to hand it their frames as textures without a copy through memory. Unset, or
/// on a GPU that can't import them (Vulkan's DMA-BUF import), frames come as pixels.
pub fn set_gpu(source: fn() -> Option<Gpu>) {
    let _ = GPU.set(source);
}

/// The app's GPU, if pages can hand it their frames.
pub(super) fn gpu() -> Option<Gpu> {
    // Without an X server Chromium runs headless (see `ZoesApp`), where its GPU process can't allocate the frames it
    // shares: no frame comes, and nothing fails that the app would see.
    if NO_TEXTURES.get() || std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    GPU.get().and_then(|source| source()).filter(|(device, _)| imports(device))
}

/// GPUI draws with Metal on macOS, so frames come as pixels there.
#[cfg(target_os = "macos")]
fn imports(_: &wgpu::Device) -> bool {
    false
}

/// What wakes the app's loop to call [`pump`] sooner than it said; it runs on any thread.
pub fn set_waker(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(wake));
}

fn wake() {
    if let Some(wake) = WAKER.get() {
        wake();
    }
}

fn due() -> std::sync::MutexGuard<'static, Option<Instant>> {
    DUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs CEF's work if it is due, and says how long until it next is. Call on the main thread, never from inside a
/// page's callback.
pub fn pump() -> Duration {
    if STARTED.get() != Some(true) {
        return Duration::from_secs(3600);
    }
    let ready = {
        let mut due = due();
        let ready = due.is_none_or(|at| at <= Instant::now());
        if ready {
            *due = None;
        }
        ready
    };
    if ready {
        do_message_loop_work();
    }
    // CEF's own pump (cefclient) runs at least 30 times a second while it has work it didn't schedule.
    let most = if PAGES.get() > 0 { Duration::from_millis(1000 / 30) } else { Duration::from_secs(1) };
    due().map_or(most, |at| at.saturating_duration_since(Instant::now()).min(most))
}

/// When this binary was started by CEF as one of its subprocesses (renderer, GPU, …), runs it and returns its exit code.
/// Call first thing in `main`.
pub fn subprocess() -> Option<i32> {
    if !std::env::args().any(|a| a.starts_with("--type=")) {
        return None;
    }
    if let Err(e) = super::library::load() {
        eprintln!("chromium: couldn't load CEF: {e}");
        return Some(1);
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = args::Args::new();
    let mut app = ZoesApp::new();
    Some(execute_process(Some(args.as_main_args()), Some(&mut app), std::ptr::null_mut()))
}

/// Starts CEF in this, the browser, process, once.
pub(super) fn start() -> Result<(), String> {
    let missing = |e| format!("Chromium isn't installed with the app ({e})");
    match STARTED.get() {
        Some(true) => return Ok(()),
        Some(false) => return Err(super::library::load().err().map_or_else(|| "Chromium didn't start".into(), missing)),
        None => {}
    }
    if let Err(e) = super::library::load() {
        STARTED.set(Some(false));
        return Err(missing(e));
    }
    #[cfg(target_os = "macos")]
    super::nsapp::adopt();
    let ok = initialize_here();
    STARTED.set(Some(ok));
    if !ok {
        return Err("Chromium didn't start".into());
    }
    wake();
    Ok(())
}

fn initialize_here() -> bool {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let Some(runtime) = runtime() else { return false };
    // Another copy of the app open on the same profile holds Chromium's lock on it, and Chromium wouldn't start here:
    // this one's pages then keep nothing past the session.
    let profile = PROFILE
        .get()
        .filter(|dir| !locked_elsewhere(dir))
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("zoes-browser-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&profile);
    // Chromium resolves the root's links but not a host's folder inside it, and keeps nothing for one it finds outside.
    let profile = profile.canonicalize().unwrap_or(profile);
    let _ = ROOT.set(profile.clone());
    let path = |p: &Path| CefString::from(p.to_string_lossy().as_ref());
    let settings = Settings {
        no_sandbox: 1,
        windowless_rendering_enabled: 1,
        external_message_pump: 1,
        root_cache_path: path(&profile),
        cache_path: path(&profile),
        persist_session_cookies: 1,
        log_file: path(&profile.join("chromium.log")),
        log_severity: LogSeverity::ERROR,
        ..runtime
    };
    let args = args::Args::new();
    let mut app = ZoesApp::new();
    initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1
}

/// The profile of `reach`'s host, sending its loopback through the host's SOCKS port. An error, never this machine's
/// profile, if Chromium won't take the proxy: the page would load this machine's `localhost` with the host's cookies.
pub(super) fn context(reach: &crate::Reach) -> Result<RequestContext, String> {
    if let Some(context) = CONTEXTS.with_borrow(|all| all.get(&reach.host).cloned()) {
        return Ok(context);
    }
    let socks = PORTS.with_borrow(|all| all.get(&reach.host).copied());
    let root = ROOT.get().ok_or("Chromium didn't start")?;
    let dir = root.join(crate::reach::profile_dir(&reach.host));
    let settings = RequestContextSettings { cache_path: dir.to_string_lossy().as_ref().into(), persist_session_cookies: 1, ..Default::default() };
    let context = request_context_create_context(Some(&settings), None).ok_or("Chromium didn't make the host's profile")?;
    // A new profile takes its preferences only once Chromium has set it up, which runs on this loop.
    let deadline = Instant::now() + PROFILE_SETUP;
    while let Err(e) = proxy(&context, socks) {
        if Instant::now() > deadline {
            return Err(e);
        }
        do_message_loop_work();
        std::thread::sleep(Duration::from_millis(2));
    }
    CONTEXTS.with_borrow_mut(|all| all.insert(reach.host.clone(), context.clone()));
    Ok(context)
}

/// A profile of the page's own, in memory: it shares no cookies or storage with other pages and goes with the page.
pub(super) fn private_context() -> Result<RequestContext, String> {
    request_context_create_context(Some(&RequestContextSettings::default()), None).ok_or_else(|| "Chromium didn't make a private profile".into())
}

/// Points the open pages of `host` at its new SOCKS port, or at none.
pub fn set_reach(host: &str, socks: Option<u16>) {
    PORTS.with_borrow_mut(|all| match socks {
        Some(port) => all.insert(host.to_string(), port),
        None => all.remove(host),
    });
    if let Some(context) = CONTEXTS.with_borrow(|all| all.get(host).cloned())
        && let Err(e) = proxy(&context, socks).or_else(|_| proxy(&context, None))
    {
        eprintln!("chromium: {e}");
    }
}

fn proxy(context: &RequestContext, socks: Option<u16>) -> Result<(), String> {
    let failed = || "Chromium didn't take the host's proxy".to_string();
    let rules = dictionary_value_create().ok_or_else(failed)?;
    rules.set_string(Some(&"mode".into()), Some(&"fixed_servers".into()));
    rules.set_string(Some(&"server".into()), Some(&crate::reach::proxy_server(socks).as_str().into()));
    rules.set_string(Some(&"bypass_list".into()), Some(&crate::reach::BYPASS.into()));
    let value = value_create().ok_or_else(failed)?;
    value.set_dictionary(Some(&mut rules.clone()));
    let name = CefString::from("proxy");
    // cef's `set_preference` passes a null error for an empty `CefString`, which CEF refuses without trying.
    // SAFETY: on the UI thread, as CEF requires; the call takes the reference added to `value`, and fills `error`,
    // which is freed below.
    unsafe {
        let manager = ImplRequestContext::get_raw(context).cast::<sys::_cef_preference_manager_t>();
        let set = (*manager).set_preference.ok_or_else(failed)?;
        value.add_ref();
        let mut error: sys::cef_string_t = std::mem::zeroed();
        let ok = set(manager, cef::rc::ConvertParam::into_raw(&name), ImplValue::get_raw(&value), &mut error) == 1;
        let said = if error.str_.is_null() { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(error.str_, error.length)) };
        sys::cef_string_utf16_clear(&mut error);
        if !ok {
            return Err(if said.is_empty() { failed() } else { format!("Chromium didn't take the host's proxy ({said})") });
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn runtime() -> Option<Settings> {
    let dir = std::fs::read_to_string("/proc/self/maps").ok().and_then(|maps| library_dir(&maps))?;
    let path = |p: &Path| CefString::from(p.to_string_lossy().as_ref());
    Some(Settings { resources_dir_path: path(&dir), locales_dir_path: path(&dir.join("locales")), ..Default::default() })
}

#[cfg(target_os = "macos")]
fn runtime() -> Option<Settings> {
    let (framework, bundle, helper) = super::framework::bundle(&std::env::current_exe().ok()?)?;
    let path = |p: &Path| CefString::from(p.to_string_lossy().as_ref());
    Some(Settings { framework_dir_path: path(&framework), main_bundle_path: path(&bundle), browser_subprocess_path: path(&helper), ..Default::default() })
}

/// Whether another process on this machine, still running, holds Chromium's lock on the profile in `dir`.
fn locked_elsewhere(dir: &Path) -> bool {
    let Ok(link) = std::fs::read_link(dir.join("SingletonLock")) else { return false };
    held_by_other(&link.to_string_lossy(), &hostname(), std::process::id(), running)
}

#[cfg(target_os = "linux")]
fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().to_string()
}

#[cfg(target_os = "linux")]
fn running(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(target_os = "macos")]
fn hostname() -> String {
    let mut name = [0u8; 256];
    // SAFETY: the buffer's own length; gethostname leaves it NUL-terminated within it.
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
        return String::new();
    }
    std::ffi::CStr::from_bytes_until_nul(&name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn running(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists; another user's answers EPERM.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

/// Whether Chromium's profile lock, a link to `<host>-<pid>`, is held by a running process other than `me` on `host`.
fn held_by_other(lock: &str, host: &str, me: u32, running: impl Fn(u32) -> bool) -> bool {
    let Some((holder, pid)) = lock.rsplit_once('-') else { return false };
    let Ok(pid) = pid.parse() else { return false };
    holder == host && pid != me && running(pid)
}

/// The folder of the `libcef.so` this process loaded, read from `/proc/self/maps`: its `.pak`s and `locales/` sit beside it.
#[cfg(target_os = "linux")]
fn library_dir(maps: &str) -> Option<PathBuf> {
    maps.lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .find(|path| path.ends_with("/libcef.so"))
        .and_then(|path| Path::new(path).parent())
        .map(Path::to_path_buf)
}

wrap_app! {
    struct ZoesApp;

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefStringUtf16>, command_line: Option<&mut CommandLine>) {
            let (Some(command_line), None) = (command_line, process_type.filter(|t| !t.to_string().is_empty())) else { return };
            // Pages draw offscreen, so Chromium needs a platform only for the clipboard: X11's where there is an X
            // server, none otherwise. Never Wayland's, which it picks in a Wayland session (XDG_SESSION_TYPE): there
            // its GPU process can't allocate the frames it shares, and pages stay blank.
            #[cfg(target_os = "linux")]
            {
                let platform = if std::env::var_os("DISPLAY").is_some() { "x11" } else { "headless" };
                command_line.append_switch_with_value(Some(&"ozone-platform".into()), Some(&platform.into()));
            }
            // The login keychain prompts on every launch of an app whose ad-hoc signature changes with each build.
            #[cfg(target_os = "macos")]
            command_line.append_switch(Some(&"use-mock-keychain".into()));
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Pump::new())
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Scripts::new())
        }
    }
}

wrap_browser_process_handler! {
    struct Pump;

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            let at = Instant::now() + Duration::from_millis(delay_ms.max(0) as u64);
            {
                let mut due = due();
                if due.is_none_or(|d| at < d) {
                    *due = Some(at);
                }
            }
            wake();
        }
    }
}

wrap_render_process_handler! {
    struct Scripts;

    impl RenderProcessHandler {
        fn on_context_created(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) {
            let (Some(frame), Some(context)) = (frame, context) else { return };
            let scripts: &[&str] = if frame.is_main() == 0 { &[COPY_SCRIPT] } else { &[COPY_SCRIPT, IPC_SCRIPT, crate::pick::SCRIPT] };
            for &script in scripts {
                let (mut value, mut exception) = (None, None);
                context.eval(Some(&script.into()), None, 0, Some(&mut value), Some(&mut exception));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::held_by_other;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_runtime_is_found_beside_the_loaded_libcef() {
        let maps = "\
7f0000000000-7f0000001000 r--p 00000000 00:1f 123 /usr/lib/libc.so.6
7f1000000000-7f1000001000 r-xp 00001000 00:1f 456 /opt/Zoes/cef/libcef.so
7f2000000000-7f2000001000 rw-p 00000000 00:00 0
";
        assert_eq!(super::library_dir(maps), Some(std::path::PathBuf::from("/opt/Zoes/cef")));
        assert_eq!(super::library_dir("7f0-7f1 r--p 0 00:1f 1 /usr/lib/libcef.so.bak\n"), None);
    }

    #[test]
    fn a_profile_is_taken_only_while_another_running_copy_on_this_machine_holds_it() {
        let running = |pid| pid == 550919 || pid == 12;
        assert!(held_by_other("omarchy-550919", "omarchy", 7, running));
        assert!(held_by_other("my-box-12", "my-box", 7, running));
        assert!(!held_by_other("omarchy-550919", "omarchy", 550919, running), "held by this process");
        assert!(!held_by_other("omarchy-4242", "omarchy", 7, running), "its holder quit");
        assert!(!held_by_other("other-550919", "omarchy", 7, running), "held on another machine");
        assert!(!held_by_other("garbage", "omarchy", 7, running));
    }
}
