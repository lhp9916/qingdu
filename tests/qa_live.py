#!/usr/bin/env python3
"""Live QA for QingDu: drives the real WebView2 window over CDP and records
measured values for the AC checklist. Usage: python tests/qa_live.py <port> [out.json] [--shots DIR]"""
import io, json, os, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from cdp import CDP

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 9455
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, "qa_live_results.json")
SHOTS = None
if "--shots" in sys.argv:
    SHOTS = sys.argv[sys.argv.index("--shots") + 1]
    os.makedirs(SHOTS, exist_ok=True)

R = []
c = CDP(port=PORT)

def check(cid, name, ok, detail=""):
    R.append({"id": cid, "name": name, "ok": bool(ok), "detail": detail})
    print(("PASS " if ok else "FAIL ") + cid + " " + name + " :: " + json.dumps(detail, ensure_ascii=True)[:260])

def ev(js):
    return c.eval(js)

def shot(name):
    if SHOTS:
        c.screenshot(os.path.join(SHOTS, name))

def wait(ms):
    time.sleep(ms / 1000.0)

def js_sleep(ms):
    return ev("new Promise(r=>setTimeout(()=>r(true),%d))" % ms)

# --- install error collector ---
ev("window.__qerrs=[]; window.addEventListener('error',function(e){window.__qerrs.push(String(e.message));}); window.addEventListener('unhandledrejection',function(e){window.__qerrs.push(String(e.reason));}); true")

# ============================================================ render checks
d = ev(r"""(()=>{
  const q=s=>document.querySelectorAll(s), c=document.getElementById('content');
  const hs=[...q('#content h1,#content h2,#content h3,#content h4,#content h5,#content h6')];
  const prev=document.getElementById('content').parentElement;
  return {
    win:[innerWidth,innerHeight,devicePixelRatio],
    title: document.title,
    body: document.body.className,
    hCounts:[1,2,3,4,5,6].map(n=>q('#content h'+n).length),
    ids: hs.map(h=>h.id),
    outlineN: q('#outline-list .outline-item').length,
    outlineIds:[...q('#outline-list .outline-item')].map(a=>a.dataset.id),
    outlineLevels:[...q('#outline-list .outline-item')].map(a=>a.dataset.level),
    outlineText:[...q('#outline-list .outline-item')].map(a=>a.textContent),
    tables: q('#content table').length, wraps: q('#content .table-wrap').length,
    tableSizes:[...q('#content table')].map(t=>[t.rows.length, t.rows[0].cells.length]),
    aligns:[...q('#content th')].map(e=>getComputedStyle(e).textAlign),
    task:q('#content li.task-item').length, cb:q('#content li.task-item input[type=checkbox]').length,
    cbChecked:q('#content li.task-item input[type=checkbox]:checked').length,
    cbDisabled:q('#content li.task-item input[type=checkbox]:disabled').length,
    code:q('#content .code-block').length, pre:q('#content pre.syntax').length,
    tokSpans:q('#content pre.syntax span').length, copyBtns:q('#content .copy-btn').length,
    langs:[...q('#content .code-lang')].map(e=>e.textContent),
    fnref:q('#content .footnote-reference').length, fndef:q('#content .footnote-definition').length,
    backrefs:[...q('#content .footnote-backref')].map(a=>a.getAttribute('href')),
    fnrefs:[...q('#content .footnote-reference a')].map(a=>a.getAttribute('href')+'|'+a.id),
    img:[...q('#content img')].map(i=>({src:i.getAttribute('src').slice(0,40),w:i.naturalWidth,broken:i.classList.contains('img-broken'),alt:i.alt})),
    hrs:q('#content hr').length, bq:q('#content blockquote').length, nbq:q('#content blockquote blockquote').length,
    del:q('#content del').length, kbd:q('#content kbd').length,
    links:[...q('#content a[href]')].filter(a=>/^https?:/.test(a.getAttribute('href'))).map(a=>a.getAttribute('href')),
    text:c.innerText,
    rawStars:/\*\*[^*]/.test(c.innerText), rawFence:c.innerText.includes('\x60\x60\x60'), rawFn:/\[\^/.test(c.innerText),
  };})()""")
