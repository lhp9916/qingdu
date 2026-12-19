//! Custom `qingdu://` protocol handler: static assets, API, syntax CSS, local images.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use http::{Request, Response};
use percent_encoding::percent_decode_str;

use crate::render;
use crate::AppState;

pub const INDEX_HTML: &str = include_str!("../assets/index.html");
pub const APP_CSS: &str = include_str!("../assets/app.css");
pub const APP_JS: &str = include_str!("../assets/app.js");
pub const BOOT_JS: &str = include_str!("../assets/boot.js");

/// 页面 CSP：脚本只允许同源文件（禁内联 handler / javascript:），外链图片允许，
/// 网络请求与 fetch 仅限同源——即使文档里混入了恶意 HTML 也无法外传数据。
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: http: https:; font-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'";

/// 图片（/local）单文件上限，防大文件内存占用。
const MAX_LOCAL_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

type Resp = Response<Cow<'static, [u8]>>;

/// 非 HTML 响应（/local 图片含 SVG、/api JSON、404 等）的 CSP：
/// 即使这些同源 URL 被顶层导航打开（如 SVG 作为文档），脚本与内联事件也不会执行。
pub const SUBRESOURCE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

fn resp(status: u16, content_type: &str, body: impl Into<Cow<'static, [u8]>>) -> Resp {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Content-Security-Policy", SUBRESOURCE_CSP)
        .body(body.into())
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

fn resp_html(status: u16, body: &'static str) -> Resp {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Content-Security-Policy", CSP)
        .body(Cow::Borrowed(body.as_bytes()))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

fn resp_static(status: u16, content_type: &str, body: &'static str) -> Resp {
    resp(status, content_type, Cow::Borrowed(body.as_bytes()))
}

fn not_found() -> Resp {
    resp_static(404, "text/plain; charset=utf-8", "404 Not Found")
}

/// Extract and percent-decode a query parameter value.
fn query_get(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = match pair.split_once('=') {
            Some(kv) => kv,
            None => (pair, ""),
        };
        let kd = percent_decode_str(k).decode_utf8_lossy();
        if kd == key {
            let vd = percent_decode_str(v).decode_utf8_lossy();
            return Some(vd.into_owned());
        }
    }
    None
}

fn content_type_for_image(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

fn serve_local(query: &str, state: &Arc<std::sync::Mutex<AppState>>) -> Resp {
    let Some(raw) = query_get(query, "path") else {
        return not_found();
    };
    let raw = raw.trim().trim_matches('"');
    if raw.is_empty() || raw.contains('\0') {
        return not_found();
    }
    let p = PathBuf::from(raw);
    if !p.is_absolute() {
        return not_found();
    }
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ct = match content_type_for_image(&ext) {
        Some(ct) => ct,
        None => return not_found(),
    };
    // 只允许读取当前文档所在目录（含子目录）内的图片，防止任意路径读取；
    // canonicalize 之后再比对，符号链接也跳不出去。
    let doc_dir = {
        let st = match state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.current_path
            .as_ref()
            .and_then(|f| f.parent().map(|d| d.to_path_buf()))
    };
    let Some(doc_dir) = doc_dir else {
        return not_found();
    };
    let (Ok(dir_canon), Ok(file_canon)) = (
        std::fs::canonicalize(&doc_dir),
        std::fs::canonicalize(&p),
    ) else {
        return not_found();
    };
    if !file_canon.starts_with(&dir_canon) {
        return not_found();
    }
    let meta = match std::fs::metadata(&file_canon) {
        Ok(m) => m,
        Err(_) => return not_found(),
    };
    if !meta.is_file() || meta.len() > MAX_LOCAL_IMAGE_BYTES {
        return not_found();
    }
    let mut data = Vec::new();
    let ok = match std::fs::File::open(&file_canon) {
        Ok(f) => {
            use std::io::Read;
            match f.take(MAX_LOCAL_IMAGE_BYTES + 1).read_to_end(&mut data) {
                Ok(_) => (data.len() as u64) <= MAX_LOCAL_IMAGE_BYTES,
                Err(_) => false,
            }
        }
        Err(_) => false,
    };
    if !ok {
        return not_found();
    }
    resp(200, ct, data)
}

/// Handle one request from the webview. Never panics on bad input.
pub fn handle(req: &Request<Vec<u8>>, state: &Arc<std::sync::Mutex<AppState>>) -> Resp {
    let uri = req.uri();
    let path = uri.path();
    let query = uri.query().unwrap_or("");

    match path {
        "/" | "/index.html" => resp_html(200, INDEX_HTML),
        "/assets/app.css" => resp_static(200, "text/css; charset=utf-8", APP_CSS),
        "/assets/app.js" => resp_static(200, "application/javascript; charset=utf-8", APP_JS),
        "/assets/boot.js" => resp_static(200, "application/javascript; charset=utf-8", BOOT_JS),
        "/api/current" => {
            let body = {
                let st = match state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                match &st.current {
                    Some(v) => serde_json::to_vec(v).unwrap_or_else(|_| b"null".to_vec()),
                    None => b"null".to_vec(),
                }
            };
            resp(200, "application/json; charset=utf-8", body)
        }
        "/api/syntax.css" => {
            let mode = query_get(query, "mode").unwrap_or_default();
            let css = render::syntax_css(&mode);
            resp_static(200, "text/css; charset=utf-8", css)
        }
        "/local" => serve_local(query, state),
        "/favicon.ico" => resp_static(204, "image/x-icon", ""),
        p if p.starts_with("/api/result/") => {
            let id = percent_decode_str(&p["/api/result/".len()..])
                .decode_utf8_lossy()
                .into_owned();
            // Take-and-delete in one critical section.
            match take_result(state, &id) {
                Some(v) => resp(
                    200,
                    "application/json; charset=utf-8",
                    serde_json::to_vec(&v).unwrap_or_default(),
                ),
                None => resp_static(404, "application/json; charset=utf-8", "{\"error\":\"not found\"}"),
            }
        }
        _ => not_found(),
    }
}

fn take_result(state: &Arc<std::sync::Mutex<AppState>>, id: &str) -> Option<serde_json::Value> {
    let mut st = match state.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    st.results.remove(id)
}
