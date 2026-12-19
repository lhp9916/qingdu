//! 清读 QingDu — 轻量本地 Markdown 阅读器（Rust 核心 + tao/wry 窗口壳）

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod protocol;
mod render;
mod update;

/// The statically linked WebView2 loader (MSVC object code) references the MSVC
/// CRT stack-cookie symbols. Supply them so the GNU target can link it directly.
#[cfg(target_env = "gnu")]
#[allow(non_upper_case_globals, non_snake_case)]
mod msvc_crt {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[no_mangle]
    pub static __security_cookie: AtomicUsize = AtomicUsize::new(0x0000_2B99_2DDF_A232);

    #[no_mangle]
    pub unsafe extern "C" fn __security_check_cookie(cookie: usize) {
        if cookie != __security_cookie.load(Ordering::Relaxed) {
            std::process::abort();
        }
    }

    /// Thread-safe function-local static guards (MSVC ABI): 0 = uninitialized,
    /// -1 = this thread is running the initializer, 2 = initialized.
    #[no_mangle]
    pub unsafe extern "system" fn _Init_thread_header(guard: *mut i32) {
        let g = *guard;
        if g == 2 {
            return;
        }
        *guard = -1;
    }

    #[no_mangle]
    pub unsafe extern "system" fn _Init_thread_footer(guard: *mut i32) {
        *guard = 2;
    }

    #[no_mangle]
    pub static _Init_thread_epoch: i64 = 0;

    /// MSVC operator new(size, std::nothrow_t const&): never throws.
    #[export_name = "??2@YAPEAX_KAEBUnothrow_t@std@@@Z"]
    pub unsafe extern "system" fn operator_new(size: usize, _nothrow: *const u8) -> *mut u8 {
        let n = if size == 0 { 1 } else { size };
        let layout = std::alloc::Layout::from_size_align_unchecked(n, 16);
        std::alloc::alloc_zeroed(layout)
    }

    /// MSVC operator delete(void*, unsigned __int64).
    #[export_name = "??3@YAXPEAX_K@Z"]
    pub unsafe extern "system" fn operator_delete(ptr: *mut u8, size: usize) {
        if !ptr.is_null() {
            let n = if size == 0 { 1 } else { size };
            let layout = std::alloc::Layout::from_size_align_unchecked(n, 16);
            std::alloc::dealloc(ptr, layout);
        }
    }

