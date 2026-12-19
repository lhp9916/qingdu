/* ============================================================
 * 清读 QingDu — 前端阅读界面逻辑
 * 协议与 IPC 约定见 docs/CONTRACT.md
 * ============================================================ */
(function () {
  'use strict';

  /* ---------- 常量 ---------- */
  var STORE_THEME = 'qingdu.theme';
  var STORE_FONT = 'qingdu.fontSize';
  var STORE_OUTLINE = 'qingdu.outline';
  var FONT_DEFAULT = 16;
  var FONT_MIN = 12;
  var FONT_MAX = 24;
  var THEME_CYCLE = ['light', 'dark', 'auto'];
  var THEME_LABEL = { light: '浅色', dark: '深色', auto: '自动' };
  var SPY_OFFSET = 80;      // 视口顶部往下这个距离内算“当前章节”
  var SCROLL_ANCHOR = 24;   // 点击大纲后标题停留的视口位置
  var COPY_RESET_MS = 1200;
  var TEXT_EXT_RE = /\.(md|markdown|mdown|mkd|mkdn|mdwn|txt)$/i;
  var MAX_DROP_BYTES = 32 * 1024 * 1024;
  var STORE_RECENT = 'qingdu.recent';
  var RECENT_MAX = 20;      // 存储上限：保留最近 20 个打开过的文件（欢迎页可按时间滚动查看）
  var STORE_UPDATE = 'qingdu.update';
  var UPDATE_AUTO_DELAY_MS = 3000;                       // 窗口出来后再后台检查，不拖慢启动
  var UPDATE_CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;    // 自动检查最多 24 小时一次

  var upd = {
    version: '',
    installed: false,
    checked: false,
    busy: false,
    lastCheck: 0,
    skipped: '',
    mirror: '',
    notesUrl: '',
    readyVersion: '',
    autoTimer: 0
  };

  var REDUCE_MOTION = false;
  try {
    REDUCE_MOTION = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  } catch (err) {}

  var ICONS = {
    light: '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/></svg>',
    dark: '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    auto: '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" stroke="none"/></svg>'
  };

  /* ---------- 状态 ---------- */
  var state = {
    doc: null,
    theme: 'light',
    fontSize: FONT_DEFAULT,
    collapsed: false,
    outlineItems: [],
    spyPairs: [],
    activeId: null,
    spyLockUntil: 0,
    scrollSeq: 0,
    reqSeq: 0,
    loadSeq: 0,
    syntaxCache: Object.create(null),
    toastTimer: 0,
    dragDepth: 0,
    rafPending: false
  };

  var darkMq = null;
  try {
    darkMq = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;
  } catch (err) {}

  function $(id) { return document.getElementById(id); }
  function warn() {
    if (window.console && console.warn) {
      try { console.warn.apply(console, arguments); } catch (err) {}
    }
  }

  /* ============================================================
   * IPC（JS → Rust）
   * ============================================================ */
  function ipc(msg) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(JSON.stringify(msg));
        return true;
      }
    } catch (err) {
      warn('[qingdu] ipc failed', err);
    }
    return false;
  }

  /* ============================================================
   * 与 Rust 的通信回调（由 window.__qingdu 调用）
   * ============================================================ */
  function handleMessage(msg) {
    if (!msg || typeof msg !== 'object') return;
    var type = msg.type;
    if (type === 'current') return loadCurrent();
    if (type === 'render-done') return loadResult(msg.reqId);
    if (type === 'render-failed') {
      toast('文件超过 64MB，无法打开');
      return;
    }
    if (type === 'open-failed') {
      // 最近打开里的文件被移动/删除了：从记录中移除并提示
      removeRecent(msg.path);
      toast('文件不存在或无法打开：' + baseName(msg.path || ''));
      return;
    }
    if (type === 'app-info') {
      upd.version = String(msg.version || '');
      upd.installed = !!msg.installed;
      var verEl = $('app-version');
      if (verEl) verEl.textContent = upd.version ? 'v' + upd.version : '清读';
      loadUpdMeta();
      if (upd.autoTimer) clearTimeout(upd.autoTimer);
      upd.autoTimer = setTimeout(maybeAutoUpdateCheck, UPDATE_AUTO_DELAY_MS);
      return;
    }
    if (type === 'update-checking') return;
    if (type === 'update-none') {
      upd.busy = false;
      upd.lastCheck = Date.now();
      persistUpd();
      if (msg.manual) setUpdateInline('已是最新版本 v' + (msg.version || upd.version));
      return;
    }
    if (type === 'update-found') {
      upd.busy = true;
      upd.notesUrl = msg.notesUrl || '';
      if (typeof msg.mirror === 'string') upd.mirror = msg.mirror;
      if (!msg.autoInstall) {
        // 便携版 / 非安装版：不自动替换，只提示并给出「去下载」
        upd.busy = false;
        upd.lastCheck = Date.now();
        persistUpd();
        var dl = $('update-download-link');
        if (dl) dl.hidden = false;
        if (msg.manual) setUpdateInline('发现新版本 v' + msg.version);
        else toast('发现新版本 v' + msg.version + '，可在欢迎页底部下载');
        return;
      }
      if (msg.manual) setUpdateInline('发现新版本 v' + msg.version + '，正在下载…');
      return;
    }
    if (type === 'update-downloading') {
      if (msg.manual) setUpdateInline('正在下载 v' + msg.version + '…');
      return;
    }
    if (type === 'update-ready') {
      upd.busy = false;
      upd.lastCheck = Date.now();
      if (typeof msg.mirror === 'string') upd.mirror = msg.mirror;
      persistUpd();
      if (msg.manual) setUpdateInline('v' + msg.version + ' 已就绪');
      if (msg.version && (msg.manual || msg.version !== upd.skipped)) showUpdatePill(msg.version);
      return;
    }
    if (type === 'update-error') {
      upd.busy = false;
      if (msg.manual) setUpdateInline('检查更新失败，请稍后再试');
      return;
    }
    if (type === 'noop') return; // 取消打开 / 无可重载内容：静默忽略
  }

  function loadCurrent() {
    var seq = ++state.loadSeq;
    return fetch('/api/current', { cache: 'no-store' })
      .then(function (res) {
        if (!res.ok) throw new Error('HTTP ' + res.status);
        return res.json();
      })
      .then(function (doc) {
        if (seq !== state.loadSeq) return;
        if (!doc || typeof doc !== 'object' || typeof doc.html !== 'string') {
          // /api/current 返回 null：当前没有文档
          if (!state.doc) showWelcome();
          return;
        }
        renderDoc(doc);
      })
      .catch(function (err) {
        warn('[qingdu] load current failed', err);
        if (!state.doc) showWelcome();
      });
  }

  function loadResult(reqId) {
    if (reqId === undefined || reqId === null || reqId === '') return;
    return fetch('/api/result/' + encodeURIComponent(String(reqId)), { cache: 'no-store' })
      .then(function (res) {
        if (!res.ok) throw new Error('HTTP ' + res.status);
        return res.json();
      })
      .then(function (doc) {
        if (!doc || typeof doc !== 'object' || typeof doc.html !== 'string') return;
        renderDoc(doc);
      })
      .catch(function (err) {
        warn('[qingdu] load result failed', err);
      });
  }

  /* ============================================================
   * 渲染文档
   * ============================================================ */
  function renderDoc(doc) {
    var prev = state.doc;
    var samePath = !!(prev && prev.path && doc.path && prev.path === doc.path);
    var keepScroll = samePath ? (window.scrollY || document.documentElement.scrollTop || 0) : 0;

    state.doc = doc;
    if (doc.path) addRecent(doc.path, doc.name || '');
    document.body.classList.remove('booting');
    document.body.classList.add('has-doc');

    var content = $('content');
    if (!content) return;
    state.activeId = null;

    var html = typeof doc.html === 'string' ? doc.html : '';
    content.innerHTML = html;
    if (!hasVisibleContent(content)) {
      content.innerHTML = '<div class="doc-empty">这个文档还没有内容</div>';
    }

    // 图片：加载 / 失败后更新状态并重算滚动高亮
    var imgs = content.querySelectorAll('img');
    for (var i = 0; i < imgs.length; i++) {
      (function (img) {
        img.decoding = 'async';
        img.addEventListener('error', function () { img.classList.add('img-broken'); });
        if (!img.complete) {
          img.addEventListener('load', function () { scheduleScrollUI(); }, { once: true });
        }
      })(imgs[i]);
    }

    buildOutline(Array.isArray(doc.outline) ? doc.outline : []);
    renderFooter(doc);

    var outlineScroller = $('outline-scroll');
    if (outlineScroller && !samePath) outlineScroller.scrollTop = 0;

    if (keepScroll > 0) {
      requestAnimationFrame(function () {
        var max = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
        window.scrollTo(0, Math.min(keepScroll, max));
        scheduleScrollUI();
      });
    } else if (window.scrollY || window.pageYOffset) {
      window.scrollTo(0, 0);
    }

    scheduleScrollUI();
    // 布局可能因字体 / 图片迟到而变化，稍后再校准一次
    setTimeout(scheduleScrollUI, 90);
  }

  function hasVisibleContent(root) {
    var text = (root.textContent || '').replace(/\s+/g, '');
    if (text) return true;
    return !!root.querySelector('img,hr,table,pre,input,video,canvas,iframe,svg');
  }

  function renderFooter(doc) {
    var foot = $('doc-footer');
    if (!foot) return;
    while (foot.firstChild) foot.removeChild(foot.firstChild);
    var stats = (doc.stats && typeof doc.stats === 'object') ? doc.stats : {};
    var words = toNum(stats.words);
    var minutes = toNum(stats.minutes);
    var bytes = toNum(stats.bytes);
    var ms = toNum(doc.ms);

    var left = document.createElement('span');
    left.className = 'doc-meta';

    var nameSpan = document.createElement('span');
    nameSpan.className = 'doc-meta-name';
    nameSpan.textContent = doc.name ? String(doc.name) : '未命名文档';
    left.appendChild(nameSpan);

    var parts = [];
    if (words > 0) parts.push(formatInt(words) + ' 字');
    if (minutes > 0) parts.push('约 ' + minutes + ' 分钟');
    if (bytes > 0) parts.push(formatBytes(bytes));
    for (var i = 0; i < parts.length; i++) {
      var s = document.createElement('span');
      s.className = 'doc-meta-item';
      s.textContent = parts[i];
      left.appendChild(s);
    }

    var right = document.createElement('span');
    right.className = 'doc-meta doc-meta-right';
    if (ms > 0) right.textContent = '渲染 ' + ms + ' ms';

    foot.appendChild(left);
    if (right.textContent) foot.appendChild(right);
    foot.hidden = false;
    if (doc.path) foot.title = String(doc.path);
    else foot.removeAttribute('title');
  }

  function toNum(v) {
    var n = Number(v);
    return isFinite(n) && n > 0 ? n : 0;
  }
  function formatInt(n) {
    try { return Math.round(n).toLocaleString('en-US'); } catch (err) { return String(Math.round(n)); }
  }
  function formatBytes(n) {
    if (n < 1024) return Math.round(n) + ' B';
    if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' KB';
    return (n / (1024 * 1024)).toFixed(2) + ' MB';
  }

  function showWelcome() {
    state.doc = null;
    state.outlineItems = [];
    state.spyPairs = [];
    state.activeId = null;
    document.body.classList.remove('has-doc');
    document.body.classList.remove('booting');
    var content = $('content');
    if (content) content.textContent = '';
    var foot = $('doc-footer');
    if (foot) { foot.hidden = true; foot.textContent = ''; }
    buildOutline([]);
    renderRecent();
    if (window.scrollY || window.pageYOffset) window.scrollTo(0, 0);
    scheduleScrollUI();
  }

  /* ============================================================
   * 大纲
   * ============================================================ */
  function buildOutline(outline) {
    var list = $('outline-list');
    if (!list) return;
    var frag = document.createDocumentFragment();
    var items = [];
    var pairs = [];
    var seen = Object.create(null);

    for (var i = 0; i < outline.length; i++) {
      var h = outline[i];
      if (!h || typeof h !== 'object') continue;
      var id = h.id === undefined || h.id === null ? '' : String(h.id);
      if (!id || seen[id]) continue;
      seen[id] = true;
      var level = Math.min(6, Math.max(1, parseInt(h.level, 10) || 1));
      var text = h.text === undefined || h.text === null ? '' : String(h.text).trim();
      var a = document.createElement('a');
      a.className = 'outline-item';
      a.dataset.id = id;
      a.dataset.level = String(level);
      a.href = '#' + encodeURIComponent(id);
      a.textContent = text || '未命名标题';
      a.title = text || '未命名标题';
      frag.appendChild(a);
      items.push(a);
      var node = document.getElementById(id);
      if (node) pairs.push({ id: id, item: a, node: node });
    }

    // 按文档顺序排序，保证 scroll-spy 的二分查找成立
    if (pairs.length > 1) {
      pairs.sort(function (p, q) {
        if (p.node === q.node) return 0;
        var rel = p.node.compareDocumentPosition(q.node);
        if (rel & 4) return -1;   // DOCUMENT_POSITION_FOLLOWING
        if (rel & 2) return 1;    // DOCUMENT_POSITION_PRECEDING
        return 0;
      });
    }

    while (list.firstChild) list.removeChild(list.firstChild);
    list.appendChild(frag);

    state.outlineItems = items;
    state.spyPairs = pairs;
    var empty = $('outline-empty');
    if (empty) empty.hidden = items.length > 0;
  }

  function setActive(id) {
    if (state.activeId === id) return;
    state.activeId = id;
    var activeEl = null;
    var items = state.outlineItems;
    for (var i = 0; i < items.length; i++) {
      var on = items[i].dataset.id === id;
      if (on) {
        items[i].classList.add('active');
        activeEl = items[i];
      } else if (items[i].classList.contains('active')) {
        items[i].classList.remove('active');
      }
    }
    if (activeEl) revealInOutline(activeEl);
  }

  function revealInOutline(item) {
    var scroller = $('outline-scroll');
    if (!scroller) return;
    var top = item.offsetTop;
    var bottom = top + item.offsetHeight;
    var viewTop = scroller.scrollTop;
    var viewBottom = viewTop + scroller.clientHeight;
    var pad = 18;
    if (top < viewTop + pad) scroller.scrollTop = Math.max(0, top - pad);
    else if (bottom > viewBottom - pad) scroller.scrollTop = bottom - scroller.clientHeight + pad;
  }

  function updateSpy() {
    var pairs = state.spyPairs;
    if (!pairs.length) {
      setActive(null);
      return;
    }
    if (state.spyLockUntil) {
      if (performance.now() < state.spyLockUntil) return;
      state.spyLockUntil = 0;
    }
    var idx = -1;
    var lo = 0;
    var hi = pairs.length - 1;
    while (lo <= hi) {
      var mid = (lo + hi) >> 1;
      var topPos = pairs[mid].node.getBoundingClientRect().top;
      if (topPos <= SPY_OFFSET) {
        idx = mid;
        lo = mid + 1;
      } else {
        hi = mid - 1;
      }
    }
    if (idx < 0) idx = 0;
    setActive(pairs[idx].id);
  }

  var scrollAnim = 0;

  function easeInOutCubic(t) {
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  }

  function stopScrollAnim() {
    if (scrollAnim) {
      cancelAnimationFrame(scrollAnim);
      scrollAnim = 0;
      state.scrollSeq++;
    }
  }

  function animateScrollTo(targetY, duration, done) {
    stopScrollAnim();
    var startY = window.scrollY || document.documentElement.scrollTop || 0;
    var max = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
    var to = Math.min(max, Math.max(0, targetY));
    if (duration <= 0 || Math.abs(to - startY) < 1) {
      window.scrollTo(0, to);
      if (done) done();
      return;
    }
    var token = state.scrollSeq;
    var t0 = performance.now();
    function step(now) {
      if (token !== state.scrollSeq) { scrollAnim = 0; return; }
      var p = Math.min(1, (now - t0) / duration);
      window.scrollTo(0, Math.round((startY + (to - startY) * easeInOutCubic(p)) * 100) / 100);
      if (p < 1) {
        scrollAnim = requestAnimationFrame(step);
      } else {
        scrollAnim = 0;
        if (done) done();
      }
    }
    scrollAnim = requestAnimationFrame(step);
  }

  function scrollToHeading(id, smooth) {
    if (!id) return;
    var node = document.getElementById(id);
    if (!node) return;
    var y = Math.max(0, node.getBoundingClientRect().top + (window.scrollY || 0) - SCROLL_ANCHOR);
    var doAnim = smooth !== false && !REDUCE_MOTION;
    var token = ++state.scrollSeq;
    state.activeId = null;
    setActive(id);
    state.spyLockUntil = performance.now() + (doAnim ? 700 : 0);
    animateScrollTo(y, doAnim ? 420 : 0, function () {
      if (state.scrollSeq !== token) return;
      state.spyLockUntil = 0;
      scheduleScrollUI();
    });
  }

  function setOutlineCollapsed(collapsed, persist) {
    state.collapsed = !!collapsed;
    document.body.classList.toggle('outline-collapsed', state.collapsed);
    if (persist) {
      try { localStorage.setItem(STORE_OUTLINE, state.collapsed ? 'collapsed' : 'open'); } catch (err) {}
    }
    scheduleScrollUI();
    setTimeout(scheduleScrollUI, 280);
  }

  function toggleOutline() {
    if (!document.body.classList.contains('has-doc')) return;
    setOutlineCollapsed(!state.collapsed, true);
  }

  /* ============================================================
   * 滚动进度 / 返回顶部 / scroll-spy 调度
   * ============================================================ */
  function scheduleScrollUI() {
    if (state.rafPending) return;
    state.rafPending = true;
    requestAnimationFrame(function () {
      state.rafPending = false;
      updateScrollUI();
    });
  }

  var lastScrollY = 0;

  // 向下滚动时收起右上工具栏（避免它浮在正文列上方挡住文字），
  // 向上滚动、回到顶部、鼠标靠近顶部或键盘聚焦时重新出现。
  function updateToolbar(y, hasDoc) {
    var body = document.body;
    if (!hasDoc) {
      body.classList.remove('toolbar-hidden');
      lastScrollY = y;
      return;
    }
    var hidden = body.classList.contains('toolbar-hidden');
    if (y <= 80) hidden = false;
    else if (y > lastScrollY + 6) hidden = true;
    else if (y < lastScrollY - 6) hidden = false;
    body.classList.toggle('toolbar-hidden', hidden);
    lastScrollY = y;
  }

  function revealToolbar() {
    if (document.body.classList.contains('toolbar-hidden')) {
      document.body.classList.remove('toolbar-hidden');
      lastScrollY = window.scrollY || document.documentElement.scrollTop || 0;
    }
  }

  function updateScrollUI() {
    var docEl = document.documentElement;
    var hasDoc = document.body.classList.contains('has-doc');
    var y = window.scrollY || docEl.scrollTop || 0;
    var max = Math.max(1, docEl.scrollHeight - window.innerHeight);
    var p = hasDoc ? Math.min(1, Math.max(0, y / max)) : 0;

    var bar = $('progress');
    if (bar) bar.style.transform = 'scaleX(' + p.toFixed(4) + ')';

    var toTop = $('to-top');
    if (toTop) toTop.classList.toggle('show', hasDoc && y > 400);

    updateToolbar(y, hasDoc);
    if (hasDoc) updateSpy();
  }

  /* ============================================================
   * 主题
   * ============================================================ */
  function resolveTheme(pref) {
    if (pref === 'auto') return (darkMq && darkMq.matches) ? 'dark' : 'light';
    return pref === 'dark' ? 'dark' : 'light';
  }

  function applyTheme(pref, persist) {
    if (THEME_CYCLE.indexOf(pref) < 0) pref = 'light';
    state.theme = pref;
    var eff = resolveTheme(pref);
    document.documentElement.setAttribute('data-theme', eff);
    document.documentElement.style.colorScheme = eff;
    if (persist) {
      try { localStorage.setItem(STORE_THEME, pref); } catch (err) {}
    }
    var label = $('theme-label');
    if (label) label.textContent = THEME_LABEL[pref];
    var icon = $('theme-icon');
    if (icon) icon.innerHTML = ICONS[pref];
    var btn = $('btn-theme');
    if (btn) {
      btn.setAttribute('title', '当前主题：' + THEME_LABEL[pref] + '，点击切换（浅色 / 深色 / 自动）');
      btn.setAttribute('aria-label', '切换主题，当前：' + THEME_LABEL[pref]);
    }
    loadSyntaxCss(eff);
  }

  function cycleTheme() {
    var idx = THEME_CYCLE.indexOf(state.theme);
    applyTheme(THEME_CYCLE[(idx + 1) % THEME_CYCLE.length], true);
  }

  function loadSyntaxCss(mode) {
    var styleEl = $('syntax-css');
    if (!styleEl) return;
    if (state.syntaxCache[mode]) {
      styleEl.textContent = state.syntaxCache[mode];
      return;
    }
    fetch('/api/syntax.css?mode=' + encodeURIComponent(mode), { cache: 'no-store' })
      .then(function (res) {
        if (!res.ok) throw new Error('HTTP ' + res.status);
        return res.text();
      })
      .then(function (css) {
        state.syntaxCache[mode] = css;
        // 仅当页面此刻仍处于该配色时才应用（防止快速切换时旧响应覆盖新主题）
        if (resolveTheme(state.theme) === mode) {
          var cur = $('syntax-css');
          if (cur) cur.textContent = css;
        }
      })
      .catch(function (err) {
        warn('[qingdu] syntax css failed', err);
      });
  }

  /* ============================================================
   * 字号
   * ============================================================ */
  function applyFont(px, persist) {
    var n = Math.round(Number(px));
    if (!isFinite(n)) n = FONT_DEFAULT;
    n = Math.min(FONT_MAX, Math.max(FONT_MIN, n));
    state.fontSize = n;
    document.documentElement.style.setProperty('--reading-size', n + 'px');
    if (persist) {
      try { localStorage.setItem(STORE_FONT, String(n)); } catch (err) {}
    }
    var dec = $('btn-font-dec');
    var inc = $('btn-font-inc');
    if (dec) dec.disabled = n <= FONT_MIN;
    if (inc) inc.disabled = n >= FONT_MAX;
    scheduleScrollUI();
  }

  /* ============================================================
   * 复制代码
   * ============================================================ */
  function copyText(text) {
    // execCommand first: synchronous, works from the click gesture and never
    // triggers WebView2's clipboard permission prompt. Fall back to the async
    // Clipboard API when that fails (capped so a pending prompt can't hang the UI).
    if (legacyCopy(text)) return Promise.resolve(true);
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      return new Promise(function (resolve) {
        var settled = false;
        var timer = setTimeout(function () { if (!settled) { settled = true; resolve(false); } }, 400);
        navigator.clipboard.writeText(text).then(
          function () { if (!settled) { settled = true; clearTimeout(timer); resolve(true); } },
          function () { if (!settled) { settled = true; clearTimeout(timer); resolve(false); } }
        );
      });
    }
    return Promise.resolve(false);
  }

  function legacyCopy(text) {
    try {
      var ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', 'readonly');
      ta.style.cssText = 'position:fixed;top:0;left:-9999px;width:1px;height:1px;opacity:0;';
      document.body.appendChild(ta);
      var prevFocus = document.activeElement;
      ta.focus();
      ta.select();
      try { ta.setSelectionRange(0, ta.value.length); } catch (err) {}
      var ok = false;
      try { ok = document.execCommand('copy'); } catch (err) { ok = false; }
      document.body.removeChild(ta);
      if (prevFocus && typeof prevFocus.focus === 'function') {
        try { prevFocus.focus({ preventScroll: true }); } catch (err) {}
      }
      return !!ok;
    } catch (err) {
      return false;
    }
  }

  function handleCopy(btn) {
    var block = btn.closest ? btn.closest('.code-block') : null;
    var codeEl = block ? (block.querySelector('pre code') || block.querySelector('pre')) : null;
    var text = codeEl ? codeEl.textContent : '';
    if (!text) {
      showCopyFeedback(btn, false);
      return;
    }
    copyText(text).then(function (ok) {
      showCopyFeedback(btn, !!ok);
    }, function () {
      showCopyFeedback(btn, false);
    });
  }

  function showCopyFeedback(btn, ok) {
    if (!btn.dataset.label) btn.dataset.label = (btn.textContent || '复制').trim();
    if (btn._qdTimer) clearTimeout(btn._qdTimer);
    btn.classList.remove('copied', 'failed');
    btn.classList.add(ok ? 'copied' : 'failed');
    btn.textContent = ok ? '已复制' : '复制失败';
    btn._qdTimer = setTimeout(function () {
      btn._qdTimer = 0;
      btn.classList.remove('copied', 'failed');
      btn.textContent = btn.dataset.label || '复制';
    }, COPY_RESET_MS);
  }

  /* ============================================================
   * 正文点击（复制按钮 / 页内锚点）
   * ============================================================ */
  function onContentClick(e) {
    var target = e.target;
    if (!target || !target.closest) return;
    var btn = target.closest('.copy-btn');
    if (btn) {
      e.preventDefault();
      e.stopPropagation();
      handleCopy(btn);
      return;
    }
    var link = target.closest('a[href]');
    if (link) {
      var href = link.getAttribute('href') || '';
      if (href.length > 1 && href.charAt(0) === '#') {
        var id = href.slice(1);
        try { id = decodeURIComponent(id); } catch (err) {}
        if (document.getElementById(id)) {
          e.preventDefault();
          scrollToHeading(id);
        }
      } else if (/^https?:\/\//i.test(href)) {
        // 外链不在窗口内导航（会丢掉阅读界面），交系统浏览器打开
        e.preventDefault();
        ipc({ type: 'open-external', url: href });
      } else {
        // 其它 scheme（javascript:、data: 等）一律不进页面
        e.preventDefault();
      }
    }
  }

  /* ============================================================
   * 拖放打开 .md
   * ============================================================ */
  function dragHasFiles(e) {
    var dt = e.dataTransfer;
    if (!dt) return false;
    var types = dt.types;
    if (!types) return false;
    for (var i = 0; i < types.length; i++) {
      if (types[i] === 'Files') return true;
    }
    return false;
  }

  function readFileText(file) {
    if (file && typeof file.text === 'function') return file.text();
    return new Promise(function (resolve, reject) {
      try {
        var reader = new FileReader();
        reader.onload = function () { resolve(String(reader.result || '')); };
        reader.onerror = function () { reject(reader.error || new Error('read failed')); };
        reader.readAsText(file, 'utf-8');
      } catch (err) {
        reject(err);
      }
    });
  }

  function onDrop(e) {
    e.preventDefault();
    state.dragDepth = 0;
    document.body.classList.remove('drag-over');
    if (!e.dataTransfer) return;
    var files = e.dataTransfer.files;
    if (!files || !files.length) return;
    var file = files[0];
    var name = file.name || '';
    if (!TEXT_EXT_RE.test(name)) {
      toast('仅支持 .md / .markdown / .txt 文件');
      return;
    }
    if (file.size > MAX_DROP_BYTES) {
      toast('文件太大（超过 32MB）');
      return;
    }
    readFileText(file).then(function (text) {
      var reqId = 'r-' + Date.now().toString(36) + '-' + (++state.reqSeq);
      ipc({ type: 'render', reqId: reqId, text: text, baseDir: '', name: name });
      ipc({ type: 'set-title', name: name });
    }, function () {
      toast('读取文件失败：' + name);
    });
  }

  /* ============================================================
   * 最近打开（历史记录，存 localStorage：最多最近 20 条，MRU 去重）
   * ============================================================ */
  function baseName(p) {
    var s = String(p || '').replace(/[\\/]+$/, '');
    var i = Math.max(s.lastIndexOf('\\'), s.lastIndexOf('/'));
    return i >= 0 ? s.slice(i + 1) : s;
  }
  function normPath(p) { return String(p || '').replace(/\\/g, '/').toLowerCase(); }
  function loadRecent() {
    try {
      var raw = localStorage.getItem(STORE_RECENT);
      var arr = raw ? JSON.parse(raw) : [];
      if (!Array.isArray(arr)) return [];
      var out = [];
      for (var i = 0; i < arr.length && out.length < RECENT_MAX; i++) {
        var it = arr[i];
        if (!it || typeof it.path !== 'string' || !it.path) continue;
        out.push({
          path: it.path,
          name: typeof it.name === 'string' && it.name ? it.name : baseName(it.path),
          at: Number(it.at) || 0
        });
      }
      return out;
    } catch (err) { return []; }
  }
  function saveRecent(list) {
    try { localStorage.setItem(STORE_RECENT, JSON.stringify(list.slice(0, RECENT_MAX))); } catch (err) {}
  }
  function addRecent(path, name) {
    if (!path) return;
    var key = normPath(path);
    var list = loadRecent();
    if (list.length && normPath(list[0].path) === key) {
      // 同一文档的刷新 / 重载：不重复记、不动时间戳
      if (name && list[0].name !== name) { list[0].name = name; saveRecent(list); }
      return;
    }
    list = list.filter(function (it) { return normPath(it.path) !== key; });
    list.unshift({ path: String(path), name: name || baseName(path), at: Date.now() });
    saveRecent(list);
    renderRecent();
  }
  function removeRecent(path) {
    var key = normPath(path);
    saveRecent(loadRecent().filter(function (it) { return normPath(it.path) !== key; }));
    renderRecent();
  }
  function clearRecent() {
    try { localStorage.removeItem(STORE_RECENT); } catch (err) {}
    renderRecent();
  }
  function relTime(ts) {
    if (!ts) return '';
    var diff = Date.now() - ts;
    if (diff < 0) diff = 0;
    var min = Math.floor(diff / 60000);
    if (min < 1) return '刚刚';
    if (min < 60) return min + ' 分钟前';
    var d = new Date(ts);
    var now = new Date();
    var hm = ('0' + d.getHours()).slice(-2) + ':' + ('0' + d.getMinutes()).slice(-2);
    var dayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    if (ts >= dayStart) return '今天 ' + hm;
    if (ts >= dayStart - 86400000) return '昨天 ' + hm;
    var sameYear = d.getFullYear() === now.getFullYear();
    return (sameYear ? '' : d.getFullYear() + '-') + ('0' + (d.getMonth() + 1)).slice(-2) + '-' + ('0' + d.getDate()).slice(-2);
  }
  function renderRecent() {
    var box = $('recent');
    var listEl = $('recent-list');
    if (!box || !listEl) return;
    var list = loadRecent();
    box.hidden = list.length === 0;
    var cnt = $('recent-count');
    if (cnt) cnt.textContent = list.length ? '共 ' + list.length + ' 条' : '';
    listEl.textContent = '';
    for (var i = 0; i < list.length; i++) {
      (function (it) {
        var li = document.createElement('li');
        li.className = 'recent-row';
        var btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'recent-item';
        btn.dataset.path = it.path;
        btn.title = it.path;
        var nm = document.createElement('span');
        nm.className = 'recent-name';
        nm.textContent = it.name;
        var pt = document.createElement('span');
        pt.className = 'recent-path';
        pt.textContent = it.path;
        var tm = document.createElement('span');
        tm.className = 'recent-time';
        tm.textContent = relTime(it.at);
        btn.appendChild(nm);
        btn.appendChild(pt);
        btn.appendChild(tm);
        var rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'recent-remove';
        rm.title = '从最近打开中移除';
        rm.setAttribute('aria-label', '移除 ' + it.name);
        rm.textContent = '×';
        rm.addEventListener('click', function (e) { e.stopPropagation(); removeRecent(it.path); });
        li.appendChild(btn);
        li.appendChild(rm);
        listEl.appendChild(li);
      })(list[i]);
    }
  }
  function openRecent(path) {
    if (!path) return;
    ipc({ type: 'open-path', path: path });
  }

  /* ============================================================
   * 自动更新（前端调度与提示；网络/校验/安装在 Rust 后台线程）
   * ============================================================ */
  function loadUpdMeta() {
    try {
      var o = JSON.parse(localStorage.getItem(STORE_UPDATE) || '{}') || {};
      upd.lastCheck = Number(o.lastCheck) || 0;
      upd.skipped = typeof o.skipped === 'string' ? o.skipped : '';
      upd.mirror = typeof o.mirror === 'string' ? o.mirror : '';
    } catch (err) {}
  }
  function persistUpd() {
    try {
      localStorage.setItem(STORE_UPDATE, JSON.stringify({ lastCheck: upd.lastCheck, skipped: upd.skipped, mirror: upd.mirror }));
    } catch (err) {}
  }
  function setUpdateInline(text) {
    var el = $('update-inline');
    if (el) el.textContent = text || '';
  }
  function hideUpdatePill() {
    var pill = $('update-pill');
    if (pill) pill.hidden = true;
  }
  function showUpdatePill(version) {
    upd.readyVersion = version;
    var txt = $('update-pill-text');
    if (txt) txt.textContent = 'v' + version + ' 已下载好';
    var pill = $('update-pill');
    if (pill) pill.hidden = false;
  }
  function requestUpdateCheck(manual) {
    if (upd.busy) return;
    upd.busy = true;
    if (manual) setUpdateInline('正在检查更新…');
    ipc({ type: 'check-update', manual: !!manual, mirror: upd.mirror || '', skipped: upd.skipped || '' });
  }
  function maybeAutoUpdateCheck() {
    if (upd.checked) return;
    upd.checked = true;
    if (Date.now() - upd.lastCheck < UPDATE_CHECK_INTERVAL_MS) return;
    requestUpdateCheck(false);
  }

  function toast(text, ms) {
    var t = $('toast');
    if (!t) return;
    t.textContent = text;
    t.classList.add('show');
    if (state.toastTimer) clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(function () {
      state.toastTimer = 0;
      t.classList.remove('show');
    }, ms || 2000);
  }

  /* ============================================================
   * 快捷键
   * ============================================================ */
  function reloadDoc() {
    ipc({ type: 'reload' });
  }

  function onKeyDown(e) {
    if (e.isComposing || e.defaultPrevented) return;
    if (e.key === 'F5' && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      reloadDoc();
      return;
    }
    if (e.altKey) return;
    var mod = e.ctrlKey || e.metaKey;
    if (!mod) return;

    var key = e.key;
    var code = e.code || '';
    var lower = key.length === 1 ? key.toLowerCase() : key;

    if (key === '=' || key === '+' || code === 'Equal' || code === 'NumpadAdd') {
      e.preventDefault();
      applyFont(state.fontSize + 1, true);
      return;
    }
    if (key === '-' || key === '_' || code === 'Minus' || code === 'NumpadSubtract') {
      e.preventDefault();
      applyFont(state.fontSize - 1, true);
      return;
    }
    if (key === '0' || code === 'Digit0' || code === 'Numpad0') {
      e.preventDefault();
      applyFont(FONT_DEFAULT, true);
      return;
    }
    if (lower === 'o') {
      e.preventDefault();
      ipc({ type: 'open' });
      return;
    }
    if (lower === 'r') {
      e.preventDefault();
      reloadDoc();
      return;
    }
    if (lower === 'b') {
      e.preventDefault();
      toggleOutline();
      return;
    }
  }

  /* ============================================================
   * 事件绑定
   * ============================================================ */
  function bindEvents() {
    var on = function (id, evt, fn, opts) {
      var node = $(id);
      if (node) node.addEventListener(evt, fn, opts);
    };

    on('btn-collapse', 'click', function () { setOutlineCollapsed(true, true); });
    on('btn-expand', 'click', function () { setOutlineCollapsed(false, true); });
    on('btn-open', 'click', function () { ipc({ type: 'open' }); });
    on('welcome-open', 'click', function () { ipc({ type: 'open' }); });
    on('btn-reload', 'click', function () { reloadDoc(); });
    on('btn-theme', 'click', function () { cycleTheme(); });
    on('btn-font-dec', 'click', function () { applyFont(state.fontSize - 1, true); });
    on('btn-font-inc', 'click', function () { applyFont(state.fontSize + 1, true); });
    on('recent-clear', 'click', function () { clearRecent(); });
    on('check-update', 'click', function () { requestUpdateCheck(true); });
    on('update-restart', 'click', function () {
      setUpdateInline('正在重启并安装更新…');
      ipc({ type: 'install-update' });
    });
    on('update-later', 'click', function () {
      if (upd.readyVersion) { upd.skipped = upd.readyVersion; persistUpd(); }
      hideUpdatePill();
      setUpdateInline('');
    });
    on('update-download-link', 'click', function () {
      ipc({ type: 'open-url', url: upd.notesUrl || 'https://github.com/lhp9916/qingdu/releases/latest' });
    });
    var recentList = $('recent-list');
    if (recentList) {
      recentList.addEventListener('click', function (e) {
        var t = e.target;
        if (!t || !t.closest) return;
        var item = t.closest('.recent-item');
        if (item) openRecent(item.dataset.path);
      });
    }
    on('to-top', 'click', function () {
      state.spyLockUntil = 0;
      animateScrollTo(0, REDUCE_MOTION ? 0 : 380, function () { scheduleScrollUI(); });
    });

    var outlineScroller = $('outline-scroll');
    if (outlineScroller) {
      outlineScroller.addEventListener('click', function (e) {
        var target = e.target;
        if (!target || !target.closest) return;
        var a = target.closest('.outline-item');
        if (!a) return;
        e.preventDefault();
        scrollToHeading(a.dataset.id);
      });
    }

    var content = $('content');
    if (content) content.addEventListener('click', onContentClick);

    window.addEventListener('scroll', scheduleScrollUI, { passive: true });
    window.addEventListener('resize', scheduleScrollUI, { passive: true });
    window.addEventListener('load', scheduleScrollUI);
    window.addEventListener('wheel', function () { state.spyLockUntil = 0; stopScrollAnim(); }, { passive: true });
    window.addEventListener('mousemove', function (e) { if (e.clientY < 84) revealToolbar(); }, { passive: true });
    var toolbarEl = document.querySelector('.toolbar');
    if (toolbarEl) toolbarEl.addEventListener('focusin', revealToolbar);
    window.addEventListener('touchstart', function () { state.spyLockUntil = 0; }, { passive: true });
    window.addEventListener('keydown', onKeyDown);

    // 拖放
    window.addEventListener('dragenter', function (e) {
      if (!dragHasFiles(e)) return;
      e.preventDefault();
      state.dragDepth++;
      document.body.classList.add('drag-over');
    });
    window.addEventListener('dragover', function (e) {
      e.preventDefault();
      if (e.dataTransfer) {
        try { e.dataTransfer.dropEffect = 'copy'; } catch (err) {}
      }
      if (dragHasFiles(e)) document.body.classList.add('drag-over');
    });
    window.addEventListener('dragleave', function (e) {
      if (!dragHasFiles(e)) return;
      state.dragDepth = Math.max(0, state.dragDepth - 1);
      if (state.dragDepth === 0) document.body.classList.remove('drag-over');
    });
    window.addEventListener('drop', onDrop);

    if (darkMq) {
      var onScheme = function () {
        if (state.theme === 'auto') applyTheme('auto', false);
      };
      if (typeof darkMq.addEventListener === 'function') darkMq.addEventListener('change', onScheme);
      else if (typeof darkMq.addListener === 'function') darkMq.addListener(onScheme);
    }
  }

  /* ============================================================
   * 启动
   * ============================================================ */
  function boot() {
    var savedTheme = 'light';
    var savedFont = FONT_DEFAULT;
    var savedOutline = 'open';
    try {
      savedTheme = localStorage.getItem(STORE_THEME) || 'light';
      var f = parseInt(localStorage.getItem(STORE_FONT) || '', 10);
      if (isFinite(f)) savedFont = f;
      savedOutline = localStorage.getItem(STORE_OUTLINE) || 'open';
    } catch (err) {}

    bindEvents();
    applyTheme(savedTheme, false);
    applyFont(savedFont, false);
    setOutlineCollapsed(savedOutline === 'collapsed', false);

    // 接管 Rust 回调并消费排队中的早期消息
    window.__qingduHandle = function (msg) {
      try {
        var p = handleMessage(msg);
        if (p && typeof p.catch === 'function') {
          p.catch(function (err) { warn('[qingdu] message error', err); });
        }
      } catch (err) {
        warn('[qingdu] message error', err);
      }
    };
    if (typeof window.__qingduDrain === 'function') {
      var early = window.__qingduDrain() || [];
      for (var i = 0; i < early.length; i++) window.__qingduHandle(early[i]);
    }

    // 告诉 Rust 页面已就绪：若有当前文档会回推 {type:"current"}
    renderRecent();
    ipc({ type: 'ready' });

    // 若片刻后仍无文档，说明处于欢迎页：撤掉 booting 遮罩
    setTimeout(function () {
      if (!state.doc) document.body.classList.remove('booting');
    }, 320);

    scheduleScrollUI();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
