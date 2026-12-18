# 清读 QingDu — UI/UX 审查（v0.1.1）

审查人：UI/UX 设计师 · 2026-12-18
审查对象：界面截图 `docs/shots/01–09`（浅色首屏/中段/代码/表格/脚注 + 深色 + 折叠态 + 欢迎页）、`assets/index.html` / `app.css` / `app.js`、`docs/PRD.md` §4.5。未改代码。

## 总评
整体已经是「可以安静读下去」的水准：860px 版心 + 1.75 行高很稳，标题层级有大小/字重/分隔线三重区分；大纲选中态（左侧 2px 蓝条 + 淡蓝药丸 + 加粗变蓝）指向明确，扫一眼就知道自己读到哪；代码块「语言标签 + 复制」结构和深色配色都拿得出手。下面的问题按 P0/P1/P2 排列，不涉及重做。

## P0（影响阅读 / 无障碍硬伤，建议下个版本修）

### P0-1 工具栏悬浮在正文列上方，滚动时盖住右上角文字
- 位置：`.toolbar`（`app.css:309`），`position: fixed; top:10px; right:14px`
- 现象：1180 宽窗口下正文内栏右缘在 x=1095，工具栏左缘约 x=896——水平重叠约 200px、垂直覆盖顶部 48px。行宽较长的正文/代码块向上滚过这段区域时，文字会被半透明毛玻璃盖住（`backdrop-filter: blur(10px)` 直接糊掉字）。
- 建议（任选其一，推荐 A+B）：
  - A. 向下滚动时自动隐藏工具栏（`window.scrollY` 增大 → `transform: translateY(-130%)`，向上滚或鼠标移到顶部 60px 内再出现），`transition: transform .2s ease`；
  - B. 去掉 `backdrop-filter`，改用实色 `background: var(--bg)` + 1px 边，并在 `#page` 顶部加一层 56px 高的渐隐遮罩，保证文字进入工具区前先淡出；
  - C. 窄窗口（< 1080）工具栏只保留图标，去掉「打开/浅色」文字，宽度可压到 ~170px。

### P0-2 工具栏默认态对比度不足（约 3.5:1）
- 位置：`.toolbar{opacity:.74}` + `.tb-btn{color:var(--fg-muted); font-size:12.5px}`
- 现象：浅色主题下 #59626e 再乘 74% 不透明度叠在白底，等效约 #848a93，对比度 ≈ 3.5:1，12.5px 小字低于 4.5:1；和正文 14.65:1 放在同一屏里会显得「按钮灰得看不清」。
- 建议：`.toolbar` 默认 `opacity: .9`，hover/focus-within 仍到 1；或 `.tb-btn{color:var(--fg-soft)}`（#3b4450，叠 0.9 后仍 >6:1）。深色主题当前没问题。

## P1（明显粗糙，建议本轮顺手改）

### P1-1 脚注区没有分隔线，与正文糊在一起（PRD AC-R16）
- 位置：`.content .footnote-definition`（`app.css:747`，`margin: .7em 0`，无上边框）
- 现象：截图 08 里脚注 1、2 直接跟着正文段落，字号只小 8%，没有分隔线也没有 1.5em 间距，第一眼像普通段落；蓝色 ↩ 孤零零挂在句尾，视觉重量反而比正文重。
- 建议：
  ```css
  .content p + .footnote-definition { margin-top: 1.8em; padding-top: 1.1em; border-top: 1px solid var(--border-soft); }
  .content .footnote-definition { margin: .55em 0; }
  .content .footnote-backref { color: var(--fg-faint); font-size: .85em; }
  .content .footnote-backref:hover { color: var(--accent); }
  ```
  顺便把标签数字做成 18px 定宽的小圆角徽标，两条脚注的正文就能对齐成一条竖线（现在 `flex` 里 label 宽度随数字增减抖动）。

