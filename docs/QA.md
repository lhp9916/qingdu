# 清读 QingDu — QA 实测报告（v1）

> 测试人：测试工程师（@bot-cf7112，因订阅到期中断后由 lead 接手完成）
> 测试时间：2026-12-18 15:00–15:50（UTC+8）
> 被测构建：`qingdu/target/release/qingdu.exe`，2,761,728 字节，sha256 前缀 `23a1961dd4eb58b2`，`cargo build --release` 0 warning
> 结论行：**v1 验收：FAIL（2 项硬门槛未过 / 若干项缺端到端实测）；质量分：B；未过项：AC-P8、AC-P3/P4/P5/P9/P10 未测、AC-R4(h5→h6)、AC-R25/R32/R36/R38/R40 未测**

## 1. 环境与口径
- Windows 11 x64，12 逻辑核，工具链 `stable-x86_64-pc-windows-gnu` + `rust-lld`（`qingdu/.cargo/config.toml`），系统 WebView2 Runtime 159.0.4402.55。
- 所有交互测试驱动真实窗口（WebView2 + `--remote-debugging-port=9455`），脚本：`qingdu/tests/qa_live.py`，原始结果：`qingdu/target/qa_live_results.json`（55/55 PASS），截图：`qingdu/docs/shots/`。
- 渲染耗时取 `--bench <file>` 输出的 `ms`（Rust 解析+高亮+大纲+HTML，等价于界面拿到的 `/api/current` 的 `ms`，单次进程冷启、每次新进程），并交叉核对了界面内 `/api/current` 返回的 `ms`。
- 被测样本：`samples/demo.md`（5,532 字节，25 个标题，7 个代码块，3 张表含 5 列×6 行宽表）、`samples/big.md`（1,021,710 字节，382 个标题，802 个代码块含 1 个 2050 行超大块）。

## 2. 本轮由 lead 修复并复测通过的缺陷
| # | 问题 | 修复 | 复测 |
|---|---|---|---|
| 1 | 单 exe 依赖 `WebView2Loader.dll`（单独拷贝报错） | 用 vendor 的 `webview2-com-sys` 在 gnu 下也静态链接 WebView2LoaderStatic.lib（rust-lld 可直接读 MSVC 归档），在 `src/main.rs` 提供 `__security_cookie/__security_check_cookie/_Init_thread_*/operator new/delete/nothrow` 6 个 CRT 符号 | 只拷 exe 到空目录可启动、可加载、标题正常 |
| 2 | demo 冷渲染 285ms（syntect 正则懒编译） | `render::warmup()` 改用各语言 kitchen-sink 样本触发正则编译 | 冷渲染 7.3–8.4ms（≤10ms） |
| 3 | big.md 渲染 1.1–1.3s、2050 行块未降级 | 大文档（代码总量 >24k 字符）启用 40ms 高亮预算 + 单块 >8k 字符降级为纯文本，保留 `.code-block`/语言名/复制按钮 | 60.9–67.9ms，5/5 <100ms |
| 4 | 脚注无回链、demo 的 `[qingdu]:` 引用定义漏进脚注正文 | render.rs 在 `</div>` 前输出 `.footnote-backref ↩ → #fnref-name`；demo.md 修正引用定义位置并补 5 列×6 行宽表 | C-06/C-11/C-12 通过 |
| 5 | 复制按钮走 `navigator.clipboard` 在 WebView2 弹权限框、按钮卡死 | 先同步 `execCommand('copy')`，失败才异步降级 Clipboard API 且 400ms 超时上限 | 按钮 已复制→1.2s 后恢复复制、连点 3 次不报错；PowerShell `Get-Clipboard` 与代码块 340 字符逐字符一致 |
| 6 | 代码高亮 token 对比度不足（浅色 62.5%、最低 2.73；深色 77.8%） | `syntax_css()` 对每个 `color:#rrggbb` 按代码块底色向黑/白混合到对比度 ≥4.6，保持色相 | 浅色 8 类 token 100% ≥4.5、最低 4.63；深色 9 类 100%、最低 4.84 |
| 7 | 文档末尾提前高亮最后一项（atBottom 特例）/ 大纲点击滚动 1.1s / 末标题滚不到顶部 | 去掉 atBottom 特例；rAF 自绘 420ms 缓动滚动（to-top 380ms）；`.content::after` 52vh 尾部留白 | scroll-spy 70 次全对；点击 382–405ms 到位、标题距顶 24px；to-top 600ms 内回 0 |
| 8 | 标题字号/间距、字号基准、to-top 阈值与 PRD 不一致 | 基准 17→16px、上限 26→24px、h2 1.55/h3 1.3/h4 1.13/h5 1/h6 1em、SPY_OFFSET 80、to-top 阈值 400px、`minutes=round(words/400)` | S-04/06/07/08、F-01/02、P-02、K-03 通过 |
| 9 | 0 字节/未变化保存会闪空/重渲染 | `AppState.last_bytes` + `refresh_from_disk()`：空读/字节未变不重渲染，保留上次内容；显式 Ctrl+R 始终回推当前文档 | R-01/02/03/04 通过 |

