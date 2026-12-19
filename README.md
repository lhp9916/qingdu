<img src="assets/icon.png" width="84" align="right" alt="清读 QingDu">

# 清读 QingDu

轻量、快速、安静的本地 Markdown 阅读器。Rust + tao/wry（WebView2），单 exe，无外部依赖。

- 左侧大纲：随滚动高亮当前章节，点击平滑定位，`Ctrl+B` 折叠
- Typora 级排版：16px 基准、1.75 行高、浅色 / 深色 / 自动三主题
- 代码高亮：自带 QingDu Light / Dark 两套配色（JSON 键/字符串/数字/字面量分色，token 对比度全部 ≥4.5:1）+ 一键复制
- 50+ 语言：Rust、JavaScript / TypeScript / TSX / JSX、Python、Go、Java、C / C++ / C#、Ruby、PHP、Lua、Swift、Dart、Bash、JSON、TOML、YAML、Dockerfile、INI、SQL、HTML / CSS / XML、Markdown、Diff 等
- GFM：表格、任务列表、脚注（带回链）、删除线、相对路径图片
- 文件被外部保存时自动刷新并保持滚动位置；0 字节/未变化不闪屏
- 轻量：单 exe 约 2.2MB，主进程内存约 45–55MB（Oniguruma 高亮引擎 + 精简预热，1MB 文档渲染约 52ms）
- 安全：渲染层对原始 HTML 做白名单净化（剥 on* / script / style）、链接 scheme 白名单、CSP `script-src 'self'`、外链交给系统浏览器打开且禁止窗口内导航；`/local` 仅限当前文档目录内的图片（≤32MB）；单文档读取/渲染上限 64MB
- 数据目录：WebView2 用户数据放在 `%LOCALAPPDATA%\QingDu\WebView2`，更新暂存放在 `%LOCALAPPDATA%\QingDu\update`（随机文件名，安装前在 PowerShell 内再次复核 SHA-256）
- 自动更新：窗口出来 3 秒后在后台检查（不拖慢启动）；直连 GitHub 失败自动降级到 GH Proxy 镜像（ghfast.top / gh-proxy.com / ghproxy.net，记住上次可用项，可用 `QINGDU_UPDATE_MIRROR` 自定义）；update.json 带 Ed25519 签名 + 安装包 SHA-256 校验；下载完成后右下角点一下「重启更新」即静默安装并重启；便携版只提示去下载页
- 文档内查找：`Ctrl+F` 浮层（计数 n/m、上一个/下一个、F3/Shift+F3、Enter/Shift+Enter、忽略大小写、命中 5000 封顶）；Esc 关闭后 DOM 原样还原
- 阅读位置记忆：按文档记住上次滚动位置（`%LOCALAPPDATA%` 同源的 localStorage `qingdu.pos`），重开自动恢复并提示，文件改动后回顶部
- 最近打开：欢迎页自动记录最近 20 个打开过的文件（去重按最近排序，可单击重开、单条移除、清空），失效文件自动剔除并提示
- 快捷键：`Ctrl+O` 打开，`Ctrl+R` 重载，`Ctrl+B` 折叠大纲，`Ctrl+=` / `Ctrl+-` / `Ctrl+0` 调字号

## 下载安装

到 [Releases](https://github.com/lhp9916/qingdu/releases) 下载：

- **QingDu-Setup-*-win-x64.exe** — 安装版（可选桌面快捷方式、.md 文件关联，自带卸载器）
- **QingDu-Portable-*-win-x64.zip** — 便携版，解压即用

系统要求：Windows 10 1809+ / Windows 11 x64，已安装 WebView2 Runtime（Win11 及新版 Win10 自带；装过 Edge 的机器一般都有）。

## 从源码构建

```bash
cargo build --release
./target/release/qingdu.exe samples/demo.md
```

也可以直接 `qingdu.exe --bench file.md` 看渲染耗时 JSON。

## 文档与测试

- [docs/PRD.md](docs/PRD.md) — 需求与量化验收标准
- [docs/QA.md](docs/QA.md) — 实测报告（55 项自动化交互）
- [docs/CONTRACT.md](docs/CONTRACT.md) — 前后端接口契约
- `tests/qa_live.py` — CDP 实测脚本（`python tests/qa_live.py <debug-port>`）
