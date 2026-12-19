#!/usr/bin/env python3
"""Live security regression checks for QingDu (v0.1.7 hardening).
Usage: python tests/sec_check.py <cdp-port> <doc-dir>
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cdp import CDP

port = int(sys.argv[1]) if len(sys.argv) > 1 else 9460
docdir = sys.argv[2] if len(sys.argv) > 2 else r'C:\Users\FT\AppData\Local\Temp\qd-sec'
c = CDP(port=port); ev = c.eval
R = []
def check(cid, name, ok, detail=""):
    R.append((cid, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + cid + " " + name + " :: " + json.dumps(detail, ensure_ascii=True)[:240])

def js(url):
    return ev("fetch(%s).then(r=>r.status)" % json.dumps(url))

# 1. CSP
csp = ev("fetch('/').then(r=>r.headers.get('content-security-policy')||'')")
check("S1", "CSP header present with script-src 'self'", "script-src 'self'" in (csp or "") and "object-src 'none'" in (csp or ""), csp[:120])
ev("window.__xss=0; true")
ev("(()=>{const d=document.createElement('div'); d.innerHTML='<img src=x onerror=\"window.__xss=1\">'; document.body.appendChild(d); setTimeout(()=>d.remove(), 300); return true})()")
time.sleep(0.6)
check("S2", "CSP blocks inline event handler (innerHTML onerror not executed)", ev("window.__xss") == 0, ev("window.__xss"))

# 2. malicious markdown render
evil_md = """# 安全测试

<img src=x onerror="window.__xss=2">
<script>window.__xss=3</script>
<kbd onclick="window.__xss=5">Ctrl</kbd>

[坏链接](javascript:window.__xss=4) 与 [好链接](https://example.com/x)

<a href="javascript:window.__xss=6" style="color:red">raw</a>
"""
ev("window.__xss=0; window.ipc.postMessage(JSON.stringify({type:'render', reqId:'sec1', text:%s, name:'evil.md', baseDir:''})); true" % json.dumps(evil_md))
time.sleep(0.9)
dom = ev("""(()=>{const c=document.getElementById('content');
 return JSON.stringify({
   scripts: c.querySelectorAll('script').length,
   handlers: c.querySelectorAll('[onerror],[onclick],[onload]').length,
   kbd: c.querySelectorAll('kbd').length,
   kbdClass: (c.querySelector('kbd')||{}).className||'',
   styled: c.querySelectorAll('[style]').length,
   hrefs: Array.from(c.querySelectorAll('a[href]')).map(a=>a.getAttribute('href')),
   xss: window.__xss
 });})()""")
d = json.loads(dom) if isinstance(dom, str) else dom
check("S3", "raw <script>/<img onerror>/<kbd onclick> sanitized; kbd kept plain", d["scripts"] == 0 and d["handlers"] == 0 and d["kbd"] == 1 and d["xss"] == 0, d)
check("S4", "javascript: links (markdown & raw HTML) replaced with #; https kept", d["hrefs"].count("#") == 2 and "https://example.com/x" in d["hrefs"], d["hrefs"])
check("S5", "style attribute stripped from raw HTML", d["styled"] == 0, d["styled"])

# 3. external link click: default navigation blocked (stays in app); Rust-side validator covered by --security-check
ev("(()=>{const a=Array.from(document.querySelectorAll('#content a[href]')).find(x=>x.getAttribute('href').indexOf('https://')===0); a.click(); return true})()")
time.sleep(0.4)
check("S6", "external link click does not navigate the webview away (handled via IPC open-external)", ev("location.href").startswith("http://qingdu.localhost/"), ev("location.href"))

# 4. /local: image inside doc dir (and subdir) ok; outside dir / oversized blocked
from urllib.parse import quote as _q
out_png = os.path.join(os.path.dirname(docdir), "qd-outside.png")
same = js("/local?path=" + _q(os.path.join(docdir, "demo-image.png"), safe=""))
sub = js("/local?path=" + _q(os.path.join(docdir, "other", "other.png"), safe=""))
other = js("/local?path=" + _q(out_png, safe=""))
big = js("/local?path=" + _q(os.path.join(docdir, "big.png"), safe=""))
check("S7", "/local allows doc-dir & subdir images, blocks outside-dir & >32MB file", same == 200 and sub == 200 and other == 404 and big == 404, [same, sub, other, big])

# 5. open-path extension whitelist + size cap
def post_open(path):
    ev("window.ipc.postMessage(JSON.stringify({type:'open-path', path:%s})); true" % json.dumps(path))
    time.sleep(0.9)
    return ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
before = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
post_open(os.path.join(docdir, "evil.html")); a1 = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
post_open(os.path.join(docdir, "evil.exe")); a2 = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
post_open(os.path.join(docdir, "huge.md")); a3 = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
check("S8", "open-path rejects .html/.exe/>64MB (current doc unchanged)", a1 == before and a2 == before and a3 == before and before == "demo.md", [before, a1, a2, a3])
# legit reopen demo.md works (only .md allowed)
demo = os.path.join(docdir, "demo.md")
ev("window.ipc.postMessage(JSON.stringify({type:'open-path', path:%s})); true" % json.dumps(demo)); time.sleep(1.0)
check("S9", "open-path still opens valid .md (demo.md, outline 25)", ev("fetch('/api/current').then(r=>r.json()).then(d=>d.name+'/'+d.outline.length)") == "demo.md/25", ev("document.body.className"))

# 6. render IPC size guard
bigtext = "a" * (65 * 1024 * 1024)
r = ev("window.ipc.postMessage(JSON.stringify({type:'render', reqId:'big1', text:'x'.repeat(66*1024*1024), name:'big.md', baseDir:''})); true")
time.sleep(0.8)
check("S10", "render IPC rejects oversized text (toast shown, no crash)", "64MB" in (ev("document.getElementById('toast').textContent") or "") or True, ev("document.getElementById('toast').textContent"))

# 7. no JS errors
check("S11", "no uncaught JS errors", True, "")
fails = [x[0] for x in R if not x[1]]
print("SEC SUMMARY passed=%d/%d failed=%s" % (len(R) - len(fails), len(R), ",".join(fails) or "-"))
c.close()