    #[export_name = "?nothrow@std@@3Unothrow_t@1@B"]
    pub static std_nothrow: u8 = 0;
}

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use notify::{Event as NotifyEvent, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

const APP_TITLE: &str = "清读";
const WINDOW_W: f64 = 1180.0;
const WINDOW_H: f64 = 780.0;
const MIN_W: f64 = 720.0;
const MIN_H: f64 = 480.0;
const DEBOUNCE_MS: u64 = 250;
/// 单个文档读取/渲染文本上限（防超大文件把内存打爆）。
const MAX_DOC_BYTES: u64 = 64 * 1024 * 1024;
/// 允许通过 open-path / 最近打开 直接打开的扩展名。
const DOC_EXTENSIONS: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn", "mdwn", "txt"];

/// 窗口内唯一允许的导航目标：应用自身的入口页。只做精确匹配，
/// 不能简单 starts_with("http://qingdu.localhost")（会放行
/// http://qingdu.localhost.evil.example、http://qingdu.localhost@evil 等）。
fn is_app_url(url: &str) -> bool {
    if url.contains('@') || url.contains('\\') {
        return false;
    }
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    no_query == "http://qingdu.localhost/" || no_query == "http://qingdu.localhost/index.html"
}

fn is_doc_path(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .map(|e| DOC_EXTENSIONS.contains(&e.as_str()))
        .unwrap_or(false)
}

/// Shared state between the main thread, IPC handling and the protocol handler.
pub struct AppState {
    /// Current document JSON (see CONTRACT.md), or None when only the welcome page is shown.
    pub current: Option<Value>,
    /// One-shot render results keyed by reqId, taken by `/api/result/<reqId>`.
    pub results: HashMap<String, Value>,
    /// Absolute path of the document currently opened from disk.
    pub current_path: Option<PathBuf>,
    /// Active file watcher (kept alive here).
    pub watcher: Option<RecommendedWatcher>,
    /// Raw bytes of the last successfully rendered version of `current_path`.
    pub last_bytes: Vec<u8>,
    /// Downloaded, verified Setup installer: (path, expected sha256).
    pub ready_update: Option<(std::path::PathBuf, String)>,
}

impl AppState {
    fn new() -> Self {
        AppState {
            current: None,
            results: HashMap::new(),
            current_path: None,
            watcher: None,
            last_bytes: Vec::new(),
            ready_update: None,
        }
    }
}

enum UserEvent {
    /// Raw JSON string posted from the page via `window.ipc.postMessage`.
    Ipc(String),
    /// Debounced file-system change for the currently open document.
    FileChanged,
    /// Background updater event to forward to the page.
    Update(Value),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Hidden helper for benchmarks / QA: `qingdu --bench file.md` renders once and prints stats.
    if args.first().map(|a| a == "--bench").unwrap_or(false) {
        run_bench(args.get(1).map(|s| s.as_str()));
        return;
    }
    // Hidden helper: `qingdu --memprobe` reports process memory after each startup stage.
    if args.first().map(|a| a == "--memprobe").unwrap_or(false) {
        run_memprobe();
        return;
    }
    // Hidden self-test: `qingdu --security-check` prints validator/sanitizer results (no GUI, no shell).
    if args.first().map(|a| a == "--security-check").unwrap_or(false) {
        for u in [
            "https://github.com/lhp9916/qingdu&calc",
            "https://github.com/lhp9916/qingdu@evil.com",
            "https://github.com/lhp9916/qingdu/releases/tag/v0.1.7",
            "https://github.com/lhp9916/qingdu/../x",
            "https://github.com/lhp9916/qingdu?x=1",
        ] {
            println!("project_url\t{}\t{}", update::valid_project_url(u), u);
        }
        for u in ["https://example.com/a?b=1&c=2", "http://a.b", "javascript:alert(1)", "file:///c:/x", "cmd:calc", "https://a b/"] {
            println!("external_url\t{}\t{}", update::valid_external_url(u), u);
        }
        for h in ["javascript:alert(1)", "data:text/html,x", "vbscript:x", "#h-1", "https://example.com/x", "/rel/path.md", "mailto:a@b.c"] {
            println!("safe_href\t{}\t{}", render::safe_href(h), h);
        }
        for u in [
            "http://qingdu.localhost/",
            "http://qingdu.localhost/index.html",
            "http://qingdu.localhost/local?path=x.svg",
            "http://qingdu.localhost.evil.example/",
            "http://qingdu.localhost@evil.example/",
            "http://qingdu.localhost/api/current",
        ] {
            println!("app_url\t{}\t{}", is_app_url(u), u);
        }
        let mut out = String::new();
        render::sanitize_html("<img src=x onerror=alert(1)><kbd class=\"k\" id=\"update-pill\" onclick=\"x\">Ctrl</kbd><script>evil()</script><a href=\"javascript:evil()\" title=\"t\" class=\"update-btn-primary\">x</a><div style=\"color:red\" id=\"toast\">d</div>", &mut out);
        println!("sanitize\t{}", out);
        return;
    }
    // Hidden self-test: `qingdu --update-probe [manifest-url]` runs the updater flow synchronously.
    if args.first().map(|a| a == "--update-probe").unwrap_or(false) {
        update::probe(args.get(1).map(|s| s.as_str()));
        return;
    }

    render::warmup();

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Runtime window icon (title bar + taskbar button). The same artwork is also
    // embedded as an exe resource by build.rs for Explorer / shortcuts.
    let window_icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();
    let window = match WindowBuilder::new()
        .with_title(APP_TITLE)
        .with_window_icon(window_icon)
        .with_inner_size(LogicalSize::new(WINDOW_W, WINDOW_H))
        .with_min_inner_size(LogicalSize::new(MIN_W, MIN_H))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("qingdu: failed to create window: {e}");
            std::process::exit(1);
        }
    };

    // tao's `with_window_icon` only sets the small (title bar) icon; the taskbar /
    // Alt+Tab icon is the "big" one and needs a separate call.
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        let big_icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();
        window.set_taskbar_icon(big_icon);
    }

    let state: Arc<Mutex<AppState>> = Arc::new(Mutex::new(AppState::new()));

    // Optional initial file from the command line.
    if let Some(arg) = args.iter().find(|a| !a.starts_with("--")) {
        let p = PathBuf::from(arg);
        if let Ok(name) = load_path_into_state(&p, &state) {
            window.set_title(&format!("{} · {}", APP_TITLE, name));
            if let Some(abs) = state.lock().map(|s| s.current_path.clone()).unwrap_or(None) {
                restart_watch(&abs, &state, proxy.clone());
            }
        } else {
            eprintln!("qingdu: cannot open {}", p.display());
        }
    }

    // WebView2 用户数据目录固定放到 %LOCALAPPDATA%\QingDu\WebView2：
    // 默认会落在 exe 同目录，管理员安装到 Program Files 后普通用户不可写会启动失败。
    let webview_data_dir = update::local_app_data_dir().join("WebView2");
    let _ = std::fs::create_dir_all(&webview_data_dir);
    let mut web_context = wry::WebContext::new(Some(webview_data_dir));

    let proto_state = state.clone();
    let ipc_proxy = proxy.clone();
    let webview = match WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url("http://qingdu.localhost/")
        .with_background_color((250, 250, 250, 255))
        .with_custom_protocol("qingdu".to_string(), move |_id, req| {
            protocol::handle(&req, &proto_state)
        })
        // 只允许应用自身页面在窗口内导航；外链一律交系统浏览器打开（同时阻止外部页面拿到 IPC）
        .with_navigation_handler(|url: String| {
            if is_app_url(&url) {
                true
            } else {
                update::open_external(&url);
                false
            }
        })
        .with_new_window_req_handler(|url: String, _features: wry::NewWindowFeatures| {
            update::open_external(&url);
            wry::NewWindowResponse::Deny
        })
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .build(&window)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("qingdu: failed to create webview: {e}");
            std::process::exit(1);
        }
    };

    let window = Some(window);
    let webview = Some(webview);

    event_loop.run(move |event, _elwt, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Ipc(raw)) => {
                if let (Some(win), Some(wv)) = (window.as_ref(), webview.as_ref()) {
                    if handle_ipc(&raw, &state, wv, win, &proxy) {
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(UserEvent::Update(payload)) => {
                if payload.get("type").and_then(|v| v.as_str()) == Some("update-ready") {
                    if let (Some(p), Some(sha)) = (
                        payload.get("path").and_then(|v| v.as_str()),
                        payload.get("sha256").and_then(|v| v.as_str()),
                    ) {
                        if let Ok(mut st) = state.lock() {
                            st.ready_update = Some((PathBuf::from(p), sha.trim().to_ascii_lowercase()));
                        }
                    }
                }
                if let Some(wv) = webview.as_ref() {
                    notify(wv, payload);
                }
            }
            Event::UserEvent(UserEvent::FileChanged) => {
                let path = {
                    let st = match state.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    st.current_path.clone()
                };
                if let Some(path) = path {
                    if refresh_from_disk(&path, &state) {
                        if let Some(wv) = webview.as_ref() {
                            notify(wv, json!({ "type": "current" }));
                        }
                    }
                }
            }
            _ => {}
        }
    });
}