## 3. 构建与可运行性（AC-B）
| ID | 结果 | 实测 / 证据 |
|---|---|---|
| AC-B1 | PASS | release 构建成功，**0 warning**（`touch src/main.rs && cargo build --release 2>&1 | grep -c -i warning` → 0） |
| AC-B2 | PASS（目标未达） | `qingdu demo.md` 窗口标题 `清读 · demo.md`、正文可见；进程启动到 CDP page 就绪 1.73s（big.md，含 warmup 与 WebView2 初始化；非严格首帧口径） |
| AC-B3 | PASS | 无参启动：`document.title=清读`，欢迎页 flex 显示，含产品名「清读 QINGDU」、定位语、「打开 Markdown 文件」按钮、6 条快捷键提示；截图 `docs/shots/05-welcome.png` |
| AC-B4 | 未测 | 未做断网抓包；源码中无 CDN/外部脚本引用，demo 的 http 图片属用户内容 |
| AC-B5 | 部分 | 全流程 55 项交互后无 JS 报错/未捕获 Promise（E-01）；无 Rust panic 迹象；退出码未逐次记录 |
| AC-B6 | 未测 | 未自动化验证关窗后 2s 内退出与残留进程（手动结束进程） |

## 4. 性能（AC-P）
- `demo.md` 5 次 `ms`：8.4 / 7.8 / 7.6 / 7.6 / 7.6 → 中位 **7.6ms**，最差 8.4ms（门槛 ≤10 PASS；目标 ≤5 未达）。界面实测 `/api/current.ms` 7.8。
- `big.md` 5 次 `ms`：62.4 / 64.6 / 67.9 / 63.1 / 60.9 → 中位 **63.1ms**，最差 67.9ms（门槛 5/5 <100 PASS；目标中位 ≤50 未达）。界面实测 `/api/current.ms` 64.5，DOM 标题 382、大纲 382、802 个代码块全部有复制按钮，其中 73 个块做了高亮（预算内），超大块降级为纯文本。
- AC-P6 自动刷新：外部写入 → 新内容可见 **288.6ms**（含 250ms 去抖；门槛 ≤600 PASS，目标 ≤400 PASS）；滚动位置 900→900 保持；大纲 25→26 同步。
- AC-P7 交互：大纲点击到位 405/382ms（门槛 ≤600 PASS）；主题切换整页换色后滚动位置保持；字号 ±1px 即时生效。
- **AC-P8 内存：FAIL** — 打开 big.md 稳定后 `qingdu.exe` 工作集 **213.5MB**（私有 194.5MB），门槛 ≤50MB；demo.md 约 158MB。注：测试时开启 `--remote-debugging-port`，但量级远超门槛，需后端排查（WebView2 宿主进程内加载 / syntect 数据 / 大 HTML 字符串）。
- AC-P3（1MB 首屏 ≤2.0s）、AC-P4（冷启动 ≤800ms/500ms）、AC-P5（滚动帧间隔）、AC-P9（空闲 CPU）、AC-P10（50 次重载内存增长）：**本次未实测**（无录屏/性能计数器脚本）。
- AC-P11 超大代码块降级：PASS（见上）。

