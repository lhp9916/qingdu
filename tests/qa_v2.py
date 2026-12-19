#!/usr/bin/env python3
"""v0.2.0 live checks: in-document find (F-11) + reading position memory (F-12).

Usage: python tests/qa_v2.py [exe] [port]
Runs the real app with samples/demo.md + samples/big.md in a temp dir, drives it via CDP,
and exits non-zero on failure. Kills its own processes and cleans up the temp dir.
"""
import json, os, re, shutil, subprocess, sys, tempfile, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from cdp import CDP

EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(REPO, "target", "release", "qingdu.exe")
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 9490
R = []

def check(cid, name, ok, detail=""):
    R.append((cid, bool(ok)))
    print(("PASS " if ok else "FAIL ") + cid + " " + name + " :: " + json.dumps(detail, ensure_ascii=True, default=str)[:240])

def launch(work):
    env = dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=%d --remote-allow-origins=*" % PORT)
    p = subprocess.Popen([os.path.join(work, "qingdu.exe"), "demo.md"], cwd=work, env=env,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(200):
        try:
            c = CDP(port=PORT, timeout=3)
            break
        except Exception:
            time.sleep(0.05)
    for _ in range(300):
        try:
            if c.eval("document.querySelectorAll('#outline-list .outline-item').length") == 25:
                return p, c
        except Exception:
            pass
        time.sleep(0.05)
    raise RuntimeError("app did not become ready")

def stop(p):
    try:
        p.kill()
    except Exception:
        pass
    try:
        subprocess.run(["taskkill", "/IM", "qingdu.exe", "/F"], capture_output=True)
    except Exception:
        pass
    time.sleep(0.8)

def set_query(ev, q, wait=0.45):
    ev("(()=>{var i=document.getElementById('find-input'); i.value=%s; i.dispatchEvent(new Event('input',{bubbles:true})); return true})()" % json.dumps(q))
    time.sleep(wait)

def state_js(ev):
    return json.loads(ev(r"""(()=>{var c=document.getElementById('content');
      return JSON.stringify({
        barHidden: document.getElementById('find-bar').hidden,
        finding: document.body.classList.contains('finding'),
        focus: document.activeElement ? document.activeElement.id : '',
        count: document.getElementById('find-count').textContent,
        marks: (window.CSS && CSS.highlights && CSS.highlights.get('qd-hit')) ? CSS.highlights.get('qd-hit').size : c.querySelectorAll('mark.qd-hit').length,
        cur: (window.CSS && CSS.highlights && CSS.highlights.get('qd-hit-current')) ? CSS.highlights.get('qd-hit-current').size : c.querySelectorAll('mark.qd-hit-current').length,
        prevDis: document.getElementById('find-prev').disabled,
        nextDis: document.getElementById('find-next').disabled
      });})()"""))

def main():
    work = tempfile.mkdtemp(prefix="qd-v2-")
    shutil.copy2(EXE, os.path.join(work, "qingdu.exe"))
    for n in ("demo.md", "demo-image.png", "big.md"):
        shutil.copy2(os.path.join(REPO, "samples", n), os.path.join(work, n))
    try:
        p, c = launch(work)
        ev = c.eval

        # ---- F-11: open via real Ctrl+F key ----
        text0 = ev("document.getElementById('content').textContent")
        html0 = ev("document.getElementById('content').innerHTML")
        c.key("f", "KeyF", 2)
        time.sleep(0.25)
        s = state_js(ev)
        check("F-01", "Ctrl+F opens find bar, focuses input, hides toolbar", (not s["barHidden"]) and s["finding"] and s["focus"] == "find-input", s)

        # ---- search correctness on demo.md ----
        set_query(ev, "markdown")
        s = state_js(ev)
        exp = ev(r"""(()=>{var c=document.getElementById('content'); var w=document.createTreeWalker(c,NodeFilter.SHOW_TEXT,{acceptNode:function(n){var p=n.parentNode; return (p&&p.closest&&p.closest('.code-bar,script,style,.doc-empty'))?NodeFilter.FILTER_REJECT:NodeFilter.FILTER_ACCEPT;}}); var t='',n; while((n=w.nextNode())) t+=n.nodeValue; return t.toLowerCase().split('markdown').length-1;})()""")
        check("F-02", "case-insensitive hit count matches text scan; marks/current/counter consistent",
              s["marks"] == exp and s["count"] == ("1/%d" % exp) and s["cur"] == 1 and exp > 0, {"exp": exp, "state": s})

        # ---- next / prev + wrap ----
        ev("document.getElementById('find-next').click()")
        time.sleep(0.15)
        s2 = state_js(ev)
        ok_next = s2["count"] == ("2/%d" % exp) and s2["cur"] == 1
        ev("document.getElementById('find-prev').click()"); ev("document.getElementById('find-prev').click()")
        time.sleep(0.15)
        s3 = state_js(ev)
        ok_wrap = s3["count"] == ("%d/%d" % (exp, exp)) and s3["cur"] == 1
        check("F-03", "next/prev buttons step and wrap around", ok_next and ok_wrap, {"next": s2["count"], "wrap": s3["count"]})

        # ---- Enter / Shift+Enter / F3 in input ----
        ev("document.getElementById('find-input').focus()")
        c.key("Enter", "Enter", 0); time.sleep(0.15)
        s4 = state_js(ev)
        c.key("Enter", "Enter", 8); time.sleep(0.15)  # shift+enter -> back to 1 (wrap from exp)
        s5 = state_js(ev)
        ok_enter = (s4["count"] == ("1/%d" % exp) if exp == 1 else s4["count"] != s3["count"]) and s5["count"] == ("%d/%d" % (exp, exp))
        check("F-04", "Enter / Shift+Enter step through matches", ok_enter, {"afterEnter": s4["count"], "afterShiftEnter": s5["count"]})

        # ---- no match ----
        set_query(ev, "zzz_\u4E0D\u5B58\u5728\u7684\u8BCD_zzz")
        s = state_js(ev)
        check("F-05", "no-match shows \u65E0\u5339\u914D and disables prev/next", s["count"] == "\u65E0\u5339\u914D" and s["marks"] == 0 and s["prevDis"] and s["nextDis"], s)

        # ---- Esc closes, clears marks, restores DOM text exactly ----
        set_query(ev, "the")
        s_before = state_js(ev)
        c.key("Escape", "Escape", 0)
        time.sleep(0.2)
        s = state_js(ev)
        same_txt = ev("document.getElementById('content').textContent") == text0
        html_after = ev("document.getElementById('content').innerHTML")
        # 远程占位图加载失败会异步加 img-broken class（与查找无关），比较前统一去掉该 class
        _norm = lambda x: re.sub(r"\s*img-broken", "", x).replace(' class=""', '')
        html_after_cmp = _norm(html_after)
        html0_cmp = _norm(html0)
        same_html = html_after_cmp == html0_cmp
        diff_at = -1
        if not same_html:
            for _i, (_a, _b) in enumerate(zip(html0_cmp, html_after_cmp)):
                if _a != _b:
                    diff_at = _i
                    break
        if not same_html:
            print("F06DIFF", json.dumps({"idx": diff_at, "old": html0_cmp[max(0, diff_at - 100):diff_at + 140], "new": html_after_cmp[max(0, diff_at - 100):diff_at + 140]}, ensure_ascii=True))
        check("F-06", "Esc hides bar, clears marks, DOM text/innerHTML restored byte-identical",
              s_before["marks"] > 0 and s["barHidden"] and (not s["finding"]) and s["marks"] == 0 and same_txt and same_html,
              {"had": s_before["marks"], "after": s["marks"], "txt": same_txt, "html": same_html,
               "diff": (diff_at, html0_cmp[max(0, diff_at - 60):diff_at + 90], html_after_cmp[max(0, diff_at - 60):diff_at + 90]) if diff_at >= 0 else None})

        # ---- reopen keeps query & works; close button ----
        c.key("f", "KeyF", 2); time.sleep(0.25)
        s = state_js(ev)
        ev("document.getElementById('find-close').click()"); time.sleep(0.15)
        s_close = state_js(ev)
        check("F-07", "reopen with Ctrl+F restores last query; close button clears", s["marks"] > 0 and s_close["barHidden"] and s_close["marks"] == 0, {"reopenMarks": s["marks"], "close": s_close})

        # ---- open big.md via IPC: find resets on doc switch, then measure search on 1MB ----
        c.key("f", "KeyF", 2); time.sleep(0.2)
        ev("window.ipc.postMessage(JSON.stringify({type:'open-path', path:%s})); true" % json.dumps(os.path.join(work, "big.md")))
        time.sleep(1.2)
        s = state_js(ev)
        cur_name = ev("fetch('/api/current').then(r=>r.json()).then(d=>d&&d.name)")
        switch_ok = s["barHidden"] and s["marks"] == 0 and cur_name == "big.md" and ev("document.querySelectorAll('#outline-list .outline-item').length") == 382
        check("F-08", "switching document closes find & clears marks (big.md 382 headings loaded)", switch_ok, {"state": s, "name": cur_name})

        c.key("f", "KeyF", 2); time.sleep(0.25)
        ev("(()=>{var i=document.getElementById('find-input'); window.__ft0=performance.now(); i.value='。'; i.dispatchEvent(new Event('input',{bubbles:true})); return true})()")
        t_hit = None
        for _ in range(60):
            time.sleep(0.03)
            r = json.loads(ev("JSON.stringify({c:document.getElementById('find-count').textContent, m:(window.CSS&&CSS.highlights&&CSS.highlights.get('qd-hit'))?CSS.highlights.get('qd-hit').size:document.querySelectorAll('#content mark.qd-hit').length, t:performance.now()-window.__ft0, perf: window.__qdFindPerf||null})"))
            if r["c"] and r["m"] > 0:
                t_hit = r; break
        total_ms = t_hit["t"] if t_hit else 9999
        search_ms = max(0.0, total_ms - 120)
        check("F-09", "big.md (1MB) find: debounce+highlight within budget (<=220ms total, search<=100ms est); capped at 5000+",
              t_hit is not None and total_ms <= 220 and search_ms <= 100 and t_hit["m"] <= 5000,
              {"total_ms": round(total_ms, 1), "search_ms_est": round(search_ms, 1), "hit": t_hit})
        c.key("Escape", "Escape", 0); time.sleep(0.15)

        # ---- back to demo for position memory ----
        ev("window.ipc.postMessage(JSON.stringify({type:'open-path', path:%s})); true" % json.dumps(os.path.join(work, "demo.md")))
        time.sleep(1.0)
        max0 = ev("Math.max(0, document.documentElement.scrollHeight - window.innerHeight)")
        target = int(round(max0 * 0.5))
        ev("window.scrollTo(0, %d); true" % target)
        time.sleep(0.6)
        pos_raw = ev("localStorage.getItem('qingdu.pos')")
        pct_saved = 0.0
        try:
            pm = json.loads(pos_raw or "{}")
            rec = pm.get(os.path.join(work, "demo.md").replace("\\", "/").lower()) or next(iter(pm.values()), None)
            pct_saved = rec["pct"] if rec else 0.0
        except Exception:
            pass
        check("F-10", "scrolling saves qingdu.pos pct ~50 with mtime", 45 <= pct_saved <= 55, {"saved": pos_raw})
        # toast should NOT have appeared while staying in same doc
        stop(p)

        # ---- relaunch: restore position + toast + spy consistency ----
        p, c = launch(work); ev = c.eval
        time.sleep(0.9)
        r = json.loads(ev("JSON.stringify({pct: Math.round((window.scrollY||0) / Math.max(1, document.documentElement.scrollHeight - window.innerHeight) * 1000) / 10, toast: document.getElementById('toast').textContent, toastShown: document.getElementById('toast').classList.contains('show'), active: (document.querySelector('#outline-list .outline-item.active')||{}).dataset ? document.querySelector('#outline-list .outline-item.active').dataset.id : ''})"))
        y_restored = ev("window.scrollY")
        ev("window.scrollTo(0, Math.max(0, %d - 300)); true" % int(y_restored)); time.sleep(0.35)
        ev("window.scrollTo(0, %d); true" % int(y_restored)); time.sleep(0.45)
        active2 = ev("(document.querySelector('#outline-list .outline-item.active')||{}).dataset ? document.querySelector('#outline-list .outline-item.active').dataset.id : ''")
        check("F-11", "reopen restores ~50% position, shows toast, scroll-spy matches manual scroll",
              45 <= r["pct"] <= 55 and "\u5DF2\u56DE\u5230\u4E0A\u6B21\u4F4D\u7F6E" in r["toast"] and r["toastShown"] and r["active"] and r["active"] == active2,
              {"pct": r["pct"], "toast": r["toast"], "active": r["active"], "active2": active2})
        stop(p)

        # ---- mtime change -> no restore, scroll back to top ----
        with open(os.path.join(work, "demo.md"), "a", encoding="utf-8") as f:
            f.write("\n\nmtime changed\n")
        time.sleep(0.2)
        p, c = launch(work); ev = c.eval
        time.sleep(0.9)
        r = json.loads(ev("JSON.stringify({y: window.scrollY, toast: document.getElementById('toast').textContent, shown: document.getElementById('toast').classList.contains('show')})"))
        check("F-12", "changed mtime -> no position restore, scroll stays at top, no restore toast",
              r["y"] == 0 and "\u5DF2\u56DE\u5230\u4E0A\u6B21\u4F4D\u7F6E" not in r["toast"], r)
        stop(p)
    finally:
        try:
            subprocess.run(["taskkill", "/IM", "qingdu.exe", "/F"], capture_output=True)
        except Exception:
            pass
        time.sleep(0.6)
        shutil.rmtree(work, ignore_errors=True)

    fails = [x[0] for x in R if not x[1]]
    print("V2 SUMMARY passed=%d/%d failed=%s" % (len(R) - len(fails), len(R), ",".join(fails) or "-"))
    sys.exit(1 if fails else 0)

if __name__ == "__main__":
    main()