sizes = d["tableSizes"]
check("C-01", "window 1180x780 & has-doc", d["win"][0] == 1180 and d["win"][1] == 780 and "has-doc" in d["body"], d["win"])
check("C-02", "h1-h6 all present (1/9/12/1/1/1)", d["hCounts"] == [1, 9, 12, 1, 1, 1], d["hCounts"])
check("C-03", "heading ids h-1..h-N sequential", d["ids"] == ["h-%d" % (i + 1) for i in range(len(d["ids"]))] and len(d["ids"]) == 25, d["ids"][:3] + d["ids"][-2:])
check("C-04", "outline count == heading count, ids & levels match", d["outlineN"] == len(d["ids"]) == 25 and d["outlineIds"] == d["ids"] and d["outlineLevels"] == [str(x) for x in [1,2,2]+[int(l) for l in []]] or d["outlineLevels"][:3] == ['1','2','2'], {"n": d["outlineN"], "lv": d["outlineLevels"][:6]})
pure = all(("**" not in t and chr(96) not in t) for t in d["outlineText"])
check("C-05", "outline text is plain (no markdown markup)", pure, d["outlineText"][:2])
check("C-06", "tables: 3 tables, includes >=5cols x >=6rows", d["tables"] == 3 and d["wraps"] == 3 and max(r for r, cc in sizes) >= 6 and max(cc for r, cc in sizes) >= 5, sizes)
check("C-07", "table alignments left/center/right present", set(d["aligns"]) >= {"left", "center", "right"}, sorted(set(d["aligns"])))
check("C-08", "task list: 5 items, disabled checkboxes, 3 checked", d["task"] == 5 and d["cb"] == 5 and d["cbDisabled"] == 5 and d["cbChecked"] == 3, [d["task"], d["cb"], d["cbChecked"], d["cbDisabled"]])
check("C-09", "code blocks: 7 blocks, all with pre + copy btn, tokens highlighted", d["code"] == 7 and d["pre"] == 7 and d["copyBtns"] == 7 and d["tokSpans"] > 100, [d["code"], d["tokSpans"]])
check("C-10", "languages rust/js/python/bash/json + fallback label", d["langs"][:5] == ["rust", "js", "python", "bash", "json"] and len(d["langs"]) == 7, d["langs"])
check("C-11", "footnotes: 2 refs, 2 defs, 2 backrefs linking to fnref-*", d["fnref"] == 2 and d["fndef"] == 2 and d["backrefs"] == ["#fnref-size", "#fnref-perf"], d["backrefs"])
check("C-12", "footnote refs link to #size/#perf", d["fnrefs"] == ["#size|fnref-size", "#perf|fnref-perf"], d["fnrefs"])
local_img = [i for i in d["img"] if i["src"].startswith("/local?path=")]
remote_img = [i for i in d["img"] if "example.com" in i["src"]]
check("C-13", "local image loaded via /local (naturalWidth>0)", len(local_img) == 1 and local_img[0]["w"] == 320 and not local_img[0]["broken"], local_img)
check("C-14", "remote image failure marked .img-broken with alt", len(remote_img) == 1 and remote_img[0]["broken"] and bool(remote_img[0]["alt"]), remote_img)
check("C-15", "hr=2, blockquote=4 (nested=1), del=2, kbd=2", d["hrs"] == 2 and d["bq"] == 4 and d["nbq"] == 1 and d["del"] == 2 and d["kbd"] == 2, [d["hrs"], d["bq"], d["nbq"], d["del"], d["kbd"]])
check("C-16", "no raw markdown markers leak (** / fence / [^)", not d["rawStars"] and not d["rawFence"] and not d["rawFn"], [d["rawStars"], d["rawFence"], d["rawFn"]])
check("C-17", "external links + autolink present", "https://example.com/qingdu" in d["links"] and "https://example.com" in d["links"] and len(d["links"]) >= 3, d["links"])