## 5. 体积（AC-S）
| ID | 结果 | 实测 |
|---|---|---|
| AC-S1 | PASS（达目标） | `target/release/qingdu.exe` = **2,761,728 字节（2.63MB）** ≤15MB，也 ≤8MB |
| AC-S2 | PASS | 单 exe、不随附任何 DLL/运行时（`target/release` 下无 `.dll`）；空目录只放 exe 可直接运行 |
| AC-S3 | PASS（达目标） | `index.html + app.css + app.js` 未压缩合计 **64,752 字节（63.2KB）** ≤150KB 且 ≤80KB |
| AC-S4 | PASS（部分） | 无 CDN/网络字体/外部脚本；本地图片 1 张 8KB；demo 内 example.com 图片为用户内容 |
| AC-S5 | 未测 | 未做 `%APPDATA%/%TEMP%` 前后对比 |

## 6. 阅读体验（AC-R，自动化 55 项全过，逐项见第 9 节）
- 版式：正文栏 860px 居中（页面左右余量 286.8 / 22.8+…收口在滚动条）；宽 1180 窗口、DPR 1.25 口径；行高 28px/16px = **1.75**；段距 14.72px（0.92em）；表格行高 1.46；代码行高 1.62。
- 标题：2.0 / 1.55 / 1.3 / 1.13 / 1.0 / 1.0 em，相邻字号比 1.29 / 1.192 / 1.15 / 1.13（h1→h5）；⚠️ h5→h6 比 1.0 不满足「相邻两级 ≥12%」——PRD 同时要求 h5/h6 同为 1em，条款自相矛盾，实现取「h5/h6 均 1em，h6 用次级色+600 字重区分」。
- 对比度（相对代码块/页面底色）：浅色 正文 14.65、次要 6.18、链接 5.19、引用 7.56、代码正文 13.76、token 最低 4.63（100% ≥4.5）；深色 正文 13.49、次要 6.56、代码正文 12.74、token 最低 4.84（100% ≥4.5）；深色底 #12141a、正文 #d7dde7（非纯黑纯白）。
- 大纲：宽 264px、缩进 10/24/38/52/66/80px（步进 14px）、单行省略 + title、无横向滚动；条目数=标题数=25、id `h-1..h-25` 一一对应、纯文本；scroll-spy 在 25 个标题上下边界（79/81px）×2 + 20 个随机滚动位置共 **70/70** 与公式一致；点击 4 个代表条目全部落位 24px 左右（16–40px 内）；Ctrl+B 折叠后 `.page` margin-left 0、正文在全宽中居中、滚动位置不变、左上出现展开按钮。
- 主题：浅→深→自动→浅 循环；data-theme/配色/syntax css/localStorage 同步；切换前后 scrollTop 不变；dark 底色非纯黑。auto 跟随系统变化（R25）未自动化验证。
- 字号：Ctrl+= 16→17 → Ctrl+0 回 16；下限 12 / 上限 24 截断正常；栏宽保持 860；localStorage 记忆。FOUC（R24）未逐帧验证（`<head>` 内同步脚本）。
- 滚动辅助：进度条 scaleX(0)=0、50% 处 0.5001 vs 0.50005；返回顶部 >400px 出现、<400 隐藏、点击后 ≤600ms 内归零（实测 0）；未劫持滚轮。
- 复制：`.copy-btn` 7 个，已复制→1200ms→复制；剪贴板文本 340 字符与代码块完全一致；连点 3 次稳定。
- 自动刷新：见 AC-P6 与第 2 节 #9（touch 不重渲染保留 DOM 身份、0 字节保留旧内容、恢复后回到 25 条大纲）。
- 统计：400 个汉字 → 页脚「400 字 / 约 1 分钟 / 1.2 KB」。
- 异常输入（渲染层）：`tests/fixtures` 12 个样本 `--bench` 全部退出码 0、无 panic：空文件 0.0ms、仅 BOM 0.1ms、未闭合围栏 0.4ms、1MB 单行 4.0ms、40 层嵌套 0.1ms、GBK 0.1ms、含 NUL 二进制 0.1ms 等。缺失文件：`--bench` 报错退出 1，界面走「打不开就不载入」路径；无权限文件在本机以管理员/属主可读，未构造成功拒绝场景。
- 渲染正确性 AC-C 1–13 项全部核对通过（DOM 判据见第 9 节 C-01…C-17），页面控制台 0 报错。