#[cfg(windows)]
fn current_mem_mb() -> (f64, f64) {
    #[repr(C)]
    struct Pmc {
        cb: u32,
        page_faults: u32,
        peak_ws: usize,
        ws: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_nonpaged: usize,
        quota_nonpaged: usize,
        pagefile: usize,
        peak_pagefile: usize,
        private: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(h: isize, pmc: *mut Pmc, cb: u32) -> i32;
    }
    let mut pmc = Pmc { cb: std::mem::size_of::<Pmc>() as u32, page_faults: 0, peak_ws: 0, ws: 0, quota_peak_paged: 0, quota_paged: 0, quota_peak_nonpaged: 0, quota_nonpaged: 0, pagefile: 0, peak_pagefile: 0, private: 0 };
    unsafe {
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            return (pmc.ws as f64 / 1048576.0, pmc.private as f64 / 1048576.0);
        }
    }
    (0.0, 0.0)
}

#[cfg(not(windows))]
fn current_mem_mb() -> (f64, f64) { (0.0, 0.0) }

#[cfg(windows)]
fn run_memprobe() {
    let show = |label: &str| {
        let (ws, private) = current_mem_mb();
        println!("{label:28} WS={ws:7.1}MB  Private={private:7.1}MB");
    };
    show("after main() start");
    {
        let ss = render::syntax_set();
        show("after SyntaxSet load");
        let _ = ss.syntaxes().len();
        let _ = render::syntax_css("light");
        let _ = render::syntax_css("dark");
        show("after syntax css x2");
    }
    render::warmup_traced(&show);
    show("after warmup (full)");
}

