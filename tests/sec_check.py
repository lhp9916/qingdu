#!/usr/bin/env python3
"""Live security regression checks for QingDu (v0.1.8 hardening).

Usage:
  python tests/sec_check.py --prepare <docdir>          # \u751F\u6210/\u8865\u9F50\u5B89\u5168\u6D4B\u8BD5\u5939\u5177\uFF08demo.md\u3001\u5B50\u76EE\u5F55\u56FE\u7247\u3001\u76EE\u5F55\u5916\u56FE\u7247\u3001\u8D85\u9650\u6587\u4EF6\u7B49\uFF09
  python tests/sec_check.py <cdp-port> <docdir> [qingu-exe]   # \u5BF9\u8FD0\u884C\u4E2D\u7684\u5B9E\u4F8B\u8DD1\u68C0\u67E5

\u68C0\u67E5\u9879\uFF1A
  S1  HTML \u5165\u53E3\u9875 CSP + Referrer-Policy
  S2  CSP \u963B\u6B62 innerHTML \u6CE8\u5165\u7684\u5185\u8054\u4E8B\u4EF6\u5904\u7406\u5668
  S3  \u6076\u610F Markdown \u6E32\u67D3\u540E\uFF1A\u65E0 script / on* \u5C5E\u6027 / style \u5C5E\u6027\uFF1Bkbd \u4FDD\u7559
  S4  javascript: \u94FE\u63A5\uFF08Markdown/\u539F\u59CB HTML\uFF09\u53D8 #\uFF0Chttps \u4FDD\u7559
  S5  \u539F\u59CB HTML \u7684 id/class \u88AB\u5265\u79BB\uFF0C\u65E0\u6CD5\u4F2A\u9020 #update-pill / #toast / .update-btn-primary\uFF08DOM clobbering\uFF09
  S6  \u975E http(s) \u94FE\u63A5\u70B9\u51FB\u88AB\u62E6\u622A\uFF0C\u4E0D\u79BB\u5F00\u5E94\u7528
  S7  /local \u4EC5\u5141\u8BB8\u6587\u6863\u76EE\u5F55\uFF08\u542B\u5B50\u76EE\u5F55\uFF09\u56FE\u7247\uFF0C\u76EE\u5F55\u5916\u4E0E >32MB 404
  S8  /local\u3001/api/* \u54CD\u5E94\u5E26 sandbox CSP + no-referrer
  S9  open-path \u62D2\u7EDD .html/.exe/>64MB\uFF0C\u5408\u6CD5 .md \u6B63\u5E38
  S10 render IPC \u62D2\u7EDD >64MB \u6587\u672C\u5E76\u63D0\u793A
  S11 WebView2 data dir under LOCALAPPDATA/QingDu/WebView2, not next to exe
  S12 --security-check \u6821\u9A8C\u5668/\u51C0\u5316\u5668\u65AD\u8A00\uFF08project_url / external_url / safe_href / app_url / sanitize\uFF09
  S13 \u6D4B\u8BD5\u671F\u95F4\u65E0\u672A\u6355\u83B7 JS \u9519\u8BEF
"""
import json, os, shutil, sys, time, subprocess, urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)

def prepare(docdir):
    os.makedirs(docdir, exist_ok=True)
    samples = os.path.join(REPO, "samples")
    for n in ("demo.md", "demo-image.png"):
        dst = os.path.join(docdir, n)
        if not os.path.exists(dst):
            shutil.copy2(os.path.join(samples, n), dst)
    other = os.path.join(docdir, "other")
    os.makedirs(other, exist_ok=True)
    if not os.path.exists(os.path.join(other, "other.png")):
        shutil.copy2(os.path.join(docdir, "demo-image.png"), os.path.join(other, "other.png"))
    outside = os.path.join(os.path.dirname(os.path.normpath(docdir)), "qd-outside.png")
    if not os.path.exists(outside):
        shutil.copy2(os.path.join(docdir, "demo-image.png"), outside)
    big = os.path.join(docdir, "big.png")
    if not os.path.exists(big) or os.path.getsize(big) < 33 * 1024 * 1024:
        shutil.copy2(os.path.join(docdir, "demo-image.png"), big)
        with open(big, "ab") as f:
            f.write(b"\0" * (33 * 1024 * 1024))
    huge = os.path.join(docdir, "huge.md")
    if not os.path.exists(huge):
        with open(huge, "wb") as f:
            f.write(b"# huge\n")
            f.truncate(65 * 1024 * 1024)
    for n, data in (("evil.html", "<h1>evil</h1>"), ("evil.exe", "MZ fake")):
        p = os.path.join(docdir, n)
        if not os.path.exists(p):
            open(p, "w", encoding="utf-8").write(data)
    print("fixtures ready in", docdir)

