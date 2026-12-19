//! Markdown → HTML rendering, outline extraction, stats and syntect CSS.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use syntect::highlighting::ThemeSet;
use syntect::html::{css_for_theme_with_class_style, ClassStyle};
use syntect::parsing::{BasicScopeStackOp, ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxSet};
use syntect::util::LinesWithEndings;

#[derive(Serialize, Clone, Debug)]
pub struct OutlineItem {
    pub level: u8,
    pub id: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Stats {
    pub words: usize,
    pub minutes: usize,
    pub bytes: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct Doc {
    pub path: Option<String>,
    pub name: String,
    pub html: String,
    pub outline: Vec<OutlineItem>,
    pub stats: Stats,
    pub ms: f64,
    pub mtime: u64,
}

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();
static CSS_LIGHT: OnceLock<String> = OnceLock::new();
static CSS_DARK: OnceLock<String> = OnceLock::new();

/// Profiling counters: time spent inside syntect (ns), highlighted blocks, highlighted chars.
pub static HL_NANOS: AtomicU64 = AtomicU64::new(0);
pub static HL_BLOCKS: AtomicU64 = AtomicU64::new(0);
pub static HL_CHARS: AtomicU64 = AtomicU64::new(0);

/// Base syntect set + bundled extras, built by build.rs into `syntaxes.dump`.
const SYNTAX_DUMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/syntaxes.dump"));

pub fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(|| syntect::dumps::from_binary::<SyntaxSet>(SYNTAX_DUMP))
}

/// Our own light/dark themes (QingDu Light / QingDu Dark) replace syntect's
/// washed-out stock palettes.
const THEME_LIGHT_SRC: &str = include_str!("../assets/themes/qingdu-light.tmTheme");
const THEME_DARK_SRC: &str = include_str!("../assets/themes/qingdu-dark.tmTheme");

pub fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(|| {
        let mut set = ThemeSet::new();
        for (name, src) in [("QingDu Light", THEME_LIGHT_SRC), ("QingDu Dark", THEME_DARK_SRC)] {
            let mut cursor = std::io::Cursor::new(src.as_bytes());
            match ThemeSet::load_from_reader(&mut cursor) {
                Ok(t) => {
                    set.themes.insert(name.to_string(), t);
                }
                Err(e) => eprintln!("qingdu: failed to load theme {name}: {e}"),
            }
        }
        if set.themes.is_empty() {
            ThemeSet::load_defaults()
        } else {
            set
        }
    })
}

/// Common fence languages whose regex tables are compiled ahead of time.
const WARM_LANGS: &[&str] = &[
    // Only the core languages are pre-compiled at startup (cheap with the
    // Oniguruma backend). Everything else — TSX, C/C++, Java, Markdown, TOML,
    // YAML, Dockerfile, ... — compiles lazily on first use, which keeps resident
    // memory small while common docs still open instantly.
    "rust", "js", "javascript", "python", "py", "bash", "sh", "shell", "zsh", "json", "html",
    "css", "ts", "typescript",
];

/// Warm up the syntax/theme tables, both CSS variants and the core languages.
/// Each syntax compiles its Oniguruma regex set on first use, so we pay the few
/// milliseconds for common languages once at startup instead of on the first render.
pub fn warmup() {
    let ss = syntax_set();
    let _ = syntax_css("light");
    let _ = syntax_css("dark");
    for lang in WARM_LANGS {
        warm_one(ss, lang);
    }
}

fn warm_one(ss: &SyntaxSet, lang: &str) {
    let sample = WARM_SAMPLES
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(lang))
        .map(|(_, s)| *s)
        .unwrap_or(GENERIC_WARM_SAMPLE);
    // 走与正式渲染相同的 highlight_code，把该语言的 regex 与本线程的 scope→class 缓存都热起来
    let _ = highlight_code(sample, lang, ss);
}

/// Warm up language by language, reporting memory after each (used by `--memprobe`).
pub fn warmup_traced(show: &dyn Fn(&str)) {
    let ss = syntax_set();
    show("after SyntaxSet");
    let _ = syntax_css("light");
    let _ = syntax_css("dark");
    show("after css x2");
    for lang in WARM_LANGS {
        warm_one(ss, lang);
        show(&format!("after warm {lang}"));
    }
}

const GENERIC_WARM_SAMPLE: &str = "// comment\n# comment\n/* block */\n<!-- html -->\nconst a = \"str\"; let x = 1;\nfn main() { return 0; }\n";