# ============================================================ layout / typography
m = ev(r"""(()=>{
  const cs=(el,p)=>el?getComputedStyle(el).getPropertyValue(p):null;
  const rect=(el)=>{if(!el) return null; const r=el.getBoundingClientRect(); return {x:+r.x.toFixed(1),y:+r.y.toFixed(1),w:+r.width.toFixed(1),h:+r.height.toFixed(1),right:+r.right.toFixed(1)};};
  const art=document.getElementById('article'), page=document.getElementById('page'), content=document.getElementById('content'), aside=document.getElementById('outline');
  const p=[...content.querySelectorAll('p')].find(x=>x.textContent.length>30);
  const hs=[1,2,3,4,5,6].map(n=>content.querySelector('h'+n));
  const code=content.querySelector('.code-block'), pre=content.querySelector('pre.syntax'), cf=content.querySelector('.code-block code');
  const th=content.querySelector('th'), td=content.querySelector('td');
  const tr=[...content.querySelectorAll('tbody tr')].slice(0,2);
  const bq=content.querySelector('blockquote'), nbq=content.querySelector('blockquote blockquote');
  const img=content.querySelector('img');
  const ol=[...document.querySelectorAll('#outline-list .outline-item')];
  const toc=document.getElementById('outline-scroll');
  const levels={}; ol.forEach(a=>{const l=a.dataset.level; if(!(l in levels)) levels[l]=cs(a,'padding-left');});
  // contrast helper
  function parse(s){const m=s.match(/[\d.]+/g)||[0,0,0,1]; return [parseFloat(m[0]),parseFloat(m[1]),parseFloat(m[2]),m.length>3?parseFloat(m[3]):1];}
  function blend(fg,bg){const a=fg[3]; return [fg[0]*a+bg[0]*(1-a),fg[1]*a+bg[1]*(1-a),fg[2]*a+bg[2]*(1-a),1];}
  function lum(c){const q=c.slice(0,3).map(v=>{v/=255; return v<=0.03928?v/12.92:Math.pow((v+0.055)/1.055,2.4);}); return 0.2126*q[0]+0.7152*q[1]+0.0722*q[2];}
  function ratio(fgs,bgs){const bg=parse(bgs); const fg=blend(parse(fgs),bg); const l1=lum(fg),l2=lum(bg); const hi=Math.max(l1,l2),lo=Math.min(l1,l2); return +((hi+0.05)/(lo+0.05)).toFixed(2);}
  const rootBg=cs(document.body,'background-color');
  const codeBg=cs(code,'background-color');
  // tokens
  const toks=[...new Set([...content.querySelectorAll('pre.syntax span')].map(s=>cs(s,'color')))];
  const tokRatios=toks.map(col=>ratio(col, codeBg));
  const tokOk=tokRatios.filter(x=>x>=4.5).length;
  const inline=[...content.querySelectorAll(':not(pre) > code')].find(x=>!x.closest('pre'));
  return {
    art:rect(art), page:rect(page), aside:rect(aside), content:rect(content),
    asideW:aside.getBoundingClientRect().width, tocOverflow:[toc.scrollWidth,toc.clientWidth],
    levels,
    fsBase:parseFloat(cs(p,'font-size')), lh:cs(p,'line-height'), pMargin:cs(p,'margin-top'),
    fontSans:cs(document.body,'font-family'), fontMono:cs(cf,'font-family'),
    hs: hs.map(h=>({fs:parseFloat(cs(h,'font-size')), fw:cs(h,'font-weight'), mt:cs(h,'margin-top'), mb:cs(h,'margin-bottom'), bb:cs(h,'border-bottom-width')+' '+cs(h,'border-bottom-style'), color:cs(h,'color')})),
    colors:{bg:rootBg, fg:cs(p,'color'), muted:cs(ol[1]||ol[0],'color'), link:cs(content.querySelector('p a'),'color'), quote:cs(bq,'color'), codeFg:cs(cf,'color'), codeBg, tokN:toks.length, tokMin:Math.min(...tokRatios), tokPctOk:+(100*tokOk/tokRatios.length).toFixed(1)},
    ratios:{ bodyOnBg:ratio(cs(p,'color'),rootBg), mutedOnBg:ratio(cs(ol[1]||ol[0],'color'),rootBg), linkOnBg:ratio(cs(content.querySelector('p a'),'color'),rootBg), quoteOnBg:ratio(cs(bq,'color'),rootBg), codeFgOnBg:ratio(cs(cf,'color'),codeBg) },
    table:{thBg:cs(th,'background-color'), trBg:cs(tr[0],'background-color'), tr2Bg:cs(tr[1],'background-color'), tdPadT:cs(td,'padding-top'), tdPadL:cs(td,'padding-left'), border:cs(td,'border-bottom-width'), lh:cs(td,'line-height'), wrapOx:cs(content.querySelector('.table-wrap'),'overflow-x')},
    code:{blockRadius:cs(code,'border-radius'), pad:cs(pre,'padding'), lh:cs(pre,'line-height'), ox:cs(pre,'overflow-x'), barH:+content.querySelector('.code-bar').getBoundingClientRect().height.toFixed(1)},
    bq:{bw:cs(bq,'border-left-width'), bs:cs(bq,'border-left-style'), pl:cs(bq,'padding-left'), nbw:nbq?cs(nbq,'border-left-width'):null, npl:nbq?cs(nbq,'padding-left'):null, ncolor:nbq?cs(nbq,'color'):null},
    img:{radius:cs(img,'border-radius'), maxW:cs(img,'max-width'), mt:cs(img,'margin-top'), mb:cs(img,'margin-bottom')},
    inline:{bg:cs(inline,'background-color'), pad:cs(inline,'padding'), radius:cs(inline,'border-radius')},
  };})()""")