### P1-2 代码块「复制」按钮不像按钮
- 位置：`.code-bar .copy-btn`（截图 06/09 右上角灰色「复制」）
- 现象：无边框无底色，和语言标签同字号同灰度，像个静态标签；`.code-bar` 33px 高，可点区域偏小，且已复制/失败只有文字变化，没有颜色反馈。
- 建议：默认 `padding: 3px 10px; border:1px solid var(--border); border-radius:6px; background: var(--bg); color: var(--fg-muted)`，hover 变 accent 边；`.copied` 用 `--ok` 色、`.failed` 用 `--err` 色加 1px 同色边；命中区高度 ≥ 24px。左侧语言标签改成等宽小写 + 2px 圆点（如 `● rust`）更有代码味。

### P1-3 欢迎页工具栏与主按钮重复
- 位置：`body:not(.has-doc)` 时 `.toolbar` 里仍显示「打开」
- 现象：欢迎页中央已经有最大的主 CTA「打开 Markdown 文件」，右上再来一个「打开」稀释焦点；且顶部主题/字号与欢迎页内容挤在同一水平带。
- 建议：`body:not(.has-doc) #btn-open { display:none; }`（reload/分隔线已经这么处理了），只留主题与字号；或者欢迎页整体隐藏工具栏，把主题/字号放到欢迎页右下角小浮条。

### P1-4 嵌套引用的视觉层次可以更干净
- 位置：`.content blockquote` / `blockquote blockquote`（截图 02）
- 现象：外层引用是 4px 蓝边 + 整块灰底 + 12px 圆角，内层是 3px 灰边 + 透明底——方向对了，但内层文字与外层正文只差色阶，缩进一多会显得「一块灰里挖了个洞」，而且外层`border-radius: 4px 12px 12px 4px` 让左边直角、右边圆角，和卡片语言略不统一。
- 建议：外层 `border-radius: 8px`（统一），`padding: .7em 1.1em`；内层 `border-left-width: 2px; border-left-color: var(--border); padding-left: .9em; color: var(--fg-soft); font-size: .96em`，让嵌套靠「缩进 + 变细的线 + 略小字号」区分，而不是靠改文字颜色。

## P2（打磨项）

1. **返回顶部按钮贴边**：截图 02/07 中圆形按钮离正文右缘只有 ~8px，长表格/代码块横向滚到最右时视觉上会和内容贴住。建议 `right: max(22px, calc((100vw - 860px) / 2 - 10px)); bottom: 22px`，让它落在版心外的空白里。
2. **欢迎页纵向重心偏上**：975 高窗口里内容从上 19% 排到 84%，底部留白偏多。`.welcome{min-height:100vh; display:flex; align-items:center}` 再整体上移 4–6vh，视觉更稳。
3. **表格单元格里 code chip 撑高行**：`td code` 沿用 `.16em .42em` 内边距，表格行高 41px 偏松。加 `.content td code, .content th code { padding: .08em .32em; font-size: .86em; }`。
4. **h2 底边线与紧跟的 `<hr>` 双线**：截图 08 里「九、分隔线与收尾」下面两条平行细线相隔 ~40px，像排版事故（内容使然，但可缓解）：`.content h2 + hr { margin-top: -.3em; border-top-color: var(--border-soft); }` 或 `h2 + hr { display:none }` 更激进。
5. **折叠态浮钮与工具栏不齐**：`#btn-expand`（30px，顶距 10）与 `.toolbar`（约 36px，顶距 10）高度差半档。统一成 `height: 32px`、圆角 999、阴影 `--shadow-sm`，左上右上形成一条水平线。
6. **任务列表 checkbox**：原生复选框 13px 略小、未选中态很淡。`.content li.task-item input{ width:15px; height:15px; transform: translateY(1px); }`，已完成项文字保持 `--fg`，不要用删除线（当前无删除线，OK）。
7. **浅色代码块底色**：#f6f8fa 与纯白底只差 2% 亮度（截图 06），主要靠边框撑住。可略加深到 `#f3f5f9`，与行内 code 的底色区分开（行内 code 保持 #f6f8fa）。

