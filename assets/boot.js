/* 首帧前恢复主题与字号，避免闪烁；同时挂好 Rust 回调的早期队列。外部文件以便启用 CSP script-src 'self'。 */
(function () {
  try {
    var t = localStorage.getItem('qingdu.theme') || 'light';
    if (t !== 'light' && t !== 'dark' && t !== 'auto') t = 'light';
    var dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
    var eff = t === 'auto' ? (dark ? 'dark' : 'light') : t;
    document.documentElement.setAttribute('data-theme', eff);
    document.documentElement.style.colorScheme = eff;
    var f = parseInt(localStorage.getItem('qingdu.fontSize') || '', 10);
    if (f >= 12 && f <= 24) document.documentElement.style.setProperty('--reading-size', f + 'px');
  } catch (e) {}
  // Rust 端通过 window.__qingdu(msg) 回调；app.js 尚未就绪时先排队
  var queue = [];
  window.__qingdu = function (msg) {
    if (typeof window.__qingduHandle === 'function') {
      try { window.__qingduHandle(msg); } catch (e) { if (window.console) console.error(e); }
    } else {
      queue.push(msg);
    }
  };
  window.__qingduDrain = function () { return queue.splice(0, queue.length); };
})();