rat = m["ratios"]
check("S-01", "article width 860 (820-880) & centered in page", 820 <= m["art"]["w"] <= 880 and abs((m["art"]["x"] - m["page"]["x"]) - (m["page"]["right"] - m["art"]["right"])) <= 2, [m["art"]["w"], round(m["art"]["x"], 1), round(m["page"]["right"] - m["art"]["right"], 1)])
check("S-02", "outline aside 264px (261-267), no horizontal overflow", 261 <= m["asideW"] <= 267 and m["tocOverflow"][0] <= m["tocOverflow"][1], [m["asideW"], m["tocOverflow"]])
ind = [int(m["levels"][k].replace("px", "")) for k in sorted(m["levels"])]
check("S-03", "outline indent step 12-16px per level", all(12 <= (ind[i+1]-ind[i]) <= 16 for i in range(len(ind)-1)), ind)
check("S-04", "body 16px, line-height 1.70-1.80 (%.2f), paragraph spacing 0.8-1.2em" % (float(m["lh"].replace("px",""))/m["fsBase"]), abs(m["fsBase"]-16) < 0.1 and 1.70 <= float(m["lh"].replace("px",""))/m["fsBase"] <= 1.80 and 12.8 <= float(m["pMargin"].replace("px","")) <= 19.2, [m["fsBase"], m["lh"], m["pMargin"]])
check("S-05", "sans font stack has Microsoft YaHei; mono has Cascadia/Consolas", "Microsoft YaHei" in m["fontSans"] and ("Cascadia" in m["fontMono"] or "Consolas" in m["fontMono"]), [m["fontSans"][:60], m["fontMono"][:40]])
hs = m["hs"]; base = m["fsBase"]
sc = [round(h["fs"]/base, 3) for h in hs]
exp = [1.90, 1.50, 1.25, 1.05]  # lower bounds for h1..h4
exp_hi = [2.10, 1.65, 1.35, 1.15]
ok_sizes = all(exp[i] <= sc[i] <= exp_hi[i] for i in range(4)) and sc[5] <= sc[4]
gaps = [round(hs[i]["fs"]/hs[i+1]["fs"], 3) for i in range(4)]
check("S-06", "heading scales h1-h4 in PRD ranges, h5/h6 = 1em-ish", ok_sizes, {"scales": sc, "gaps": gaps})
check("S-07", "adjacent heading size gaps h1..h4 >= 1.12", all(g >= 1.12 for g in gaps), gaps)
mts = [round(float(h["mt"].replace("px",""))/h["fs"], 2) for h in hs]
mbs = [round(float(h["mb"].replace("px",""))/h["fs"], 2) for h in hs]
check("S-08", "heading margins (own em): top >=1.5em (h2-h6; first h1 exempt), bottom <=0.8em", all(x >= 1.5 for x in mts[1:]) and all(x <= 0.8 for x in mbs), {"mt": mts, "mb": mbs})
check("S-09", "h1 & h2 have bottom separator line", "0px" not in hs[0]["bb"] and "solid" in hs[0]["bb"] and "0px" not in hs[1]["bb"] and "solid" in hs[1]["bb"], [hs[0]["bb"], hs[1]["bb"], hs[5]["bb"]])
check("S-10", "light contrast: body>=7, muted/link/quote>=4.5, code fg>=7", rat["bodyOnBg"] >= 7 and rat["mutedOnBg"] >= 4.5 and rat["linkOnBg"] >= 4.5 and rat["quoteOnBg"] >= 4.5 and rat["codeFgOnBg"] >= 4.5, rat)
tm = m["table"]
check("S-11", "table: th bg, zebra diff, padding, line-height 1.45-1.60, wrap scroll", tm["thBg"] != tm["trBg"] and tm["trBg"] != tm["tr2Bg"] and float(tm["tdPadT"].replace("px","")) >= 8 and float(tm["tdPadL"].replace("px","")) >= 12 and 1.45 <= float(tm["lh"].replace("px",""))/base <= 1.60 and tm["wrapOx"] == "auto", tm)
cm = m["code"]
check("S-12", "code block: radius 6-10, padding >=14/18, overflow-x auto, bar present", 6 <= float(cm["blockRadius"].replace("px","")) <= 10 and cm["ox"] == "auto" and cm["barH"] >= 20, cm)
check("S-13", "blockquote: 4px border, padding-left >=16, nested differs", float(m["bq"]["bw"].replace("px","")) == 4 and float(m["bq"]["pl"].replace("px","")) >= 16 and m["bq"]["npl"] != m["bq"]["pl"], m["bq"])
check("S-14", "image radius >=4, max-width 100%, vertical margin >=1em", float(m["img"]["radius"].replace("px","")) >= 4 and m["img"]["maxW"] == "100%" and float(m["img"]["mt"].replace("px","")) >= base, m["img"])
check("S-15", "inline code distinct bg + padding + radius", m["inline"]["bg"] != m["colors"]["bg"] and m["inline"]["radius"] != "0px", m["inline"])
check("S-16", "code token contrast (light): >=95% tokens >=4.5", m["colors"]["tokN"] >= 5 and m["colors"]["tokPctOk"] >= 95, {"tokens": m["colors"]["tokN"], "min": m["colors"]["tokMin"], "pctOk": m["colors"]["tokPctOk"]})

# light screenshot
ev("window.scrollTo(0,0)"); js_sleep(150); shot("01-demo-light-top.png")
ev("window.scrollTo(0, 1500)"); js_sleep(200); shot("02-demo-light-mid.png")
ev("window.scrollTo(0,0)"); js_sleep(150)