## 7. 未覆盖 / 建议后续
1. **内存（AC-P8）**：主进程 213.5MB，明显超门槛，优先排查。
2. 端到端性能口径（首屏、冷启动、滚动帧、空闲 CPU、重载 50 次增长）需要录屏/性能计数器补测。
3. AC-R25 auto 跟随系统、AC-R32 正文选中复制、AC-R36 100ms 连存 5 次、AC-R38 空文档界面空态、AC-R40 纯键盘 Tab 焦点、AC-B4 断网抓包、AC-B6 退出码。
4. syntect 用 fancy-regex 冷启 warmup 约 1s（40 种语言 kitchen-sink），换来首文档 8ms；若嫌启动慢可只预热常用 10 种语言。
5. big.md 高亮预算 40ms 会让高亮块数在 60–105 之间浮动（每次略有差异），属设计内。
6. demo.md 的 0.8px 边框为 1px CSS 在 DPR 1.25 下的计算值（Chrome 像素取整），非样式缺失。

## 8. 质量分计算（已测且带目标的条目）
达目标：AC-B1(0 warning)、AC-P6(288.6≤400)、AC-P11、AC-S1(2.63MB≤8MB)、AC-S3(63.2KB≤80KB)、AC-S4、AC-R1/R2/R3/R5/R6/R7/R8/R9/R10/R11/R12/R13/R14/R15/R16/R17/R18/R19/R20/R21/R22/R23/R26/R27/R28/R29/R30/R31/R33/R34/R35/R37；未达目标：AC-P1(7.6>5)、AC-P2(63.1>50)、AC-B2(1.73>1.5，口径偏严)；未测：AC-P3/P4/P5/P8/P9/P10、AC-B4/B6、AC-S5、AC-R24/R25/R32/R36/R38/R39(界面层)/R40。已测带目标 42 项中达标 39 项（≈93%）。按 PRD 规则门槛未全过即判 **FAIL**；因仍有 12 项缺口径，质量分保守记 **B**（补齐实测后预计可达 A）。

## 9. 自动化明细（qa_live.py，55/55 PASS，构建 23a1961d）
- 渲染 C-01…C-17：窗口 1180×780 与 `has-doc`；h1–h6 数量 1/9/12/1/1/1；id h-1…h-25 连续；大纲 25 条且 id/level 对应、纯文本；3 张表含 6 行×5 列宽表、对齐 left/center/right 齐全；任务列表 5 项全部 disabled、3 项 checked；7 个代码块均有 pre/复制按钮、483 个 token span；语言 rust/js/python/bash/json + 2 个降级 label；脚注 2 引用/2 定义/2 回链 `#fnref-size`、`#fnref-perf`；本地图 320px 正常、远程图标 `.img-broken` 且有 alt；hr=2、blockquote=4（嵌套 1）、del=2、kbd=2；无 `**`/围栏/`[^` 泄漏；外链与自动链接均在。
- 版式 S-01…S-16：860px 居中、侧栏 264、缩进 14px 步进、16px/1.75/0.92em、字体栈含 Microsoft YaHei/Cascadia、标题字号与间距、h1/h2 下边线、两套主题对比度与 token、表格斑马纹与内边距、代码块圆角 10px 内边距 14/16、引用 4px 边框与嵌套区分、图片圆角 12px、行内代码样式。
- 交互 O/T/F/P/K/R/E：scroll-spy 70/70、大纲点击 4 例、Ctrl+B 折叠/展开、主题三态循环+深色对比度、字号缩放与边界、进度条、返回顶部、复制与剪贴板比对、统计 400 字=1 分钟、自动刷新 288.6ms/touch/0 字节/恢复、JS 错误 0。


---

## 10. v0.1.4 内存问题复盘（2026-12-19）

**现象**：v0.1.3 实测主进程常驻内存异常偏高（欢迎页 296MB / demo 296MB / big.md 416MB 工作集），远高于 Rust 原生程序应有的量级。

**根因**：syntect 的 `default-fancy`（fancy-regex）后端。启动预热 40+ 种语言的语法时，每个正则都被编译成体积很大的回溯引擎对象；`qingdu --memprobe` 逐语言打点显示私有内存从 2.0MB 一路涨到 280.6MB（TypeScript +88MB、TSX +53MB、JS +18MB、Rust +14MB、C++ +16MB、Markdown +15MB、Python +11MB）。也就是说不是文档数据、不是 WebView2，而是高亮器的正则编译常驻内存。