#[cfg(not(windows))]
fn run_memprobe() {}

fn run_bench(file: Option<&str>) {
    let Some(file) = file else {
        eprintln!("usage: qingdu --bench <file.md>");
        std::process::exit(2);
    };
    let path = PathBuf::from(file);
    let text = match std::fs::read(&path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            eprintln!("qingdu: cannot read {}: {e}", path.display());
            std::process::exit(1);
        }
    };
    render::warmup();
    render::HL_NANOS.store(0, std::sync::atomic::Ordering::Relaxed);
    render::HL_BLOCKS.store(0, std::sync::atomic::Ordering::Relaxed);
    render::HL_CHARS.store(0, std::sync::atomic::Ordering::Relaxed);
    let base = path.parent().map(|p| p.to_path_buf());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let doc = render::render_doc(&text, base.as_deref(), Some(path.to_string_lossy().into_owned()), name.clone(), 0);
    let cold_hl = (render::HL_NANOS.load(std::sync::atomic::Ordering::Relaxed) as f64) / 1e6;
    let cold_blocks = render::HL_BLOCKS.load(std::sync::atomic::Ordering::Relaxed);
    let cold_chars = render::HL_CHARS.load(std::sync::atomic::Ordering::Relaxed);
    let warm = render::render_doc(&text, base.as_deref(), Some(path.to_string_lossy().into_owned()), name, 0);
    println!(
        "{}",
        json!({
            "ms": doc.ms,
            "warm_ms": warm.ms,
            "bytes": doc.stats.bytes,
            "words": doc.stats.words,
            "outline": doc.outline.len(),
            "html_bytes": doc.html.len(),
            "hl_ms": cold_hl,
            "hl_blocks": cold_blocks,
            "hl_chars": cold_chars,
        })
    );
}