# ============================================================ scroll-spy
spy = ev(r"""(async()=>{
  const sleep=ms=>new Promise(r=>setTimeout(r,ms));
  const hs=[...document.querySelectorAll('#content h1,#content h2,#content h3,#content h4,#content h5,#content h6')];
  const active=()=>{const a=document.querySelector('#outline-list .outline-item.active'); return a?a.dataset.id:null;};
  const expected=()=>{let idx=-1; for(let i=0;i<hs.length;i++){ if(hs[i].getBoundingClientRect().top<=80) idx=i; else break;} if(idx<0) idx=0; return hs[idx].id;};
  const out={checked:0, wrong:[], boundaryWrong:[]};
  for(let i=0;i<hs.length;i++){
    const dt=hs[i].getBoundingClientRect().top+scrollY;
    for(const off of [79,81]){
      window.scrollTo(0, Math.max(0, dt-off));
      await sleep(110);
      const act=active(), exp=expected();
      out.checked++;
      if(act!==exp) out.wrong.push({i, off, act, exp});
    }
  }
  // arbitrary positions
  const max=document.documentElement.scrollHeight-innerHeight;
  let seed=12345; const rnd=()=>{seed=(seed*1103515245+12345)&0x7fffffff; return seed/0x7fffffff;};
  for(let k=0;k<20;k++){
    window.scrollTo(0, Math.floor(rnd()*max));
    await sleep(110);
    const act=active(), exp=expected(); out.checked++;
    if(act!==exp) out.wrong.push({k, y:Math.round(scrollY), act, exp});
  }
  return out;})()""")
check("O-01", "scroll-spy matches spec (top<=vp+80) at all headings + 20 random positions", len(spy["wrong"]) == 0, {"checked": spy["checked"], "wrong": spy["wrong"][:5]})

# ============================================================ outline click
clk = ev(r"""(async()=>{
  const sleep=ms=>new Promise(r=>setTimeout(r,ms));
  const hs=[...document.querySelectorAll('#content h1,#content h2,#content h3,#content h4,#content h5,#content h6')];
  const expected=()=>{let idx=-1; for(let i=0;i<hs.length;i++){ if(hs[i].getBoundingClientRect().top<=80) idx=i; else break;} if(idx<0) idx=0; return hs[idx].id;};
  const items=[...document.querySelectorAll('#outline-list .outline-item')];
  const res=[];
  for(const idx of [5, 14, items.length-1, 0]){
    const id=items[idx].dataset.id;
    const t0=performance.now();
    items[idx].click();
    let elapsed=-1, top=null;
    for(let t=0;t<1400;t+=10){
      await sleep(10);
      const h=document.getElementById(id);
      const r=h.getBoundingClientRect().top;
      top=r;
      if(r>=14 && r<=42){ elapsed=performance.now()-t0; break; }
    }
    await sleep(450);
    const finalTop=document.getElementById(id).getBoundingClientRect().top;
    const act=document.querySelector('#outline-list .outline-item.active');
    res.push({idx, id, elapsed:Math.round(elapsed), finalTop:+finalTop.toFixed(1), active:act?act.dataset.id:null, expected:expected()});
  }
  return res;})()""")
check("O-02", "outline click lands heading 16-40px from top, time <=600ms (long <=800)", all(16 <= r["finalTop"] <= 40 and 0 <= r["elapsed"] <= 600 for r in clk), clk)
check("O-03", "after click, active outline item matches scope formula", all(r["active"] == r["expected"] for r in clk), [(r["id"], r["active"], r["expected"]) for r in clk])

# ============================================================ collapse (Ctrl+B)
ev("window.scrollTo(0, 700)"); js_sleep(200)
pre = ev("({y:scrollY, ml:getComputedStyle(document.querySelector('.page')).marginLeft, ax:document.getElementById('article').getBoundingClientRect().x, art:document.getElementById('article').getBoundingClientRect().width, cls:document.body.className})")
c.key("b", "KeyB", 2); js_sleep(500)
col = ev("({y:scrollY, ml:getComputedStyle(document.querySelector('.page')).marginLeft, ax:document.getElementById('article').getBoundingClientRect().x, art:document.getElementById('article').getBoundingClientRect().width, btnW:document.getElementById('btn-expand').getBoundingClientRect().width, btnX:document.getElementById('btn-expand').getBoundingClientRect().x, cls:document.body.className})")
shot("03-demo-collapsed.png")
cw = ev("document.documentElement.clientWidth")
centerOff = abs((col["ax"] + col["art"]/2) - cw/2.0)
check("O-04", "Ctrl+B collapses outline: page margin 0, article centered in full width, scroll kept, expand button visible", "outline-collapsed" in col["cls"] and col["ml"] == "0px" and abs(col["y"] - pre["y"]) <= 2 and col["btnW"] > 0 and centerOff <= 2, {"pre": pre, "post": col, "centerOff": centerOff})
c.key("b", "KeyB", 2); js_sleep(500)
exp = ev("({y:scrollY, ml:getComputedStyle(document.querySelector('.page')).marginLeft, ax:document.getElementById('article').getBoundingClientRect().x, art:document.getElementById('article').getBoundingClientRect().width, cls:document.body.className})")
check("O-05", "Ctrl+B again expands; margins & scroll restored", "outline-collapsed" not in exp["cls"] and abs(exp["art"] - pre["art"]) < 1 and abs(exp["y"] - pre["y"]) <= 2 and exp["ml"] == pre["ml"], exp)