**修复**：
1. syntect 后端从 `regex-fancy` 切到 `regex-onig`（Oniguruma C 库，经 cc 编译：本地 gnu 用 gcc、CI msvc 用 cl 均验证通过）；旧后端注释里“需要全局作用域锁、并行不缩放”的限制随之消失。
2. `WARM_LANGS` 从 45 个精简为 14 个核心语言（rust / js / javascript / python / py / bash / sh / shell / zsh / json / html / css / ts / typescript），其余（TSX、C/C++、Java、Go、SQL、YAML、TOML、Markdown、Dockerfile、INI、PHP、Ruby、Swift、Dart…）首次用到时懒编译。
3. `HL_BUDGET_MS` 40 → 32，给 1MB 文档留出更稳健的 100ms 余量。
4. 新增隐藏诊断项 `qingdu --memprobe`（逐阶段/逐语言打印 WS 与 Private）。

**复测数据（v0.1.4，exe 2,303,488 字节 / 2.20MB）**：

| 指标 | v0.1.3 | v0.1.4 |
|---|---|---|
| 预热后进程内存 | WS 283.5MB / Priv 280.6MB | **WS 20.6MB / Priv 15.1MB** |
| 主进程 · 欢迎页 | — | **WS 44.7MB / Priv 23.5MB** |
| 主进程 · demo.md | WS 296.4MB / Priv 282.7MB | **WS 45.2MB / Priv 25.0MB** |
| 主进程 · big.md | WS 415.6MB / Priv 404.3MB | **WS 54.1MB / Priv 33.5MB** |
| demo.md 渲染 ms（5 次） | 7.9–10.5 | **3.2 / 2.8 / 3.1 / 2.9 / 2.7（中位 2.9，达 ≤5ms 目标）** |
| big.md 渲染 ms（5 次） | 62.8–66.6 | **56.0 / 51.9 / 52.1 / 52.0 / 51.6（中位 52.0，<100 过，距 ≤50 目标差 2ms）** |
| 回归 qa_live.py | 55/55 | **55/55** |
| token 对比度 | 浅 4.92 / 深 4.80，100% ≥4.5 | 同左（未受后端切换影响） |

**AC-P8 重新判定**：主进程工作集门槛 ≤50MB —— 欢迎页 44.7MB、demo.md 45.2MB **通过**；big.md 54.1MB 仍超出 4.1MB（目标 ≤30MB 未达）。WebView2 运行时子进程（6 个，Edge 内核固有）合计欢迎页 335.7MB / demo 369.5MB / big 514.1MB，整组 total 380.4 / 414.8 / 568.2MB，仍超“整组 ≤250MB”门槛——这部分取决于系统 WebView2 Runtime 版本，应用侧可调空间有限。big.md 因 32ms 高亮预算，每次高亮块数在 554–666 / 802 间浮动（设计内）。

**结论行（v0.1.4）**：内存异常主因已定位并修复（主进程 −85%）；AC-P8 主进程项从 4 项全 FAIL 变为 demo 通过、big 仍超 4.1MB；其余回归项与 v0.1.3 持平。


---

## 11. v0.1.5 最近打开（历史记录）验证（2026-12-19）

- 规格：最多记录 **20 条**（MRU 去重，路径大小写不敏感，存 localStorage `qingdu.recent`，不新增用户目录文件）；欢迎页「最近打开」卡片显示全部记录（超出 232px 高度后内部滚动），每条含文件名 + 路径 + 相对时间（刚刚 / N 分钟前 / 今天 HH:MM / 昨天 HH:MM / 月-日），支持单击重开、悬停 × 移除、清空记录。
- 新增 IPC `open-path`（Rust 读取并切换当前文档、重启监听、更新标题；失败回推 `open-failed` 让前端移除该条并 toast）。
- 实测（CDP）：启动 demo.md → 记录 1 条；`open-path second.md` → 当前切换到 second.md，记录顺序 [second.md, demo.md]；打开不存在路径 → toast「文件不存在或无法打开：missing.md」，不产生脏记录；无参重启后欢迎页显示 2 条并可点击重开（截图 `docs/shots/12-welcome-recent.png`）；注入 22 条后刷新 → 渲染 20 行、「共 20 条」；点「清空记录」→ 列表隐藏、localStorage 清空。
- 回归：`tests/qa_live.py` 55/55 PASS；构建 2,313,216 字节（2.21MB）。