if len(sys.argv) >= 3 and sys.argv[1] == "--prepare":
    prepare(sys.argv[2])
    sys.exit(0)

from cdp import CDP

port = int(sys.argv[1]) if len(sys.argv) > 1 else 9463
docdir = os.path.normpath(sys.argv[2]) if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "target", "sec-fixtures")
binpath = sys.argv[3] if len(sys.argv) > 3 else os.path.join(REPO, "target", "release", "qingdu.exe")
c = CDP(port=port); ev = c.eval
R = []
def check(cid, name, ok, detail=""):
    R.append((cid, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + cid + " " + name + " :: " + json.dumps(detail, ensure_ascii=True)[:280])

def q(s):
    return json.dumps(s)

def status(url):
    return ev("fetch(%s).then(r=>r.status)" % json.dumps(url))

# error collector
ev("window.__qerrs=[]; window.addEventListener('error',function(e){window.__qerrs.push(String(e.message));}); window.addEventListener('unhandledrejection',function(e){window.__qerrs.push(String(e.reason));}); true")

# S1: HTML entry CSP + Referrer-Policy
h = ev("fetch('/').then(r=>JSON.stringify({csp:r.headers.get('content-security-policy')||'', ref:r.headers.get('referrer-policy')||''}))")
h = json.loads(h) if isinstance(h, str) else (h or {})
check("S1", "HTML entry has script-src 'self' CSP + Referrer-Policy no-referrer", "script-src 'self'" in h.get("csp", "") and "object-src 'none'" in h.get("csp", "") and h.get("ref") == "no-referrer", h)

# S2: CSP blocks innerHTML inline handler
ev("window.__xss=0; true")
ev("(()=>{const d=document.createElement('div'); d.innerHTML='<img src=x onerror=\"window.__xss=1\">'; document.body.appendChild(d); setTimeout(()=>d.remove(), 300); return true})()")
time.sleep(0.6)
check("S2", "CSP blocks inline event handler injected via innerHTML", ev("window.__xss") == 0, ev("window.__xss"))

# S3/S4/S5: malicious markdown render
evil_md = """# \u5B89\u5168\u6D4B\u8BD5

<img src=x onerror="window.__xss=2">
<script>window.__xss=3</script>
<svg onload="window.__xss=4"></svg>
<kbd onclick="window.__xss=5">Ctrl</kbd>

[\u574F\u94FE\u63A5](javascript:window.__xss=6) \u4E0E [\u597D\u94FE\u63A5](https://example.com/x)

<a href="javascript:window.__xss=7" style="color:red">raw-js</a>
<a href="  javascript:window.__xss=8">raw-js2</a>
<a href="javascript&#58;window.__xss=9">raw-js3</a>

<div id="update-pill" class="update-pill"><span id="update-pill-text" class="update-pill-text">v9.9.9 \u5DF2\u4E0B\u8F7D\u597D</span><a id="update-restart" class="update-btn-primary" href="https://example.com">\u91CD\u542F\u66F4\u65B0</a></div>
<div id="toast" class="toast show">spoof toast</div>
<kbd class="k" id="hijack">K</kbd>
<math><mtext><img src=x onerror=window.__xss=10></mtext></math>
<iframe srcdoc="x"></iframe><form action="x"><input></form>
"""
ev("window.__xss=0; window.ipc.postMessage(JSON.stringify({type:'render', reqId:'sec3', text:%s, name:'evil.md', baseDir:''})); true" % q(evil_md))
time.sleep(1.0)
d = ev(r"""(()=>{const c=document.getElementById('content'); const p=document.getElementById('update-pill'); const t=document.getElementById('toast');
 const badAttrs=Array.from(c.querySelectorAll('*')).filter(e=>Array.from(e.attributes).some(a=>a.name.startsWith('on')||a.name==='style')).length;
 return JSON.stringify({
   xss: window.__xss,
   scripts: c.querySelectorAll('script').length,
   badAttrs: badAttrs,
   iframes: c.querySelectorAll('iframe,form,input,math,mtext,object,embed').length,
   kbd: c.querySelectorAll('kbd').length,
   hrefs: Array.from(c.querySelectorAll('a[href]')).map(a=>a.getAttribute('href')),
   idsInContent: Array.from(c.querySelectorAll('[id]')).filter(e=>!(e.id.slice(0,2)==='h-' && Array.from(e.id.slice(2)).every(ch=>ch>='0' && ch<='9'))).length,
   clsInContent: c.querySelectorAll('[class]').length,
   pillTotal: document.querySelectorAll('#update-pill').length,
   toastTotal: document.querySelectorAll('#toast').length,
   pillInContent: !!(p && p.closest('#content')),
   toastInContent: !!(t && t.closest('#content'))
 });})()""")
d = json.loads(d) if isinstance(d, str) else (d or {})
check("S3", "no script / on* attrs / style / iframe / input after malicious render; kbd kept; no XSS", d.get("scripts") == 0 and d.get("badAttrs") == 0 and d.get("iframes") == 0 and d.get("kbd") == 2 and d.get("xss", 1) == 0, d)
hv = d.get("hrefs") or []
ok4 = hv[:4] == ["#", "https://example.com/x", "#", "#"] and not any(h.lower().startswith("javascript:") for h in hv) and "javascript&#58;window.__xss=9" in hv and "https://example.com" in hv
check("S4", "javascript: links neutralised (plain -> #, entity-encoded stays inert text not a scheme); https kept", ok4, hv)
check("S5", "raw HTML id/class stripped \u2014 no DOM clobber of #update-pill/#toast/.update-btn-primary", d.get("idsInContent") == 0 and d.get("clsInContent") == 0 and d.get("pillTotal") == 1 and d.get("toastTotal") == 1 and d.get("pillInContent") is False and d.get("toastInContent") is False, {k: d.get(k) for k in ("idsInContent","clsInContent","pillTotal","toastTotal","pillInContent","toastInContent")})

# S6: non-http link click prevented (stays in app)
ev("(()=>{const a=Array.from(document.querySelectorAll('#content a[href]')).find(x=>x.getAttribute('href')==='#'); a.click(); return true})()")
time.sleep(0.4)
check("S6", "in-page blocked link click does not navigate the webview away", ev("location.href").startswith("http://qingdu.localhost/"), ev("location.href"))

# S7/S8: /local scope + headers
q_ = urllib.parse.quote
same = status("/local?path=" + q_(os.path.join(docdir, "demo-image.png"), safe=""))
sub = status("/local?path=" + q_(os.path.join(docdir, "other", "other.png"), safe=""))
outside = status("/local?path=" + q_(os.path.join(os.path.dirname(docdir), "qd-outside.png"), safe=""))
big = status("/local?path=" + q_(os.path.join(docdir, "big.png"), safe=""))
check("S7", "/local: doc-dir & subdir images 200; outside-dir & >32MB 404", [same, sub, outside, big] == [200, 200, 404, 404], [same, sub, outside, big])
hd = ev("fetch('/local?path=%s').then(r=>JSON.stringify({csp:r.headers.get('content-security-policy')||'',ref:r.headers.get('referrer-policy')||''}))" % q_(os.path.join(docdir, "demo-image.png"), safe=""))
hd = json.loads(hd) if isinstance(hd, str) else (hd or {})
api_hd = ev("fetch('/api/current').then(r=>JSON.stringify({csp:r.headers.get('content-security-policy')||'',ref:r.headers.get('referrer-policy')||''}))")
api_hd = json.loads(api_hd) if isinstance(api_hd, str) else (api_hd or {})
ok_hdr = lambda x: "default-src 'none'" in x.get("csp", "") and "sandbox" in x.get("csp", "") and x.get("ref") == "no-referrer"
check("S8", "/local & /api responses carry sandbox CSP + Referrer-Policy no-referrer", ok_hdr(hd) and ok_hdr(api_hd), {"local": hd, "api": api_hd})

# S9: open-path whitelist / size
def cur_name():
    v = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
    return v if isinstance(v, str) else str(v)
def post_open(path):
    ev("window.ipc.postMessage(JSON.stringify({type:'open-path', path:%s})); true" % json.dumps(path))
    time.sleep(0.9)
before = cur_name()
post_open(os.path.join(docdir, "evil.html")); a1 = cur_name()
post_open(os.path.join(docdir, "evil.exe")); a2 = cur_name()
post_open(os.path.join(docdir, "huge.md")); a3 = cur_name()
check("S9", "open-path rejects .html/.exe/>64MB (current doc unchanged)", a1 == before and a2 == before and a3 == before and before == "demo.md", [before, a1, a2, a3])
post_open(os.path.join(docdir, "demo.md")); time.sleep(0.3)
check("S9b", "open-path opens valid .md (demo.md, outline 25)", cur_name() == "demo.md" and ev("document.querySelectorAll('#outline-list .outline-item').length") == 25, cur_name())

# S10: render oversized text
ev("window.ipc.postMessage(JSON.stringify({type:'render', reqId:'big1', text:'x'.repeat(66*1024*1024), name:'big.md', baseDir:''})); true")
time.sleep(0.9)
check("S10", "render IPC rejects >64MB text with toast", "64MB" in (ev("document.getElementById('toast').textContent") or ""), ev("document.getElementById('toast').textContent"))

# S11: WebView2 data dir
lad = os.environ.get("LOCALAPPDATA", "")
wv_dir = os.path.join(lad, "QingDu", "WebView2") if lad else ""
adj = os.path.join(docdir, "qingdu.exe.WebView2")
check("S11", "WebView2 data dir under %LOCALAPPDATA%\\QingDu\\WebView2; not next to exe", bool(wv_dir) and os.path.isdir(wv_dir) and not os.path.exists(adj), {"wv_dir_exists": bool(wv_dir) and os.path.isdir(wv_dir), "adjacent_exists": os.path.exists(adj)})

# S12: --security-check CLI
try:
    out = subprocess.run([binpath, "--security-check"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30).stdout or ""
except Exception as e:
    out = "ERR " + str(e)
lines = {}
for ln in out.splitlines():
    parts = ln.split("\t")
    if len(parts) >= 3:
        lines.setdefault(parts[0], []).append((parts[1], parts[2]))
def has2(key, flag, substr):
    return any(a == flag and substr in b for a, b in lines.get(key, []))
san = next((ln.split("\t", 1)[1] for ln in out.splitlines() if ln.startswith("sanitize\t")), "")
ok12 = (
    has2("project_url", "false", "&calc") and has2("project_url", "false", "@") and has2("project_url", "true", "releases/tag/v0.1.7")
    and has2("external_url", "false", "javascript:") and has2("external_url", "false", "file:") and has2("external_url", "true", "https://example.com")
    and has2("safe_href", "#", "javascript:") and has2("safe_href", "https://example.com/x", "https://example.com/x")
    and has2("app_url", "true", "http://qingdu.localhost/") and has2("app_url", "true", "/index.html")
    and has2("app_url", "false", "/local?path=x.svg") and has2("app_url", "false", "qingdu.localhost.evil.example")
    and has2("app_url", "false", "@evil.example") and has2("app_url", "false", "/api/current")
    and san.startswith("&lt;img") and "<kbd>Ctrl</kbd>" in san and " id=" not in san and " class=" not in san and "onclick" not in san and "style=" not in san and "<script>" not in san
)
check("S12", "--security-check: URL validators, safe_href, app_url whitelist, sanitizer (no id/class/on*/style)", ok12, {"lines": {k: len(v) for k, v in lines.items()}, "san": san[:160]})

# S13: JS errors
errs = ev("window.__qerrs || []")
check("S13", "no uncaught JS errors during checks", isinstance(errs, list) and len(errs) == 0, errs if isinstance(errs, list) else str(errs)[:120])

fails = [x[0] for x in R if not x[1]]
print("SEC SUMMARY passed=%d/%d failed=%s" % (len(R) - len(fails), len(R), ",".join(fails) or "-"))
c.close()
sys.exit(1 if fails else 0)