/// Kitchen-sink snippets per language: syntect compiles each regex lazily on first
/// use, so exercising common constructs up front keeps the first real document fast.
const WARM_SAMPLES: &[(&str, &str)] = &[
    ("rust", r##"//! Doc comment
#[derive(Debug, Clone)]
pub struct Point<'a, T: Copy> { pub x: T, pub y: &'a str }
impl<'a, T: Copy + std::fmt::Debug> Point<'a, T> {
    /// `inline code` in docs
    pub fn new(x: T, y: &'a str) -> Self { Self { x, y } }
    #[allow(dead_code)]
    fn calc(&self, n: u32) -> Result<i64, String> {
        let v = match n { 0 => 0i64, 1..=9 => n as i64 * 2, _ => { return Err(format!("bad {n}")); } };
        let s = r#"raw "string" \n"#; let c = 'x'; let b = b"bytes"; let f = 1_000.5e-3f64;
        let cl = |a: i64| -> i64 { a + v };
        println!("{} {} {:?} {c} {b:?} {f} {s}", cl(1), self.x, self.y);
        unsafe { let p = &self.x as *const T; let _ = *p; }
        Ok(v)
    }
}
macro_rules! m { ($x:expr) => { $x + 1 }; }
trait Tr { fn go(&self) {} }
enum E { A, B(u8), C { z: bool } }
use std::collections::{HashMap, HashSet};
"##),
    ("js", r##"import React, { useState } from "react";
import * as fs from 'node:fs';
/** JSDoc @param {string} name @returns {Promise<number>} */
export default class Widget extends Base {
  static count = 0;
  #secret = 42;
  constructor(a = 1, ...rest) { super(a); this.name = `w-${a + 1}`; }
  async *stream() { yield await fetch("https://api.example.com/v1?q=1", { method: "POST", body: JSON.stringify({ a }) }); }
  get value() { return this.#secret ?? 0; }
  set value(v) { this.#secret = v; }
}
const re = /^[a-z_][\w.-]*$/gi, big = 0x1f + 1e3 + .25e-2 + 123n;
let ok = true && !false || null === undefined ? 1 : 0;
switch (ok) { case true: break; default: console.warn(`x${ok}`); }
try { throw new TypeError("boom"); } catch (err) { console.error(err?.message || String(err)); } finally { ok = !ok; }
const fn = async (x) => { for (const t of [1, 2, 3]) { if (t > x) return t; } return 0; };
function* gen() { yield* [1, 2]; }
// line comment
/* block comment */
const el = <Widget prop={true} {...rest}>{fn(2)}</Widget>;
export { fs, fn, gen };
"##),
    ("python", r##"#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Module docstring with `code` and unicode 中文."""
from __future__ import annotations
import os, sys as system
from typing import Dict, List, Optional
@dataclass
class Point:
    x: float = 0.0
    y: float = 0.0
    def dist(self, other: "Point") -> float:
        return ((self.x - other.x) ** 2 + (self.y - other.y) ** 2) ** 0.5
async def main(items: List[int] = [1, 2, 3]) -> Optional[int]:
    total = 0
    for i, v in enumerate(items):
        if v % 2 == 0: continue
        elif v > 10: break
        else: total += v
    try:
        with open("data.txt", "r", encoding="utf-8") as f:
            data = f.read()
        while total < 100: total *= 2
    except (OSError, ValueError) as exc:
        raise RuntimeError(f"failed: {exc!r}") from exc
    finally:
        print('done', {k: v for k, v in os.environ.items()}, lambda z: z * 2)
    return await asyncio.sleep(0) or None
"##),
    ("bash", r##"#!/usr/bin/env bash
set -euo pipefail
NAME="${1:-world}"
export PATH="$HOME/bin:$PATH"
foo() { local n=$#; echo "hello $NAME ($n)"; }
for f in *.md; do
  case "$f" in
    *.draft) echo "skip $f" ;;
    *) printf '%s\n' "$(basename "$f")" ;;
  esac
done
if [[ -f /etc/passwd && ! -z "$NAME" ]]; then grep -nE '^root:' /etc/passwd | cut -d: -f1 > /tmp/out.txt; fi
cat <<'EOF'
heredoc text $notexpanded
EOF
"##),
    ("json", r##"{ "name": "qingdu", "version": 1, "ok": true, "off": false, "nil": null, "list": [1, -2.5, 3e4, "x"], "nested": { "k": { "deep": [true] } } }
"##),
    ("ts", r##"import type { Request, Response } from "express";
interface User<T extends string = string> { id: number; name: T; tags?: ReadonlyArray<string>; }
type Result<T> = { ok: true; value: T } | { ok: false; error: Error };
enum Color { Red = 1, Green = "g" }
const handler = async (req: Request, res: Response): Promise<void> => { const u = req.body as User; if (!u?.name) { res.status(400).json({ error: "bad" }); return; } res.json(`hi ${u.name}`); };
class Store<T> { private items: Map<string, T> = new Map(); get(k: string): T | undefined { return this.items.get(k); } }
export default handler;
"##),
    ("css", r##"/* theme */ @import url("base.css"); :root { --accent: #0969da; --reading-size: 16px; }
@media (prefers-color-scheme: dark) { body > .content { background: rgb(13, 17, 23); color: #e6edf3 !important; } }
a:hover, .btn::after { border: 1px solid rgba(255, 255, 255, .12); transform: translateX(calc(100% - 2px)); }
"##),
    ("html", r##"<!DOCTYPE html><html lang="zh-CN"><head><meta charset="utf-8"><title>t</title><link rel="stylesheet" href="a.css"></head><body><div class="x" data-id="1" style="display:none"><!-- comment --><script>const a = 1 < 2;</script><img src="a.png" alt="x" /></div></body></html>
"##),
];

/// Highlight CSS for the requested mode ("dark" → dark palette, anything else → light).
pub fn syntax_css(mode: &str) -> &'static str {
    let dark = mode.eq_ignore_ascii_case("dark");
    let cell = if dark { &CSS_DARK } else { &CSS_LIGHT };
    cell.get_or_init(|| {
        let ts = theme_set();
        let name = if dark { "QingDu Dark" } else { "QingDu Light" };
        let theme = ts.themes.get(name).or_else(|| ts.themes.values().next());
        let raw = match theme {
            Some(t) => css_for_theme_with_class_style(t, ClassStyle::Spaced).unwrap_or_default(),
            None => String::new(),
        };
        // syntect's stock themes have a few low-contrast token colours (comments,
        // strings, punctuation). Nudge every `color:` value until it clears 4.5:1
        // against the code-block background, keeping the hue.
        let bg = if dark { (23u8, 26u8, 34u8) } else { (246u8, 248u8, 250u8) };
        adjust_syntax_css_contrast(&raw, bg, !dark)
    })
}

fn srgb_lin(v: u8) -> f64 {
    let c = v as f64 / 255.0;
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn rel_lum(c: (u8, u8, u8)) -> f64 {
    0.2126 * srgb_lin(c.0) + 0.7152 * srgb_lin(c.1) + 0.0722 * srgb_lin(c.2)
}

fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (l1, l2) = (rel_lum(a), rel_lum(b));
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn hex_byte(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_hex3(s: &str) -> Option<(u8, u8, u8)> {
    let b = s.as_bytes();
    if b.len() != 6 {
        return None;
    }
    Some((
        hex_byte(b[0])? * 16 + hex_byte(b[1])?,
        hex_byte(b[2])? * 16 + hex_byte(b[3])?,
        hex_byte(b[4])? * 16 + hex_byte(b[5])?,
    ))
}

fn push_hex(out: &mut String, c: (u8, u8, u8)) {
    use std::fmt::Write;
    let _ = write!(out, "#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
}

/// Rewrite every `color: #rrggbb` value in a syntect stylesheet so its contrast
/// against `bg` is at least 4.6:1, mixing towards black (light themes) or white
/// (dark themes). Backgrounds / font styles are left untouched.
fn adjust_syntax_css_contrast(css: &str, bg: (u8, u8, u8), darken: bool) -> String {
    let mut out = String::with_capacity(css.len() + 64);
    for line in css.split_inclusive('\n') {
        let is_color_prop = line.contains("color:") && !line.contains("background");
        if !is_color_prop {
            out.push_str(line);
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'#' && i + 7 <= bytes.len() {
                if let Some(rgb) = parse_hex3(&line[i + 1..i + 7]) {
                    let mut c = rgb;
                    let target: (u8, u8, u8) = if darken { (0, 0, 0) } else { (255, 255, 255) };
                    let mut t = 0.0f64;
                    while contrast_ratio(c, bg) < 4.6 && t < 1.0 {
                        t += 0.04;
                        let mix = |a: u8, b: u8| -> u8 { ((a as f64) * (1.0 - t) + (b as f64) * t).round() as u8 };
                        c = (mix(rgb.0, target.0), mix(rgb.1, target.1), mix(rgb.2, target.2));
                    }
                    push_hex(&mut out, c);
                    i += 7;
                    continue;
                }
            }
            // Copy one UTF-8 scalar verbatim.
            let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            out.push_str(&line[i..i + ch_len]);
            i += ch_len;
        }
    }
    out
}

pub fn escape_html(s: &str, out: &mut String) {
    // \u6279\u91CF\u62F7\u8D1D\u975E\u8F6C\u4E49\u7247\u6BB5\uFF08\u8F93\u51FA\u4E0E\u9010\u5B57\u7B26\u7248\u5B8C\u5168\u4E00\u81F4\uFF0C\u4F46\u957F\u6587\u672C\u5FEB\u5F97\u591A\uFF09
    let b = s.as_bytes();
    let mut last = 0usize;
    for (i, &ch) in b.iter().enumerate() {
        let rep = match ch {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        if last < i {
            out.push_str(&s[last..i]);
        }
        out.push_str(rep);
        last = i + 1;
    }
    if last < s.len() {
        out.push_str(&s[last..]);
    }
}

fn escaped(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    escape_html(s, &mut o);
    o
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF      // kana
        | 0x3400..=0x4DBF    // CJK ext A
        | 0x4E00..=0x9FFF    // CJK unified
        | 0xAC00..=0xD7AF    // hangul
        | 0xF900..=0xFAFF    // compatibility ideographs
        | 0x20000..=0x2A6DF  // ext B
    )
}

fn count_words(text: &str) -> usize {
    let mut words = 0usize;
    let mut in_word = false;
    for c in text.chars() {
        if is_cjk(c) {
            words += 1;
            in_word = false;
        } else if c.is_alphanumeric() {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else if c == '\'' || c == '_' {
            // keep contractions / snake_case as one word
        } else {
            in_word = false;
        }
    }
    words
}

/// Lexically normalize a path (resolve `.` and `..` without touching the filesystem).
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 链接目标白名单：仅 http/https/mailto/页内锚点/相对路径；其余（javascript:、data:、
/// vbscript:、file: 等）一律替换为 "#"。
pub fn safe_href(dest: &str) -> String {
    let d = dest.trim();
    if d.is_empty() {
        return String::new();
    }
    let lower = d.to_ascii_lowercase();
    for scheme in ["http://", "https://", "mailto:"] {
        if lower.starts_with(scheme) {
            return d.to_string();
        }
    }
    if d.starts_with('#') {
        return d.to_string();
    }
    // 相对链接：首个 / ? # 之前的片段若含 ':' 则视为带 scheme（危险）
    let head = d.split(['/', '?', '#']).next().unwrap_or("");
    if head.contains(':') {
        return "#".to_string();
    }
    d.to_string()
}

/// 原始 HTML 白名单：只保留排版相关且无脚本能力的标签/属性。
const SAFE_TAGS: &[&str] = &[
    "kbd", "sup", "sub", "br", "hr", "wbr", "b", "strong", "i", "em", "u", "s", "del", "ins",
    "mark", "small", "code", "span", "div", "p", "details", "summary", "blockquote", "ul", "ol",
    "li", "a",
];
// 注意：不允许用户 HTML 使用 id / class —— 否则可伪造应用自身 UI（如 #update-pill、
// #toast、.update-btn-primary）并劫持 getElementById 查询（DOM clobbering）。
const SAFE_ATTRS: &[&str] = &[
    "title", "align", "colspan", "rowspan", "open", "start",
];

fn tag_name_of(s: &str) -> &str {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
        i += 1;
    }
    &s[..i]
}

/// 净化一段原始 HTML：未知标签按文本转义、注释丢弃、属性白名单（无 on*、无 style），
/// &lt;a&gt; 仅保留安全 href。这样 Markdown 里混入的 &lt;img onerror&gt; / &lt;script&gt; 不会执行。
pub fn sanitize_html(raw: &str, out: &mut String) {
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            // 按字符（而非字节）前进：原始 HTML 块里常有中文等多字节 UTF-8 文本，
            // 按字节切片会落在 char boundary 中间直接 panic。
            match raw[i..].chars().next() {
                Some(ch) => {
                    out.push(ch);
                    i += ch.len_utf8();
                }
                None => break,
            }
            continue;
        }
        if raw[i..].starts_with("<!--") {
            match raw[i + 4..].find("-->") {
                Some(end) => i = i + 4 + end + 3,
                None => break,
            }
            continue;
        }
        // 找到标签结束 '>'（跳过引号里的 '>'）
        let mut j = i + 1;
        let mut quote: Option<u8> = None;
        while j < b.len() {
            let c = b[j];
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == b'"' || c == b'\'' => quote = Some(c),
                None if c == b'>' => break,
                _ => {}
            }
            j += 1;
        }
        if j >= b.len() {
            escape_html(&raw[i..], out);
            break;
        }
        let inner = &raw[i + 1..j];
        let closing = inner.starts_with('/');
        let body = if closing { &inner[1..] } else { inner };
        let trimmed = body.trim_start();
        let name = tag_name_of(trimmed).to_ascii_lowercase();
        let rest = &trimmed[tag_name_of(trimmed).len()..];
        if name.is_empty() || !SAFE_TAGS.contains(&name.as_str()) {
            escape_html(&raw[i..=j], out);
            i = j + 1;
            continue;
        }
        if closing {
            out.push_str("</");
            out.push_str(&name);
            out.push('>');
            i = j + 1;
            continue;
        }
        // 解析属性
        let mut attr_out = String::new();
        let mut self_close = false;
        let rb = rest.as_bytes();
        let mut k = 0;
        let mut bad = false;
        while k < rb.len() {
            while k < rb.len() && (rb[k] as char).is_ascii_whitespace() {
                k += 1;
            }
            if k >= rb.len() {
                break;
            }
            if rb[k] == b'/' {
                self_close = true;
                k += 1;
                continue;
            }
            // 属性名只允许 ASCII；非 ASCII 一律视为畸形标签整段转义（也保证下面的字节切片落在字符边界上）
            if !rb[k].is_ascii() {
                bad = true;
                break;
            }
            let start = k;
            while k < rb.len()
                && rb[k].is_ascii()
                && !(rb[k] as char).is_ascii_whitespace()
                && rb[k] != b'='
                && rb[k] != b'/'
            {
                k += 1;
            }
            let aname = rest[start..k].to_ascii_lowercase();
            if aname.is_empty()
                || aname
                    .chars()
                    .any(|c| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            {
                bad = true;
                break;
            }
            while k < rb.len() && (rb[k] as char).is_ascii_whitespace() {
                k += 1;
            }
            let mut aval: Option<String> = None;
            if k < rb.len() && rb[k] == b'=' {
                k += 1;
                while k < rb.len() && (rb[k] as char).is_ascii_whitespace() {
                    k += 1;
                }
                if k < rb.len() && (rb[k] == b'"' || rb[k] == b'\'') {
                    let q = rb[k];
                    k += 1;
                    let vs = k;
                    while k < rb.len() && rb[k] != q {
                        k += 1;
                    }
                    aval = Some(rest[vs..k].to_string());
                    if k < rb.len() {
                        k += 1;
                    }
                } else {
                    let vs = k;
                    while k < rb.len()
                        && !(rb[k] as char).is_ascii_whitespace()
                        && rb[k] != b'/'
                    {
                        k += 1;
                    }
                    aval = Some(rest[vs..k].to_string());
                }
            }
            let allowed = (name == "a" && aname == "href") || SAFE_ATTRS.contains(&aname.as_str());
            if allowed {
                if aname == "href" {
                    let href = safe_href(&aval.unwrap_or_default());
                    attr_out.push_str(" href=\"");
                    escape_html(&href, &mut attr_out);
                    attr_out.push('"');
                } else if aname == "open" {
                    attr_out.push_str(" open");
                } else {
                    attr_out.push(' ');
                    attr_out.push_str(&aname);
                    attr_out.push_str("=\"");
                    escape_html(&aval.unwrap_or_default(), &mut attr_out);
                    attr_out.push('"');
                }
            }
        }
        if bad {
            escape_html(&raw[i..=j], out);
            i = j + 1;
            continue;
        }
        out.push('<');
        out.push_str(&name);
        out.push_str(&attr_out);
        if self_close {
            out.push_str(" /");
        }
        out.push('>');
        i = j + 1;
    }
}

/// Turn an image destination into the URL the webview should load.
/// Relative paths are resolved against the markdown file's directory and
/// rewritten to `/local?path=<urlencoded absolute path>`.
fn rewrite_image_src(dest: &str, base_dir: Option<&Path>) -> String {
    let trimmed = dest.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("//")
        || lower.starts_with("blob:")
        || lower.starts_with("mailto:")
    {
        return trimmed.to_string();
    }
    if lower.starts_with("/local?path=") {
        return trimmed.to_string();
    }

    let mut raw = trimmed.to_string();
    // file:///C:/x.png → C:/x.png
    if lower.starts_with("file:///") {
        raw = trimmed[8..].to_string();
    } else if lower.starts_with("file://") {
        raw = trimmed[7..].to_string();
    }
    // strip query/fragment and decode %20 style escapes
    if let Some(i) = raw.find(|c| c == '?' || c == '#') {
        raw.truncate(i);
    }
    let decoded = percent_encoding::percent_decode_str(&raw)
        .decode_utf8_lossy()
        .into_owned();
    let decoded = decoded.replace('/', &std::path::MAIN_SEPARATOR.to_string());

    let p = PathBuf::from(&decoded);
    let abs: PathBuf = if p.is_absolute() {
        p
    } else if let Some(base) = base_dir {
        base.join(p)
    } else {
        // cannot resolve without a base dir → keep as authored
        return trimmed.to_string();
    };
    let norm = normalize_path(&abs);
    let s = norm.to_string_lossy().replace('\\', "/");
    format!("/local?path={}", utf8_percent_encode(&s, NON_ALPHANUMERIC))
}

/// Extract a usable syntect token from a fence info string ("rust,no_run" → "rust").
fn lang_token(info: &str) -> String {
    let first = info
        .trim()
        .split(|c: char| c.is_whitespace() || c == ',' || c == '{' || c == ':')
        .next()
        .unwrap_or("");
    first
        .trim()
        .trim_matches(|c| c == '.' || c == '{' || c == '}')
        .to_ascii_lowercase()
}

fn is_plain_token(token: &str) -> bool {
    token.is_empty() || matches!(token, "text" | "txt" | "plain" | "plaintext" | "none")
}

/// Fence info tokens that differ from the syntax extension/name.
fn alias_token(token: &str) -> &str {
    match token {
        "typescript" | "mts" | "cts" => "ts",
        "tsx" | "typescriptreact" => "tsx",
        "jsx" => "tsx",
        "csharp" | "c#" | "dotnet" => "cs",
        "docker" | "containerfile" => "dockerfile",
        "ps1" | "pwsh" | "ps" => "powershell",
        "yml" => "yaml",
        "golang" => "go",
        "objc" | "objective-c" => "m",
        "c++" => "cpp",
        other => other,
    }
}

fn highlight_code(code: &str, token: &str, ss: &SyntaxSet) -> String {
    if is_plain_token(token) {
        return escaped(code);
    }
    let token = alias_token(token);
    let syntax = match ss
        .find_syntax_by_token(token)
        .or_else(|| ss.find_syntax_by_extension(token))
        .or_else(|| ss.find_syntax_by_name(token))
    {
        Some(s) => s,
        None => return escaped(code),
    };
    let mut parse_state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut html = String::with_capacity(code.len() * 2 + 64);
    let mut open_spans: isize = 0;
    for line in LinesWithEndings::from(code) {
        if let Ok(ops) = parse_state.parse_line(line, ss) {
            let (formatted, delta) = classed_spans(line, &ops, &mut stack);
            open_spans += delta;
            html.push_str(&formatted);
        }
    }
    for _ in 0..open_spans {
        html.push_str("</span>");
    }
    html
}

thread_local! {
    static SCOPE_CLASSES: RefCell<HashMap<Scope, Rc<str>>> = RefCell::new(HashMap::new());
}

/// \u4E00\u4E2A Scope \u5728 ClassStyle::Spaced \u4E0B\u5BF9\u5E94\u7684 class \u6587\u672C\uFF08\u539F\u5B50\u540D\u4EE5\u7A7A\u683C\u8FDE\u63A5\uFF09\u3002
/// \u6309\u7EBF\u7A0B\u7F13\u5B58\uFF1A\u672A\u547D\u4E2D\u65F6\u624D\u8D70 syntect\uFF08\u5185\u90E8\u4F1A\u9501\u5168\u5C40 SCOPE_REPO\uFF09\uFF1B\u547D\u4E2D\u540E\u4E0D\u518D\u62A2\u9501\u3002
fn scope_classes_into(scope: Scope, out: &mut String) {
    SCOPE_CLASSES.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some(v) = map.get(&scope) {
            out.push_str(v);
            return;
        }
        let joined: Rc<str> = scope.build_string().replace('.', " ").into();
        out.push_str(&joined);
        map.insert(scope, joined);
    });
}

/// \u4E0E syntect::html::line_tokens_to_classed_spans \u9010\u5B57\u8282\u4E00\u81F4\uFF0C
/// \u4F46 scope\u2192class \u8D70\u7EBF\u7A0B\u672C\u5730\u7F13\u5B58\uFF0C\u907F\u514D\u6BCF token \u62A2\u5168\u5C40\u9501\uFF08\u8FD9\u662F\u5E76\u884C\u9AD8\u4EAE\u7684\u4E3B\u8981\u74F6\u9888\uFF09\u3002
fn classed_spans(line: &str, ops: &[(usize, ScopeStackOp)], stack: &mut ScopeStack) -> (String, isize) {
    let mut s = String::with_capacity(line.len() + ops.len() * 8);
    let mut cur = 0usize;
    let mut delta = 0isize;
    let mut span_empty = false;
    let mut span_start = 0usize;
    for &(i, ref op) in ops {
        if i > cur {
            span_empty = false;
            escape_html(&line[cur..i], &mut s);
            cur = i;
        }
        let _ = stack.apply_with_hook(op, |basic, _| match basic {
            BasicScopeStackOp::Push(scope) => {
                span_start = s.len();
                span_empty = true;
                s.push_str("<span class=\"");
                scope_classes_into(scope, &mut s);
                s.push_str("\">");
                delta += 1;
            }
            BasicScopeStackOp::Pop => {
                if !span_empty {
                    s.push_str("</span>");
                } else {
                    s.truncate(span_start);
                }
                delta -= 1;
                span_empty = false;
            }
        });
    }
    escape_html(&line[cur..], &mut s);
    (s, delta)
}

struct CodeJob {
    lang_info: String,
    code: String,
}

/// \u56F4\u680F\u4EE3\u7801\u603B\u5B57\u7B26 \u2264 \u6B64\u503C\uFF1A\u5168\u90E8\u9AD8\u4EAE\uFF08\u666E\u901A\u6587\u7AE0\uFF09\u3002
const HL_FULL_CHARS: usize = 24_000;
/// \u5927\u6587\u6863\u7684\u786E\u5B9A\u6027\u9AD8\u4EAE\u4E0A\u9650\uFF08\u6309\u6587\u6863\u987A\u5E8F\u7D2F\u8BA1\u5B57\u7B26\u6570\uFF09\uFF1A\u8D85\u8FC7\u540E\u5176\u4F59\u4EE3\u7801\u5757\u8F93\u51FA\u7EAF\u6587\u672C\u3002
/// \u53D6\u4EE3\u65E7\u7684\u5899\u949F\u9884\u7B97\u2014\u2014\u540C\u6837\u7684\u8F93\u5165\u6C38\u8FDC\u5F97\u5230\u540C\u6837\u7684\u8F93\u51FA\uFF0C\u4E0D\u518D\u968F\u673A\u5668\u5FEB\u6162\u6296\u52A8\u3002
const HL_MAX_CHARS: usize = 150_000;
/// \u5927\u6587\u6863\u91CC\u5355\u5757\u8D85\u8FC7\u6B64\u5B57\u7B26\u6570\u4E0D\u505A\u8BED\u6CD5\u9AD8\u4EAE\uFF08\u76F4\u63A5\u8F6C\u4E49\u8F93\u51FA\uFF09\u3002
const HL_JOB_MAX_CHARS: usize = 8_000;
/// \u5C0F\u6587\u6863\u4F4E\u4E8E\u6B64\u5B57\u7B26\u6570\u76F4\u63A5\u987A\u5E8F\u9AD8\u4EAE\uFF0C\u4E0D\u8D77\u7EBF\u7A0B\u3002
const HL_PARALLEL_MIN_CHARS: usize = 4_000;

fn plain_code(code: &str) -> String {
    escaped(code)
}

/// \u6309\u6587\u6863\u987A\u5E8F\u51B3\u5B9A\u54EA\u4E9B\u4EE3\u7801\u5757\u9700\u8981\u9AD8\u4EAE\uFF08\u786E\u5B9A\u6027\uFF0C\u4E0E\u673A\u5668\u6027\u80FD\u65E0\u5173\uFF09\u3002
fn plan_highlight(jobs: &[CodeJob]) -> Vec<bool> {
    let total: usize = jobs.iter().map(|j| j.code.len()).sum();
    if total <= HL_FULL_CHARS {
        return vec![true; jobs.len()];
    }
    let mut plan = vec![false; jobs.len()];
    let mut used = 0usize;
    let mut exhausted = false;
    for (i, j) in jobs.iter().enumerate() {
        let n = j.code.len();
        if exhausted || n > HL_JOB_MAX_CHARS {
            continue;
        }
        if used + n > HL_MAX_CHARS {
            exhausted = true;
            continue;
        }
        used += n;
        plan[i] = true;
    }
    plan
}

/// Highlight every code block of a document. Small documents are all highlighted;
/// large ones use a deterministic character budget and are spread across CPU cores
/// (each worker keeps its own scope\u2192class cache so threads do not serialise on
/// syntect's global scope repository).
fn highlight_jobs(jobs: &[CodeJob], ss: &'static SyntaxSet) -> Vec<String> {
    let n = jobs.len();
    let mut outputs: Vec<String> = vec![String::new(); n];
    if n == 0 {
        return outputs;
    }
    let t0 = Instant::now();
    let total_chars: usize = jobs.iter().map(|j| j.code.len()).sum();
    let plan = plan_highlight(jobs);
    let planned: Vec<usize> = (0..n).filter(|&i| plan[i]).collect();
    let mut highlighted_chars = 0u64;
    let mut highlighted_blocks = 0u64;
    // QINGDU_HL_THREADS \u4EC5\u7528\u4E8E\u6027\u80FD\u8BCA\u65AD/\u57FA\u51C6\uFF08\u9ED8\u8BA4\u7528\u5168\u90E8\u53EF\u7528\u6838\uFF09
    let avail = std::env::var("QINGDU_HL_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&v| v >= 1)
        .unwrap_or_else(|| std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1));
    let threads = avail.min(planned.len().max(1)).min(16);
    if threads <= 1 || total_chars < HL_PARALLEL_MIN_CHARS || planned.len() <= 8 {
        for &i in &planned {
            outputs[i] = highlight_code(&jobs[i].code, &lang_token(&jobs[i].lang_info), ss);
            highlighted_chars += jobs[i].code.len() as u64;
            highlighted_blocks += 1;
        }
    } else {
        let next = AtomicU64::new(0);
        let planned_ref = &planned;
        let parts: Vec<Vec<(usize, String)>> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let next = &next;
                handles.push(scope.spawn(move || {
                    let mut local: Vec<(usize, String)> = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed) as usize;
                        if k >= planned_ref.len() {
                            break;
                        }
                        let i = planned_ref[k];
                        let html = highlight_code(&jobs[i].code, &lang_token(&jobs[i].lang_info), ss);
                        local.push((i, html));
                    }
                    local
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for part in parts {
            for (i, html) in part {
                highlighted_chars += jobs[i].code.len() as u64;
                highlighted_blocks += 1;
                outputs[i] = html;
            }
        }
    }
    for (i, slot) in outputs.iter_mut().enumerate() {
        if !plan[i] {
            *slot = plain_code(&jobs[i].code);
        }
    }
    HL_NANOS.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
    HL_BLOCKS.fetch_add(highlighted_blocks, Ordering::Relaxed);
    HL_CHARS.fetch_add(highlighted_chars, Ordering::Relaxed);
    outputs
}

struct Writer<'a> {
    out: String,
    base_dir: Option<&'a Path>,
    outline: Vec<OutlineItem>,
    heading_count: usize,
    in_heading: Option<(u8, String, String)>,
    /// (lang_info, job index) while inside a code block.
    code: Option<(String, usize)>,
    image: Option<(String, String, String)>, // dest, title, alt buffer
    last_li_pos: Option<usize>,
    table_align: Vec<Alignment>,
    in_table_head: bool,
    table_cell: usize,
    fn_numbers: HashMap<String, usize>,
    fn_order: Vec<String>,
    cur_fn: Option<String>,
}

impl<'a> Writer<'a> {
    fn new(base_dir: Option<&'a Path>, cap: usize) -> Self {
        Writer {
            out: String::with_capacity(cap),
            base_dir,
            outline: Vec::new(),
            heading_count: 0,
            in_heading: None,
            code: None,
            image: None,
            last_li_pos: None,
            table_align: Vec::new(),
            in_table_head: false,
            table_cell: 0,
            fn_numbers: HashMap::new(),
            fn_order: Vec::new(),
            cur_fn: None,
        }
    }

    fn footnote_number(&mut self, name: &str) -> usize {
        if let Some(n) = self.fn_numbers.get(name) {
            return *n;
        }
        let n = self.fn_numbers.len() + 1;
        self.fn_numbers.insert(name.to_string(), n);
        self.fn_order.push(name.to_string());
        n
    }

    fn write_code_block(&mut self, lang_info: &str, highlighted: &str) {
        let token = lang_token(lang_info);
        let display = if token.is_empty() { "text".to_string() } else { token.clone() };
        self.out.push_str("<div class=\"code-block\" data-lang=\"");
        self.out.push_str(&escaped(&display));
        self.out.push_str("\"><div class=\"code-bar\"><span class=\"code-lang\">");
        self.out.push_str(&escaped(&display));
        self.out.push_str("</span><button class=\"copy-btn\" type=\"button\">复制</button></div><pre class=\"syntax\"><code>");
        self.out.push_str(highlighted);
        self.out.push_str("</code></pre></div>\n");
    }

    fn emit_img(&mut self, dest: &str, title: &str, alt: &str) {
        let src = rewrite_image_src(dest, self.base_dir);
        self.out.push_str("<img src=\"");
        self.out.push_str(&escaped(&src));
        self.out.push_str("\" alt=\"");
        self.out.push_str(&escaped(alt));
        if !title.is_empty() {
            self.out.push_str("\" title=\"");
            self.out.push_str(&escaped(title));
        }
        self.out.push_str("\" />");
    }
}

fn table_align_attr(a: Option<&Alignment>) -> &'static str {
    match a {
        Some(Alignment::Left) => " style=\"text-align: left\"",
        Some(Alignment::Center) => " style=\"text-align: center\"",
        Some(Alignment::Right) => " style=\"text-align: right\"",
        _ => "",
    }
}

pub struct RenderOutput {
    pub html: String,
    pub outline: Vec<OutlineItem>,
    pub words: usize,
}

/// Owned mirror of pulldown events so code blocks can be highlighted up-front.
enum Ev {
    Start(Tag<'static>),
    End(TagEnd),
    Text(String),
    Code(String),
    InlineMath(String),
    DisplayMath(String),
    Html(String),
    InlineHtml(String),
    FootnoteReference(String),
    SoftBreak,
    HardBreak,
    Rule,
    TaskListMarker(bool),
}

fn own(tag: Tag<'_>) -> Tag<'static> {
    use pulldown_cmark::CowStr;
    fn c(s: &str) -> CowStr<'static> {
        CowStr::from(s.to_string())
    }
    match tag {
        Tag::Paragraph => Tag::Paragraph,
        Tag::Heading { level, id, classes, attrs } => Tag::Heading {
            level,
            id: id.map(|s| c(&s)),
            classes: classes.iter().map(|s| c(s)).collect(),
            attrs: attrs.iter().map(|(k, v)| (c(k), v.as_ref().map(|x| c(x)))).collect(),
        },
        Tag::BlockQuote(k) => Tag::BlockQuote(k),
        Tag::CodeBlock(CodeBlockKind::Indented) => Tag::CodeBlock(CodeBlockKind::Indented),
        Tag::CodeBlock(CodeBlockKind::Fenced(s)) => Tag::CodeBlock(CodeBlockKind::Fenced(c(&s))),
        Tag::HtmlBlock => Tag::HtmlBlock,
        Tag::List(n) => Tag::List(n),
        Tag::Item => Tag::Item,
        Tag::FootnoteDefinition(s) => Tag::FootnoteDefinition(c(&s)),
        Tag::Table(a) => Tag::Table(a),
        Tag::TableHead => Tag::TableHead,
        Tag::TableRow => Tag::TableRow,
        Tag::TableCell => Tag::TableCell,
        Tag::Emphasis => Tag::Emphasis,
        Tag::Strong => Tag::Strong,
        Tag::Strikethrough => Tag::Strikethrough,
        Tag::Superscript => Tag::Superscript,
        Tag::Subscript => Tag::Subscript,
        Tag::Link { link_type, dest_url, title, id } => Tag::Link {
            link_type,
            dest_url: c(&dest_url),
            title: c(&title),
            id: c(&id),
        },
        Tag::Image { link_type, dest_url, title, id } => Tag::Image {
            link_type,
            dest_url: c(&dest_url),
            title: c(&title),
            id: c(&id),
        },
        Tag::MetadataBlock(k) => Tag::MetadataBlock(k),
        Tag::DefinitionList => Tag::DefinitionList,
        Tag::DefinitionListTitle => Tag::DefinitionListTitle,
        Tag::DefinitionListDefinition => Tag::DefinitionListDefinition,
    }
}

/// Render markdown text into HTML. `base_dir` is the directory of the source file (if any).
pub fn render_markdown(text: &str, base_dir: Option<&Path>) -> RenderOutput {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_FOOTNOTES);

    // Pass 1: collect events, pulling out code blocks for parallel highlighting.
    let mut events: Vec<Ev> = Vec::new();
    let mut jobs: Vec<CodeJob> = Vec::new();
    let mut job_of_start: HashMap<usize, usize> = HashMap::new();
    {
        let mut cur_code: Option<(usize, String, String)> = None; // start_idx, lang, buf
        for ev in Parser::new_ext(text, opts) {
            if let Some((_, _, ref mut buf)) = cur_code {
                match ev {
                    Event::End(TagEnd::CodeBlock) => {
                        let (start_idx, lang_info, code) = cur_code.take().unwrap();
                        let job_idx = jobs.len();
                        jobs.push(CodeJob { lang_info, code });
                        job_of_start.insert(start_idx, job_idx);
                        events.push(Ev::End(TagEnd::CodeBlock));
                    }
                    Event::Text(t) => buf.push_str(&t),
                    _ => {}
                }
                continue;
            }
            let ev_idx = events.len();
            match ev {
                Event::Start(Tag::CodeBlock(kind)) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    cur_code = Some((ev_idx, lang, String::new()));
                    events.push(Ev::Start(Tag::CodeBlock(CodeBlockKind::Indented)));
                }
                Event::Start(tag) => events.push(Ev::Start(own(tag))),
                Event::End(tag) => events.push(Ev::End(tag)),
                Event::Text(t) => events.push(Ev::Text(t.into_string())),
                Event::Code(t) => events.push(Ev::Code(t.into_string())),
                Event::InlineMath(t) => events.push(Ev::InlineMath(t.into_string())),
                Event::DisplayMath(t) => events.push(Ev::DisplayMath(t.into_string())),
                Event::Html(t) => events.push(Ev::Html(t.into_string())),
                Event::InlineHtml(t) => events.push(Ev::InlineHtml(t.into_string())),
                Event::FootnoteReference(t) => events.push(Ev::FootnoteReference(t.into_string())),
                Event::SoftBreak => events.push(Ev::SoftBreak),
                Event::HardBreak => events.push(Ev::HardBreak),
                Event::Rule => events.push(Ev::Rule),
                Event::TaskListMarker(b) => events.push(Ev::TaskListMarker(b)),
            }
        }
    }

    // Pass 2: syntax highlight all code blocks (parallel worker threads).
    let ss = syntax_set();
    let hl = highlight_jobs(&jobs, ss);

    // Pass 3: emit HTML in document order.
    let mut w = Writer::new(base_dir, text.len().saturating_mul(4).saturating_add(4096));
    for (ev_idx, event) in events.into_iter().enumerate() {
        // While inside an image, collect its alt text and swallow inner markup.
        if let Some((_, _, ref mut alt)) = w.image {
            match event {
                Ev::End(TagEnd::Image) => {
                    let (dest, title, alt_text) = w.image.take().unwrap();
                    w.emit_img(&dest, &title, &alt_text);
                }
                Ev::Text(t) | Ev::Code(t) => alt.push_str(&t),
                Ev::SoftBreak | Ev::HardBreak => alt.push(' '),
                _ => {}
            }
            continue;
        }
        // While inside a code block, only the End event matters.
        if let Some((ref lang, job_idx)) = w.code {
            if let Ev::End(TagEnd::CodeBlock) = event {
                let lang = lang.clone();
                let highlighted = hl.get(job_idx).map(|s| s.as_str()).unwrap_or("");
                w.code = None;
                w.write_code_block(&lang, highlighted);
            }
            continue;
        }

        match event {
            Ev::Start(tag) => match tag {
                Tag::Paragraph => w.out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    let lvl = heading_level(level);
                    w.heading_count += 1;
                    let id = format!("h-{}", w.heading_count);
                    w.out.push_str(&format!("<h{} id=\"{}\">", lvl, id));
                    w.in_heading = Some((lvl, id, String::new()));
                }
                Tag::BlockQuote(_) => w.out.push_str("<blockquote>\n"),
                Tag::CodeBlock(_) => {
                    let job_idx = job_of_start.get(&ev_idx).copied().unwrap_or(usize::MAX);
                    let lang = jobs.get(job_idx).map(|j| j.lang_info.clone()).unwrap_or_default();
                    w.code = Some((lang, job_idx));
                }
                Tag::HtmlBlock => {}
                Tag::List(start) => match start {
                    Some(n) if n != 1 => w.out.push_str(&format!("<ol start=\"{}\">\n", n)),
                    Some(_) => w.out.push_str("<ol>\n"),
                    None => w.out.push_str("<ul>\n"),
                },
                Tag::Item => {
                    w.last_li_pos = Some(w.out.len());
                    w.out.push_str("<li>");
                }
                Tag::FootnoteDefinition(name) => {
                    let n = w.footnote_number(&name);
                    w.cur_fn = Some(name.to_string());
                    w.out.push_str("<div class=\"footnote-definition\" id=\"");
                    w.out.push_str(&escaped(&name));
                    w.out.push_str("\"><sup class=\"footnote-definition-label\">");
                    w.out.push_str(&n.to_string());
                    w.out.push_str("</sup>");
                }
                Tag::Table(aligns) => {
                    w.table_align = aligns;
                    w.in_table_head = false;
                    w.table_cell = 0;
                    w.out.push_str("<div class=\"table-wrap\"><table>\n");
                }
                Tag::TableHead => {
                    w.in_table_head = true;
                    w.table_cell = 0;
                    w.out.push_str("<thead><tr>\n");
                }
                Tag::TableRow => {
                    w.table_cell = 0;
                    w.out.push_str("<tr>\n");
                }
                Tag::TableCell => {
                    let align = w.table_align.get(w.table_cell);
                    if w.in_table_head {
                        w.out.push_str("<th");
                    } else {
                        w.out.push_str("<td");
                    }
                    w.out.push_str(table_align_attr(align));
                    w.out.push('>');
                    w.table_cell += 1;
                }
                Tag::Emphasis => w.out.push_str("<em>"),
                Tag::Strong => w.out.push_str("<strong>"),
                Tag::Strikethrough => w.out.push_str("<del>"),
                Tag::Superscript => w.out.push_str("<sup>"),
                Tag::Subscript => w.out.push_str("<sub>"),
                Tag::Link { dest_url, title, .. } => {
                    let href = safe_href(&dest_url);
                    w.out.push_str("<a href=\"");
                    w.out.push_str(&escaped(&href));
                    if !title.is_empty() {
                        w.out.push_str("\" title=\"");
                        w.out.push_str(&escaped(&title));
                    }
                    w.out.push_str("\">");
                }
                Tag::Image { dest_url, title, .. } => {
                    w.image = Some((dest_url.to_string(), title.to_string(), String::new()));
                }
                Tag::MetadataBlock(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition => {}
            },
            Ev::End(end) => match end {
                TagEnd::Paragraph => w.out.push_str("</p>\n"),
                TagEnd::Heading(_) => {
                    if let Some((lvl, id, text)) = w.in_heading.take() {
                        w.out.push_str(&format!("</h{}>\n", lvl));
                        let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
                        w.outline.push(OutlineItem { level: lvl, id, text: clean });
                    }
                }
                TagEnd::BlockQuote(_) => w.out.push_str("</blockquote>\n"),
                TagEnd::CodeBlock => {}
                TagEnd::HtmlBlock => {}
                TagEnd::List(ordered) => {
                    w.out.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
                }
                TagEnd::Item => {
                    w.last_li_pos = None;
                    w.out.push_str("</li>\n");
                }
                TagEnd::FootnoteDefinition => {
                    if let Some(name) = w.cur_fn.take() {
                        let id = escaped(&name);
                        w.out.push_str("<a class=\"footnote-backref\" href=\"#fnref-");
                        w.out.push_str(&id);
                        w.out.push_str("\" role=\"doc-backlink\" aria-label=\"返回引用\" title=\"返回引用\">↩</a>");
                    }
                    w.out.push_str("</div>\n");
                }
                TagEnd::Table => w.out.push_str("</tbody></table></div>\n"),
                TagEnd::TableHead => {
                    w.out.push_str("</tr></thead>\n<tbody>\n");
                    w.in_table_head = false;
                    w.table_cell = 0;
                }
                TagEnd::TableRow => w.out.push_str("</tr>\n"),
                TagEnd::TableCell => {
                    w.out.push_str(if w.in_table_head { "</th>" } else { "</td>" });
                }
                TagEnd::Emphasis => w.out.push_str("</em>"),
                TagEnd::Strong => w.out.push_str("</strong>"),
                TagEnd::Strikethrough => w.out.push_str("</del>"),
                TagEnd::Superscript => w.out.push_str("</sup>"),
                TagEnd::Subscript => w.out.push_str("</sub>"),
                TagEnd::Link => w.out.push_str("</a>"),
                TagEnd::Image => {}
                TagEnd::MetadataBlock(_)
                | TagEnd::DefinitionList
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition => {}
            },
            Ev::Text(t) => {
                if let Some((_, _, ref mut buf)) = w.in_heading {
                    buf.push_str(&t);
                }
                escape_html(&t, &mut w.out);
            }
            Ev::Code(t) => {
                if let Some((_, _, ref mut buf)) = w.in_heading {
                    buf.push_str(&t);
                }
                w.out.push_str("<code>");
                escape_html(&t, &mut w.out);
                w.out.push_str("</code>");
            }
            Ev::InlineMath(t) => {
                w.out.push_str("<code class=\"math\">");
                escape_html(&t, &mut w.out);
                w.out.push_str("</code>");
            }
            Ev::DisplayMath(t) => {
                w.out.push_str("<div class=\"math math-display\">");
                escape_html(&t, &mut w.out);
                w.out.push_str("</div>");
            }
            Ev::Html(t) | Ev::InlineHtml(t) => sanitize_html(&t, &mut w.out),
            Ev::FootnoteReference(name) => {
                let n = w.footnote_number(&name);
                w.out.push_str("<sup class=\"footnote-reference\"><a href=\"#");
                w.out.push_str(&escaped(&name));
                w.out.push_str("\" id=\"fnref-");
                w.out.push_str(&escaped(&name));
                w.out.push_str("\">");
                w.out.push_str(&n.to_string());
                w.out.push_str("</a></sup>");
            }
            Ev::SoftBreak => {
                if let Some((_, _, ref mut buf)) = w.in_heading {
                    buf.push(' ');
                }
                w.out.push('\n');
            }
            Ev::HardBreak => w.out.push_str("<br />\n"),
            Ev::Rule => w.out.push_str("<hr />\n"),
            Ev::TaskListMarker(checked) => {
                if let Some(pos) = w.last_li_pos.take() {
                    // "<li>" → "<li class="task-item">"
                    w.out.insert_str(pos + 3, " class=\"task-item\"");
                }
                if checked {
                    w.out.push_str("<input type=\"checkbox\" disabled checked />");
                } else {
                    w.out.push_str("<input type=\"checkbox\" disabled />");
                }
            }
        }
    }

    RenderOutput {
        html: w.out,
        outline: w.outline,
        words: count_words(text),
    }
}

fn mtime_of(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Build a complete document JSON payload from in-memory markdown text.
pub fn build_doc(
    text: &str,
    path: Option<String>,
    name: String,
    base_dir: Option<&Path>,
    mtime: u64,
) -> Doc {
    let t0 = Instant::now();
    let rendered = render_markdown(text, base_dir);
    let bytes = text.len();
    let words = rendered.words;
    // PRD AC-R31: minutes = max(1, round(words / 400))
    let minutes = if words == 0 { 0 } else { ((words as f64 / 400.0).round() as usize).max(1) };
    let html = rendered.html;
    let ms = (t0.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
    Doc {
        path,
        name,
        html,
        outline: rendered.outline,
        stats: Stats { words, minutes, bytes },
        ms,
        mtime,
    }
}

/// Render markdown text into a full document payload.
pub fn render_doc(text: &str, base_dir: Option<&Path>, path_str: Option<String>, name: String, mtime: u64) -> Doc {
    build_doc(text, path_str, name, base_dir, mtime)
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[allow(dead_code)]
pub fn file_mtime(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| mtime_of(&m)).unwrap_or_else(|_| now_unix())
}

#[allow(dead_code)]
pub fn modified_from_meta(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}
