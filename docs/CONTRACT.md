# 清读 QingDu — 开发契约 (v1)

Rust + tao + wry (WebView2) 的本地 Markdown 阅读器。左侧大纲、Typora 级排版、轻量快速。
项目根：`qingdu/`。可执行名：`qingdu`。

## 分工与文件归属
- 后端 (@bot-bf1fe7)：`qingdu/Cargo.toml`、`qingdu/src/**`。不要改 `qingdu/assets/**`。
- 前端 (@bot-db0e80)：`qingdu/assets/index.html`、`app.css`、`app.js`。不要改 `qingdu/src/**`。
- 测试 (@bot-cf7112)：`qingdu/tests/**`、`qingdu/docs/QA.md`。不要改 src/assets（发现 bug 报给对应 owner）。
- 产品 (@bot-3e5940)：`qingdu/docs/PRD.md`（验收标准 + v1 取舍）。
- 契约变更必须由 lead 改本文件。

## 构建环境
- Windows，Git Bash。cargo 在 `$HOME/.cargo/bin`，需 `export PATH="$HOME/.cargo/bin:$PATH"`。
- 工具链：stable-x86_64-pc-windows-gnu。C 编译器不可依赖 → syntect 必须用 `regex-fancy`，禁止 onig。
- 依赖已确认可拉取：tao 0.38 / wry 0.58 / pulldown-cmark / syntect / notify / rfd / serde / serde_json。

## 运行
`qingdu [file.md]` 打开窗口；无参数显示欢迎页（可 Ctrl+O 打开，或把 .md 拖进窗口）。
窗口标题 `清读 · <文件名>`（无文件时 `清读`），初始 1180x780，最小 720x480。

## 自定义协议（wry custom protocol，scheme = `qingdu`）
Windows 下页面地址为 `http://qingdu.localhost/`。Rust 端一个 handler 处理全部路由，返回 `http::Response<Vec<u8>>`：

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/` | 返回 `assets/index.html`（include_str!） |
| GET | `/assets/app.css` | CSS，Content-Type text/css |
| GET | `/assets/app.js` | JS，Content-Type application/javascript |
| GET | `/api/current` | 当前文档 JSON，见下 |
| GET | `/api/result/<reqId>` | 取走某次 render 的结果 JSON（取后即删） |
| GET | `/api/syntax.css?mode=light\|dark` | syntect 生成的高亮 CSS（text/css），按 mode 缓存 |
| GET | `/local?path=<urlencoded 绝对路径>` | 读取本地图片等资源（仅图片扩展名，带正确 Content-Type）；越权/不存在返回 404 |
| GET | `/welcome` | 无文件时的欢迎页内容（可内联在 index.html，若如此可 404） |

页面可正常 `fetch('/api/...')` 与 `fetch('/local?...')`。

## 文档 JSON（/api/current、/api/result/:id 同构）
```json
{
  "path": "D:\\docs\\a.md",        // 绝对路径；文件选择器的临时文档可为 null
  "name": "a.md",
  "html": "<h1 id="h-1">...</h1>...",
  "outline": [{"level": 1, "id": "h-1", "text": "标题纯文本"}],
  "stats": {"words": 1234, "minutes": 5, "bytes": 4567},
  "ms": 2.3,                          // Rust 渲染耗时（毫秒，一位小数）
  "mtime": 1734500000,
  "syntax": {"light": "...", "dark": "..."}   // 可选，若内联；默认不内联，走 /api/syntax.css
}
```
- HTML 由 Rust 用 pulldown-cmark 生成（GFM：表格、删除线、任务列表、脚注）。
- 每个 heading 带 `id="h-N"`（N 从 1 递增），outline 用同一个 id。
- 相对路径图片：按 md 文件所在目录解析为绝对路径，src 重写为 `/local?path=<encodeURIComponent(绝对路径)>`；无法解析时保留原样。
- 代码块由 Rust 用 syntect 高亮，输出结构：
  ```html
  <div class="code-block" data-lang="rust"><div class="code-bar"><span class="code-lang">rust</span><button class="copy-btn" type="button">复制</button></div><pre class="syntax"><code>...classed spans...</code></pre></div>
  ```
  高亮使用 syntect ClassedHTMLGenerator + ClassStyle::Spaced，配色来自 `/api/syntax.css`。
- 任务列表输出 `<li class="task-item"><input type="checkbox" disabled [checked]> ... `。
- 脚注、表格、blockquote、hr 用标准标签；表格外包 `<div class="table-wrap">`。

## IPC（JS → Rust）
`window.ipc.postMessage(JSON.stringify(msg))`。Rust 用 `with_ipc_handler` 接收，处理完通过
`evaluate_script("window.__qingdu && window.__qingdu(...)")` 通知页面。

| msg.type | 字段 | Rust 行为 | 回调到页面 |
|---|---|---|---|
| `ready` | | 若当前有文档则通知 | `__qingdu({type:"current"})` |
| `open` | | 弹原生打开对话框（md/markdown/txt）；选中则加载、监听、标题更新 | 取消→`{type:"noop"}`；选中→`{type:"current"}` |
| `reload` | | 重新读取当前文件并渲染 | `{type:"current"}` |
| `render` | `reqId`, `text`, `baseDir?` | 渲染内存文本（拖入文件/示例），结果存入 slot | `{type:"render-done", reqId}` |
| `set-title` | `name` | 更新窗口标题为 `清读 · name` | 无 |
| `close`?` quit` | | 退出（可选） | |

页面收到 `{type:"current"}` 后 fetch `/api/current`，收到 `{type:"render-done"}` 后 fetch `/api/result/<reqId>`。
文件变更监听：Rust 用 notify 监听当前文件（去抖 250ms），变化后重渲染并主动推 `{type:"current"}`。

## 前端行为约定（v1 必须）
1. 左侧大纲栏 264px：显示 outline（按 level 缩进），滚动时高亮当前章节（scroll-spy），点击平滑滚动到标题；空文档隐藏/显示空态。可折叠（按钮 + Ctrl+B）。
2. 顶部细进度条 + 右下返回顶部按钮。
3. 主题：浅色（默认，Typora Github 风）/深色/`auto` 跟随系统；按钮切换，localStorage 记忆；切换时同步替换 `/api/syntax.css?mode=` 注入的样式。
4. 字号调节 Ctrl+= / Ctrl+- / Ctrl+0，localStorage 记忆；Ctrl+O 打开；Ctrl+R 重载。
5. 代码块复制按钮（点击后变"已复制" 1.2s，失败降级）。
6. 拖放 .md 到窗口：读取文本，发 `render` IPC（baseDir 留空）。
7. 欢迎页：无文档时展示产品名、快捷键提示、打开按钮。
8. 排版达到 Typora 阅读感：正文最大宽 ~860px 居中，行高 1.7+，中文优先字体栈，标题层级清晰、表格斑马纹、引用/代码块/图片圆角与留白讲究、深浅两套配色都有对比度。

## 验收（QA 按此打分）
- `cargo build --release` 成功，0 error；二进制启动正常。
- 打开仓库自带 `qingdu/samples/demo.md`（覆盖所有 Markdown 元素）渲染正确，大纲条目数与标题数一致。
- 生成的 1MB 大文档（`qingdu/samples/big.md`，测试脚本生成）渲染耗时 < 100ms（看返回的 ms，不含首帧绘制），界面可滚动不卡死。
- 快捷键、主题、大纲滚动高亮、复制按钮、文件变更自动刷新 均实测可用。
- 二进制 release 体积记录在 QA.md（目标 ≤ 15MB）。