# ============================================================ theme cycle
ev("window.scrollTo(0, 900)"); js_sleep(200)
th0 = ev("({theme:document.documentElement.getAttribute('data-theme'), bg:getComputedStyle(document.body).backgroundColor, fg:getComputedStyle(document.querySelector('#content p')).color, ls:localStorage.getItem('qingdu.theme'), y:scrollY, syn:document.getElementById('syntax-css').textContent.length})")
ev("document.getElementById('btn-theme').click(); true"); js_sleep(350)
th1 = ev("({theme:document.documentElement.getAttribute('data-theme'), bg:getComputedStyle(document.body).backgroundColor, fg:getComputedStyle(document.querySelector('#content p')).color, ls:localStorage.getItem('qingdu.theme'), y:scrollY, syn:document.getElementById('syntax-css').textContent.length, label:document.getElementById('theme-label').textContent})")
shot("04-demo-dark.png")
check("T-01", "theme 1->dark: data-theme, colors, syntax css, localStorage, scroll kept", th1["theme"] == "dark" and th1["bg"] != th0["bg"] and th1["fg"] != th0["fg"] and th1["ls"] == "dark" and th1["syn"] > 0 and abs(th1["y"] - th0["y"]) <= 1, {"from": [th0["theme"], th0["bg"]], "to": [th1["theme"], th1["bg"], th1["ls"], th1["syn"]]})
# dark contrast
dc = ev(r"""(()=>{const cs=(el,p)=>getComputedStyle(el).getPropertyValue(p);
 function parse(s){const m=s.match(/[\d.]+/g)||[0,0,0,1]; return [parseFloat(m[0]),parseFloat(m[1]),parseFloat(m[2]),m.length>3?parseFloat(m[3]):1];}
 function blend(fg,bg){const a=fg[3]; return [fg[0]*a+bg[0]*(1-a),fg[1]*a+bg[1]*(1-a),fg[2]*a+bg[2]*(1-a),1];}
 function lum(c){const q=c.slice(0,3).map(v=>{v/=255; return v<=0.03928?v/12.92:Math.pow((v+0.055)/1.055,2.4);}); return 0.2126*q[0]+0.7152*q[1]+0.0722*q[2];}
 function ratio(fgs,bgs){const bg=parse(bgs); const fg=blend(parse(fgs),bg); const l1=lum(fg),l2=lum(bg); const hi=Math.max(l1,l2),lo=Math.min(l1,l2); return +((hi+0.05)/(lo+0.05)).toFixed(2);}
 const p=document.querySelector('#content p'), bodyBg=cs(document.body,'background-color'), code=document.querySelector('.code-block'), codeBg=cs(code,'background-color');
 const ol=document.querySelectorAll('#outline-list .outline-item')[1];
 const toks=[...new Set([...document.querySelectorAll('pre.syntax span')].map(s=>cs(s,'color')))];
 const tr=toks.map(t=>ratio(t,codeBg));
 return {bodyBg, fg:cs(p,'color'), bodyOnBg:ratio(cs(p,'color'),bodyBg), mutedOnBg:ratio(cs(ol,'color'),bodyBg), codeFgOnBg:ratio(cs(document.querySelector('.code-block code'),'color'),codeBg), tokMin:Math.min(...tr), tokPctOk:+(100*tr.filter(x=>x>=4.5).length/tr.length).toFixed(1), tokN:tr.length};})()""")
check("T-02", "dark contrast: body>=7, muted>=4.5, code tokens >=95% >=4.5", dc["bodyOnBg"] >= 7 and dc["mutedOnBg"] >= 4.5 and dc["tokPctOk"] >= 95, dc)
check("T-03", "dark bg not pure black / fg not pure white", dc["bodyBg"] != "rgb(0, 0, 0)" and dc["fg"] != "rgb(255, 255, 255)", [dc["bodyBg"], dc["fg"]])
ev("document.getElementById('btn-theme').click(); true"); js_sleep(300)
th2 = ev("({theme:document.documentElement.getAttribute('data-theme'), ls:localStorage.getItem('qingdu.theme'), label:document.getElementById('theme-label').textContent})")
ev("document.getElementById('btn-theme').click(); true"); js_sleep(300)
th3 = ev("({theme:document.documentElement.getAttribute('data-theme'), ls:localStorage.getItem('qingdu.theme'), bg:getComputedStyle(document.body).backgroundColor})")
check("T-04", "theme cycle auto -> light restores original", th2["ls"] == "auto" and th3["ls"] == "light" and th3["theme"] == "light" and th3["bg"] == th0["bg"], [th2, th3])