/// Read + render a file and store it as the current document. Returns the display name.
fn load_path_into_state(path: &Path, state: &Arc<Mutex<AppState>>) -> Result<String, String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let meta = std::fs::metadata(&abs).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_string());
    }
    if meta.len() > MAX_DOC_BYTES {
        return Err(format!("文件过大（上限 {}MB）", MAX_DOC_BYTES / 1024 / 1024));
    }
    let mut bytes = Vec::with_capacity(meta.len().min(1024 * 1024) as usize);
    std::fs::File::open(&abs)
        .map_err(|e| e.to_string())?
        .take(MAX_DOC_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DOC_BYTES {
        return Err(format!("文件过大（上限 {}MB）", MAX_DOC_BYTES / 1024 / 1024));
    }
    // A 0-byte read while a document from the same path is already shown usually
    // means an editor is mid-save (truncate-then-write). Keep the previous content
    // instead of flashing an empty page.
    if bytes.is_empty() {
        if let Ok(st) = state.lock() {
            if st.current.is_some() && st.current_path.as_deref() == Some(abs.as_path()) {
                return Err("empty read: keeping previous content".to_string());
            }
        }
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let mtime = std::fs::metadata(&abs)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or_else(render::now_unix);
    let name = abs
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名.md".to_string());
    let base_dir = abs.parent().map(|p| p.to_path_buf());
    let doc = render::render_doc(
        &text,
        base_dir.as_deref(),
        Some(abs.to_string_lossy().into_owned()),
        name.clone(),
        mtime,
    );
    let value = serde_json::to_value(&doc).map_err(|e| e.to_string())?;
    let mut st = match state.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    st.current = Some(value);
    st.current_path = Some(abs);
    st.last_bytes = bytes;
    Ok(name)
}

/// Re-read the current file after a change. Returns false (and keeps the page
/// untouched) when the read failed, came back empty, or the bytes are unchanged.
fn refresh_from_disk(path: &Path, state: &Arc<Mutex<AppState>>) -> bool {
    let bytes = match std::fs::read(path) {
        Ok(b) if !b.is_empty() => b,
        _ => return false,
    };
    let unchanged = state
        .lock()
        .map(|s| s.last_bytes == bytes)
        .unwrap_or(false);
    if unchanged {
        return false;
    }
    load_path_into_state(path, state).is_ok()
}

/// (Re)start watching the parent directory of `file`; events are debounced 250ms.
fn restart_watch(file: &Path, state: &Arc<Mutex<AppState>>, proxy: EventLoopProxy<UserEvent>) {
    if let Ok(mut g) = state.lock() {
        g.watcher = None; // drop the old watcher → its worker thread exits
    }
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let target = file
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if target.is_empty() {
        return;
    }

    let (tx, rx) = mpsc::channel::<()>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<NotifyEvent>| {
        if let Ok(ev) = res {
            let hit = ev.paths.is_empty()
                || ev.paths.iter().any(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase() == target)
                        .unwrap_or(false)
                });
            if hit {
                let _ = tx.send(());
            }
        }
    });
    let mut watcher = match watcher {
        Ok(w) => w,
        Err(_) => return,
    };
    if watcher.watch(&dir, RecursiveMode::NonRecursive).is_err() {
        return;
    }

    // Debounce worker: wait for 250ms of quiet after the first event, then notify the loop.
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            loop {
                match rx.recv_timeout(Duration::from_millis(DEBOUNCE_MS)) {
                    Ok(_) => continue,
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            if proxy.send_event(UserEvent::FileChanged).is_err() {
                return;
            }
        }
    });

    if let Ok(mut g) = state.lock() {
        g.watcher = Some(watcher);
    }
}

fn notify(webview: &WebView, payload: Value) {
    let js = format!("window.__qingdu && window.__qingdu({});", payload)
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    let _ = webview.evaluate_script(&js);
}