---

## 12. v0.1.6 自动更新验证（2026-12-19）

**设计**：启动不阻塞（窗口先出，JS 收到 app-info 后 `setTimeout` 3 秒才发 `check-update`，后台线程做网络）；检查 `releases/latest/download/update.json`（带 Ed25519 签名的信封：`{v,payload(base64),sig(hex)}`，公钥内置于程序，CI 用 Secret `UPDATE_SIGNING_KEY` 签名）；候选前缀顺序 = 环境变量 `QINGDU_UPDATE_MIRROR` → 上次成功的镜像（localStorage 记忆）→ 直连 GitHub → `ghfast.top` / `gh-proxy.com` / `ghproxy.net`；单次连接超时 4s；自动检查 24h 内最多一次（localStorage `qingdu.update`），已选「稍后」的版本不再自动提示；仅安装版（exe 旁有 `unins000.exe`）自动下载安装，便携版只显示「发现新版本 / 去下载」（走系统浏览器打开 GitHub Release 页）。下载流式写 `%TEMP%\qingdu-update\` 并校验大小 + SHA-256；就绪后右下角提示条「vX 已下载好 [重启更新] [稍后]」，点重启更新由临时 PowerShell（UTF-8 BOM，兼容中文路径）等本进程退出后静默运行 `/VERYSILENT /SUPPRESSMSUBOXES(拼写以代码为准) /NORESTART /CURRENTUSER /CLOSEAPPLICATIONS /DIR=<当前目录>` 并重新启动。

**本地验证（本地 HTTP 源 + 同一签名密钥 + 假安装包）**：
- 正常流程 `--update-probe`：checking → found(v0.1.7, autoInstall=true) → downloading → **ready**；下载文件与源逐字节一致（184,320 字节），再次检查走「已下载且校验通过则复用」，直接 ready。
- 篡改签名 → `update-error: 更新清单签名校验失败`；篡改 SHA-256（重新签名）→ 各候选均校验失败后报校验错误；版本相同（0.1.5/0.1.6）→ `update-none`；非安装版 → `update-found autoInstall=false`（不下载）。
- 界面（CDP 驱动真实 WebView2，env 指向本地 update.json）：欢迎页底部显示 `v0.1.6 · 检查更新`；启动约 3 秒后自动检查并显示右下角提示条「v0.1.7 已下载好」；点「稍后」→ 提示条隐藏、`qingdu.update.skipped=0.1.7`；点「检查更新」→ 行内显示「v0.1.7 已就绪」并再次弹出提示条；全程 JS 报错 0。截图 `screenshots/07-update-pill.png`。
- 安装脚本机制（等旧进程退出 → 带引号 `/DIR` 路径静默安装 → 重新拉起）用「假旧进程 3 秒退出 + 假安装器 .bat + 假新程序」在含中文与空格的目录实测：4.8s 完成、顺序与参数正确。
- 回归：`tests/qa_live.py` 54/55 —— 唯一失败 K-01（复制按钮->剪贴板比对）经排查为本机 Windows 剪贴板被占用（测试时连 PowerShell 自带 `Set-Clipboard` 都报「所请求的剪贴板操作失败」、`Get-Clipboard` 报错），并非程序回归；v0.1.4/v0.1.5 同脚本同一断言均为 PASS。
- 性能：v0.1.6 exe 3,699,640 字节（3.53MB，含 rustls TLS + Ed25519 + SHA-256）；`--bench` demo.md 2.8ms、big.md 50.3ms；自动更新在窗口显示 3 秒后才启动后台线程，启动路径无新增同步 IO。
- CI：release 工作流新增 `update.json` 签名步骤（`pip install pynacl` + `scripts/make_update_manifest.py`），作为 Release 资产上传。


---

## 13. v0.1.7 代码审查问题修复（2026-12-19）

针对代码审查员对 v0.1.6 的 P0/P1/P2 清单：
- **P0-1**：`update::open_in_browser` 不再走 `cmd /C start`，改用 `ShellExecuteW`（shell32 FFI）直接用系统打开链接；项目 URL 严格校验（仅 `https://github.com/lhp9916/qingdu` 后接 `/`、`#` 或结尾，拒绝 `& @ % ' " \ ^ |`、空白、`..`）；新增 `valid_external_url` 仅允许 http/https。WebView 新增 `with_navigation_handler`（只放行 `http://qingdu.localhost`，其它 URL 交系统浏览器并拒绝）与 `with_new_window_req_handler`（外部打开后 Deny）；前端点击 http(s) 外链改为 `preventDefault` + IPC `open-external`。实测点击外链后 webview 仍停在 `http://qingdu.localhost/`。
- **P0-2**：`render.rs` 新增 `sanitize_html` 白名单净化（kbd/sup/sub/br/hr/details/summary/span/div/p/ul/ol/li/a 等 25 个标签；属性仅 class/title/id/align/colspan/rowspan/open/start 与 a 的 href；无 on*、无 style；未知标签整段转义、注释丢弃）与 `safe_href`（仅 http/https/mailto/#/相对路径，javascript:/data:/vbscript: 一律 `#`）；页面响应加 CSP：`default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: http: https:; connect-src 'self'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'`，内联启动脚本外置为 `assets/boot.js`（并修正字号上限 26→24）；删除遗留的 `/welcome` 内联脚本页面。实测：`<img onerror>`、`<script>`、`<kbd onclick>` 均不再生效（CSP + 净化双保险），`javascript:` 链接（Markdown 与 raw HTML）变 `#`，`<kbd>` 正常保留且无属性。
- **P1-1**：`/local` 以当前文档目录为根：canonicalize 后必须位于文档目录（含子目录）内，单文件上限 32MB，流式读取且复核大小；文档目录外图片 404。
- **P1-2**：`open-path`（最近打开）只允许 md/markdown/mdown/mkd/mkdn/mdwn/txt；`load_path_into_state` 要求普通文件、上限 64MB、`take(cap+1)` 流式读取；`render` IPC 文本超过 64MB 直接 `render-failed`（前端 toast「文件超过 64MB，无法打开」）。
- **P1-3**：`update-ready` 事件带 `sha256` 并由主进程保存 `(path, sha256)`；`install-update` 启动安装器前用 `sha256_file` 流式复核，不一致则删除更新包并报「更新包校验失败」。
- **P1-4**：镜像前缀（环境变量 / localStorage hint）必须通过 `valid_prefix`：`https://` 开头、≤200 字符、无空白/控制字符/引号/反斜杠/管道符。
- **P2**：`notify()` 对 U+2028/U+2029 转义；`fetch_small` 汇总多源失败（首个错误 + 其余 N 个源也失败）；复用已下载包改为流式 SHA；下载前清理 `%TEMP%\qingdu-update` 里旧版本 Setup / `.part` / 旧 `apply-update.ps1`；`apply-update.ps1` 结束自删；`.iss` 加 `ChangesAssociations=yes`。

**验证（v0.1.7 构建 3,717,632 字节）**：
- `qingdu --security-check`：项目 URL/外链校验、`safe_href`、`sanitize_html` 输出全部符合预期（`&calc`、`@evil`、`javascript:` 均拒绝/替换）。
- `tests/sec_check.py`（CDP 真实窗口，`qd-sec` 夹具）：**11/11 PASS** —— CSP 头存在且阻断 innerHTML 内联 handler；恶意 Markdown 渲染后无 script / 无 on* 属性 / 无 style 属性 / 链接 href 为 `[#, https://example.com/x, #]` / `window.__xss=0`；点击外链不离开应用；`/local` 同目录与子目录 200、目录外 404、33MB png 404；`open-path` 拒绝 .html/.exe/65MB 且当前文档不变，合法 .md 正常；`render` 66MB 文本被拒并 toast。
- 回归 `tests/qa_live.py` **54/55**：唯一失败仍是 K-01（本机剪贴板被占用，PowerShell 自己 Set-Clipboard 也报「所请求的剪贴板操作失败」）；首跑一次 O-04 因折叠过渡动画未结束的时序抖动失败，复跑 55→54 通过，非回归。
- `--bench` demo.md 2.8ms；exe 3.55MB。
