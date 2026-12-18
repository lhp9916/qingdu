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

type Resp = Response<Cow<'static, [u8]>>;

fn resp(status: u16, content_type: &str, body: impl Into<Cow<'static, [u8]>>) -> Resp {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(body.into())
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

fn serve_local(query: &str) -> Resp {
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
    let meta = match std::fs::metadata(&p) {
        Ok(m) => m,
        Err(_) => return not_found(),
    };
    if !meta.is_file() {
        return not_found();
    }
    match std::fs::read(&p) {
        Ok(bytes) => resp(200, ct, bytes),
        Err(_) => not_found(),
    }
}

fn welcome_html() -> &'static str {
    r#"<div style="font-family:system-ui,-apple-system,'Segoe UI','Microsoft YaHei',sans-serif;max-width:560px;margin:0 auto;text-align:center;padding:48px 24px;color:#333;">
<div style="width:64px;height:64px;line-height:64px;margin:0 auto 18px;border-radius:16px;background:#2f6f5e;color:#fff;font-size:32px;font-weight:700;">清</div>
<h1 style="margin:0 0 6px;font-size:30px;font-weight:700;letter-spacing:1px;">清读 <span style="font-weight:400;color:#888;font-size:18px;">QingDu</span></h1>
<p style="margin:0 0 28px;color:#777;font-size:15px;">轻量、专注的本地 Markdown 阅读器</p>
<button type="button" onclick="window.ipc &amp;&amp; window.ipc.postMessage(JSON.stringify({type:'open'}))" style="cursor:pointer;border:none;border-radius:10px;background:#2f6f5e;color:#fff;font-size:15px;padding:11px 26px;">打开 Markdown 文件</button>
<p style="margin:22px 0 0;color:#777;font-size:13px;">或者把 <code>.md</code> 文件直接拖进窗口</p>
<div style="margin-top:26px;color:#999;font-size:13px;line-height:2;">Ctrl+O 打开文件 · Ctrl+R 重新加载 · Ctrl+B 折叠大纲 · Ctrl+= / Ctrl+- 调整字号 · Ctrl+0 重置字号</div>
</div>"#
}

/// Handle one request from the webview. Never panics on bad input.
pub fn handle(req: &Request<Vec<u8>>, state: &Arc<std::sync::Mutex<AppState>>) -> Resp {
    let uri = req.uri();
    let path = uri.path();
    let query = uri.query().unwrap_or("");

    match path {
        "/" | "/index.html" => resp_static(200, "text/html; charset=utf-8", INDEX_HTML),
        "/assets/app.css" => resp_static(200, "text/css; charset=utf-8", APP_CSS),
        "/assets/app.js" => resp_static(200, "application/javascript; charset=utf-8", APP_JS),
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
        "/local" => serve_local(query),
        "/welcome" => resp_static(200, "text/html; charset=utf-8", welcome_html()),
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