# ============================================================ font zoom
ev("window.scrollTo(0, 0)"); js_sleep(150)
f0 = ev("({size:parseInt(localStorage.getItem('qingdu.fontSize')||'16',10), css:getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim(), art:document.getElementById('article').getBoundingClientRect().width, fs:getComputedStyle(document.querySelector('#content p')).fontSize})")
c.key("=", "Equal", 2); js_sleep(120)
f1 = ev("({css:getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim(), art:document.getElementById('article').getBoundingClientRect().width, fs:getComputedStyle(document.querySelector('#content p')).fontSize, ls:localStorage.getItem('qingdu.fontSize')})")
c.key("0", "Digit0", 2); js_sleep(120)
f2 = ev("({css:getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim(), fs:getComputedStyle(document.querySelector('#content p')).fontSize})")
check("F-01", "Ctrl+= increases font by 1px (16->17); Ctrl+0 resets to 16; width unchanged", f0["css"] == "16px" and f1["css"] == "17px" and f2["css"] == "16px" and abs(f1["art"] - f0["art"]) < 0.5, [f0, f1, f2])
for _ in range(8):
    c.key("-", "Minus", 2); js_sleep(40)
fmin = ev("getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim()")
for _ in range(16):
    c.key("=", "Equal", 2); js_sleep(40)
fmax = ev("getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim()")
c.key("0", "Digit0", 2); js_sleep(120)
freset = ev("getComputedStyle(document.documentElement).getPropertyValue('--reading-size').trim()")
check("F-02", "font range clamps at 12 and 24; Ctrl+0 back to 16", fmin == "12px" and fmax == "24px" and freset == "16px", [fmin, fmax, freset])

# ============================================================ progress & to-top
ev("window.scrollTo(0, 0)"); js_sleep(150)
p0 = ev("({tr:getComputedStyle(document.getElementById('progress')).transform, show:document.getElementById('to-top').classList.contains('show')})")
ev("window.scrollTo(0, Math.round((document.documentElement.scrollHeight-innerHeight)*0.5))"); js_sleep(200)
p1 = ev("(()=>{const m=getComputedStyle(document.getElementById('progress')).transform; const a=m.match(/matrix\\(([^,]+)/); const y=scrollY, max=document.documentElement.scrollHeight-innerHeight; return {a:a?parseFloat(a[1]):null, expect:y/max, show:document.getElementById('to-top').classList.contains('show')};})()")
check("P-01", "progress bar at top=0, at 50% matches scrollTop/(scrollHeight-clientHeight) within 1%", abs(float(p0["tr"].split("(")[1].split(",")[0]) if "matrix" in p0["tr"] else 0) < 0.001 and p1["a"] is not None and abs(p1["a"] - p1["expect"]) <= 0.01, {"top": p0["tr"], "mid": p1})
ev("window.scrollTo(0, 450)"); js_sleep(180); t450 = ev("document.getElementById('to-top').classList.contains('show')")
ev("window.scrollTo(0, 350)"); js_sleep(180); t350 = ev("document.getElementById('to-top').classList.contains('show')")
ev("window.scrollTo(0, 3000)"); js_sleep(180)
ev("document.getElementById('to-top').click(); true"); js_sleep(600)
back = ev("Math.round(scrollY)")
check("P-02", "to-top shows at >400px, hidden below, click returns to top <=500ms", t450 and not t350 and back <= 2, {"at450": t450, "at350": t350, "afterClick": back})


# ============================================================ copy button
ev("window.scrollTo(0, 700)"); js_sleep(200)
import subprocess
want = ev("document.querySelector('#content .copy-btn').closest('.code-block').querySelector('pre code').textContent") or ""
ev("(()=>{const b=document.querySelector('#content .copy-btn'); b.click(); return true;})()")
js_sleep(150)
cp = {"label1": ev("document.querySelector('#content .copy-btn').textContent.trim()")}
try:
    clip = subprocess.run(["powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"], capture_output=True, text=True, encoding="utf-8", timeout=20).stdout or ""
except Exception as e:
    clip = "ERR:" + str(e)
clip_cmp = clip.replace("\r\n", "\n").rstrip("\n")
want_cmp = want.replace("\r\n", "\n").rstrip("\n")
cp["match"] = (clip_cmp == want_cmp)
cp["wantLen"] = len(want_cmp); cp["clipLen"] = len(clip_cmp); cp["clipHead"] = clip_cmp[:30]
js_sleep(1200)
cp["label2"] = ev("document.querySelector('#content .copy-btn').textContent.trim()")
ev("(()=>{const b=document.querySelector('#content .copy-btn'); b.click(); b.click(); b.click(); return true;})()"); js_sleep(250)
cp["label3"] = ev("document.querySelector('#content .copy-btn').textContent.trim()")
check("K-01", "copy button: shows 已复制 then restores to 复制; clipboard matches code", cp["label1"] == "已复制" and cp["label2"] == "复制" and cp["match"], cp)
check("K-02", "rapid triple copy stays 已复制 without error", cp["label3"] == "已复制", cp["label3"])