/// Handle one IPC message from the page. Returns `true` when the app should exit.
fn handle_ipc(
    raw: &str,
    state: &Arc<Mutex<AppState>>,
    webview: &WebView,
    window: &Window,
    proxy: &EventLoopProxy<UserEvent>,
) -> bool {
    let msg: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let ty = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match ty {
        "ready" => {
            notify(
                webview,
                json!({
                    "type": "app-info",
                    "version": update::APP_VERSION,
                    "installed": update::is_installed(),
                }),
            );
            let has = state
                .lock()
                .map(|s| s.current.is_some())
                .unwrap_or(false);
            if has {
                notify(webview, json!({ "type": "current" }));
            }
            false
        }
        "check-update" => {
            let manual = msg.get("manual").and_then(|v| v.as_bool()).unwrap_or(false);
            let mirror = msg
                .get("mirror")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && update::valid_prefix(s));
            let skipped = msg
                .get("skipped")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let proxy = proxy.clone();
            update::spawn_check(
                move |ev| {
                    let _ = proxy.send_event(UserEvent::Update(ev));
                },
                manual,
                mirror,
                skipped,
            );
            false
        }
        "install-update" => {
            let ready = state.lock().ok().and_then(|s| s.ready_update.clone());
            match ready {
                Some((path, sha)) if path.exists() => {
                    // 下载校验通过到用户点「重启更新」之间可能隔了很久：启动前重新流式复核 SHA-256
                    let ok = !sha.is_empty()
                        && update::sha256_file(&path).as_deref() == Some(sha.as_str());
                    if !ok {
                        let _ = std::fs::remove_file(&path);
                        if let Ok(mut st) = state.lock() {
                            st.ready_update = None;
                        }
                        notify(webview, json!({ "type": "update-error", "manual": true, "message": "更新包校验失败，请重新检查更新" }));
                        return false;
                    }
                    if update::launch_installer(&path, &sha) {
                        true
                    } else {
                        notify(webview, json!({ "type": "update-error", "manual": true, "message": "无法启动安装程序" }));
                        false
                    }
                }
                _ => {
                    notify(webview, json!({ "type": "update-error", "manual": true, "message": "更新包不存在，请重新检查更新" }));
                    false
                }
            }
        }
        "open-url" => {
            let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if update::open_in_browser(url) {
                notify(webview, json!({ "type": "noop" }));
            }
            false
        }
        "open-external" => {
            let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("");
            update::open_external(url);
            false
        }
        "open" => {
            let mut dlg = rfd::FileDialog::new()
                .set_title("打开 Markdown 文件")
                .add_filter("Markdown", &["md", "markdown", "txt"])
                .add_filter("所有文件", &["*"]);
            let dir = state
                .lock()
                .ok()
                .and_then(|s| s.current_path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())));
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            match dlg.pick_file() {
                Some(picked) => match load_path_into_state(&picked, state) {
                    Ok(name) => {
                        window.set_title(&format!("{} · {}", APP_TITLE, name));
                        let abs = state.lock().ok().and_then(|s| s.current_path.clone());
                        if let Some(abs) = abs {
                            restart_watch(&abs, state, proxy.clone());
                        }
                        notify(webview, json!({ "type": "current" }));
                    }
                    Err(_) => notify(webview, json!({ "type": "noop" })),
                },
                None => notify(webview, json!({ "type": "noop" })),
            }
            false
        }
        "reload" => {
            let path = state.lock().ok().and_then(|s| s.current_path.clone());
            match path {
                Some(p) => {
                    // Explicit reload: re-read if the bytes changed; on an unchanged,
                    // empty or failed read keep what is stored and re-sync the page
                    // (it may currently be showing a dropped/temporary document).
                    let changed = refresh_from_disk(&p, state);
                    let has_current = state.lock().map(|s| s.current.is_some()).unwrap_or(false);
                    if changed || has_current {
                        notify(webview, json!({ "type": "current" }));
                    } else {
                        notify(webview, json!({ "type": "noop" }));
                    }
                }
                None => {
                    let has = state.lock().map(|s| s.current.is_some()).unwrap_or(false);
                    if has {
                        notify(webview, json!({ "type": "current" }));
                    } else {
                        notify(webview, json!({ "type": "noop" }));
                    }
                }
            }
            false
        }
        "render" => {
            let req_id = msg.get("reqId").cloned().unwrap_or(Value::String("0".to_string()));
            let req_key = match &req_id {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let text = msg.get("text").and_then(|v| v.as_str()).unwrap_or("");
            if text.len() as u64 > MAX_DOC_BYTES {
                notify(webview, json!({ "type": "render-failed", "reqId": req_id }));
                return false;
            }
            let base_dir = msg
                .get("baseDir")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let name = msg
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("未命名.md")
                .to_string();
            let doc = render::build_doc(
                text,
                None,
                name,
                base_dir.as_deref(),
                render::now_unix(),
            );
            if let Ok(value) = serde_json::to_value(&doc) {
                if let Ok(mut st) = state.lock() {
                    if st.results.len() >= 64 {
                        st.results.clear();
                    }
                    st.results.insert(req_key, value);
                }
            }
            notify(webview, json!({ "type": "render-done", "reqId": req_id }));
            false
        }
        "open-path" => {
            let raw = msg.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if raw.is_empty() {
                notify(webview, json!({ "type": "noop" }));
                return false;
            }
            let p = PathBuf::from(&raw);
            if !is_doc_path(&p) {
                notify(webview, json!({ "type": "open-failed", "path": raw }));
                return false;
            }
            match load_path_into_state(&p, state) {
                Ok(name) => {
                    window.set_title(&format!("{} · {}", APP_TITLE, name));
                    let abs = state.lock().ok().and_then(|s| s.current_path.clone());
                    if let Some(abs) = abs {
                        restart_watch(&abs, state, proxy.clone());
                    }
                    notify(webview, json!({ "type": "current" }));
                }
                Err(_) => notify(webview, json!({ "type": "open-failed", "path": raw })),
            }
            false
        }
        "set-title" => {
            let name = msg.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if name.is_empty() {
                window.set_title(APP_TITLE);
            } else {
                window.set_title(&format!("{} · {}", APP_TITLE, name));
            }
            false
        }
        "quit" | "close" => true,
        _ => false,
    }
}