## 做得对、建议保持不动的
- 860px 版心 + 16px/1.75 行高 + 0.92em 段距 —— 长时间读不累，别为了「看着满」加宽。
- 标题体系：h1 2em / h2 1.55em + 下分隔线 / h3 1.3em / h4 1.13em，层级一眼分清；h5/h6 同号靠颜色字重区分也成立。
- 大纲：264px、选中态左蓝条 + 淡蓝药丸、六/五级缩进仍不换行、底部 Ctrl B 提示——信息密度刚好。
- 欢迎页：蓝色主按钮 + 2×3 快捷键网格 + 拖入提示，三秒能看懂怎么开始。
- 深色主题：#12141a 底 / #d7dde7 字 / 代码块 #171a22，不刺眼且层次清楚，保持。
- 顶部 3px 进度条、3px 顶边以内不打扰阅读，保留。
- 应用图标（蓝底白书 + 渐变）与欢迎页 logo、favicon 一致，已修好任务栏/标题栏显示。

## 建议补充截图
后续迭代建议固定补这几张：代码块浅/深、表格、脚注、800px 窄窗、超长标题（大纲省略）、big.md 中段滚动位。本次审查已把 06–09 四张补进 `docs/shots/`。

---

## 修复状态（v0.1.2，2026-12-18）

| 项 | 状态 | 实现要点 / 实测 |
|---|---|---|
| P0-1 工具栏挡正文 | ✅ 已修 | 去掉毛玻璃改实色底 + 1px 边框；向下滚动收起（`body.toolbar-hidden .toolbar` → `translateY(-140%)`），向上滚/回到顶部/鼠标进入顶部 84px/键盘聚焦工具栏时恢复。实测：下滚 700 隐藏、上滚 600 恢复、下滚 900 隐藏、顶部 mousemove 恢复 |
| P0-2 工具栏对比度 | ✅ 已修 | `.toolbar{opacity:.92}` + `.tb-btn{color:var(--fg-soft)}`，实际合成对比度 **7.79:1**（原 3.48:1） |
| P1-1 脚注分隔线 | ✅ 已修 | `.content p + .footnote-definition` 加 `border-top:1px`、`margin-top:1.8em`、`padding-top:1.1em`；标签 `min-width:1.25em`；↩ 改 `--fg-faint` / 0.85em，hover 变蓝 |
| P1-2 复制按钮 | ✅ 已修 | 1px 边框胶囊 + 白底，`min-height:24px`，hover 变 accent 边，copied/failed 分别用 `--ok`/`--err` 上边与字色；语言标签前加 6px 圆点 |
| P1-3 欢迎页重复「打开」 | ✅ 已修 | `body:not(.has-doc) #btn-open{display:none}`；欢迎页工具栏宽度 149px（只剩主题 + 字号） |
| P1-4 嵌套引用 | ✅ 已修 | 外层圆角统一 8px；内层 2px `--border` 边 + 0.9em padding + 0.95em 字号 + `--fg-soft` |
| P2-1 返回顶部贴边 | ⚠️ 反向修正 | 按公式 `(100vw-860)/2-10` 实测会把按钮推入正文列（侧栏占 264px 后右侧留白仅 28px），改为 `right:22px; bottom:22px`，落在内栏之外（内栏右缘 1094，按钮 1105–1147） |
| P2-2 欢迎页纵向重心 | — 原状已居中 | flex 居中已成立，不动 |
| P2-3 表格 code chip | ✅ 已修 | `th/td code{padding:.08em .32em; font-size:.86em}` |
| P2-4 h2 与 hr 双线 | ✅ 已缓和 | `.content h2 + hr{margin-top:.3em}` |
| P2-5 折叠钮高度 | ✅ 已修 | `#btn-expand` 30→32px，与工具栏对齐 |
| P2-6 任务列表 checkbox | ✅ 已修 | `0.95em` + `translateY(1px)` |
| P2-7 浅色代码块底色 | — 保留 | 保持 #f6f8fa（与行内 code 同底、靠 1px 边框区分），未改，避免影响已验收的高亮对比度 |

回归：`tests/qa_live.py` 55/55 PASS（v0.1.2 构建 2,825,728 字节，demo.md 渲染 7.7ms）；截图 01–09 已按新界面重拍。