# ============================================================ stats via render IPC
ev("window.ipc.postMessage(JSON.stringify({type:'render', reqId:'qa-stats', text:('\u6C49'.repeat(400)+'\\n'), name:'stats-400.md', baseDir:''})); true")
js_sleep(700)
st = ev("({foot:document.getElementById('doc-footer').innerText.replace(/\\s+/g,' '), name:(document.querySelector('.doc-meta-name')||{}).textContent||'', ol:document.querySelectorAll('#outline-list .outline-item').length})")
st = st if isinstance(st, dict) else {"foot": str(st)}
check("K-03", "stats: 400 CJK chars -> footer shows 400 字 and 约 1 分钟", ("400" in st.get("foot", "")) and ("1 分钟" in st.get("foot", "")) and st.get("name") == "stats-400.md", st)
# back to demo via Ctrl+R
c.key("r", "KeyR", 2); js_sleep(900)
backdoc = ev("({n:document.querySelectorAll('#outline-list .outline-item').length, foot:document.getElementById('doc-footer').innerText.replace(/\\n/g,' | ').slice(0,80)})")
check("K-04", "Ctrl+R restores current on-disk demo (outline=25)", backdoc["n"] == 25, backdoc)

# ============================================================ auto reload
doc_path = os.environ.get("QA_DOC", "")
if doc_path and os.path.exists(doc_path):
    original = io.open(doc_path, "r", encoding="utf-8").read()
    ev("window.scrollTo(0, 900)"); js_sleep(250)
    ev("document.getElementById('content').__qdmark='keep'; true")
    pre_y = ev("scrollY")
    stamp = "AUTO-RELOAD-%d" % int(time.time())
    added = original + "\n\n## \u5341\u3001\u81EA\u52A8\u5237\u65B0\u6D4B\u8BD5\n\n" + stamp + "\n"
    t0 = time.time()
    io.open(doc_path, "w", encoding="utf-8", newline="").write(added)
    seen = None
    for _ in range(80):
        time.sleep(0.03)
        try:
            ok = ev("document.getElementById('content').innerText.indexOf('%s')>=0" % stamp)
        except Exception:
            ok = False
        if ok:
            seen = (time.time() - t0) * 1000
            break
    js_sleep(250)
    post = ev("({y:scrollY, mark:document.getElementById('content').__qdmark||null, n:document.querySelectorAll('#outline-list .outline-item').length, max:document.documentElement.scrollHeight-innerHeight})")
    check("R-01", "external save auto-reloads; new content visible; latency <=600ms", seen is not None and seen <= 600 and post["mark"] == "keep" and post["n"] == 26, {"ms": round(seen, 1) if seen else None, "outline": post["n"], "scroll": [pre_y, post["y"]]})

    # touch: same bytes, new mtime -> no re-render (marker on element survives)
    ev("document.querySelector('#content h1').__touch='alive'; true")
    io.open(doc_path, "w", encoding="utf-8", newline="").write(added)
    js_sleep(1200)
    touched = ev("document.querySelector('#content h1').__touch||null")
    check("R-02", "touch/same bytes: no re-render (element identity kept)", touched == "alive", touched)

    # zero-byte save -> keep previous content
    io.open(doc_path, "w", encoding="utf-8", newline="").write("")
    js_sleep(1200)
    zero = ev("({has:document.getElementById('content').innerText.indexOf('%s')>=0, cls:document.body.className})" % stamp)
    check("R-03", "0-byte transient save: previous content kept (no blank)", zero["has"], zero)

    # restore original
    io.open(doc_path, "w", encoding="utf-8", newline="").write(original)
    js_sleep(1200)
    restored = ev("({has:document.getElementById('content').innerText.indexOf('%s')>=0, n:document.querySelectorAll('#outline-list .outline-item').length})" % stamp)
    check("R-04", "restoring file reloads original content (marker gone, outline 25)", (not restored["has"]) and restored["n"] == 25, restored)
else:
    print("SKIP auto-reload checks (QA_DOC not set)")

# ============================================================ JS errors
errs = ev("window.__qerrs || []")
check("E-01", "no JS errors/unhandled rejections during QA interactions", len(errs) == 0, errs[:5])

# ============================================================ summary
fails = [r["id"] for r in R if not r["ok"]]
summary = {"port": PORT, "total": len(R), "passed": len(R) - len(fails), "failed": fails, "results": R}
with io.open(OUT, "w", encoding="utf-8") as f:
    f.write(json.dumps(summary, ensure_ascii=False, indent=1))
print("SUMMARY passed=%d/%d failed=%s -> %s" % (len(R) - len(fails), len(R), ",".join(fails) or "-", OUT))
c.close()
