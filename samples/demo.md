# 清读 QingDu 示例文档

欢迎使用 **清读**，一款*轻量*而专注的本地 Markdown 阅读器。这份示例覆盖了 v1 支持的~~几乎所有~~全部 Markdown 元素，可用来检查排版、大纲、高亮与交互。

## 一、文本样式

普通段落里可以混排 **加粗**、*斜体*、***粗斜体***、~~删除线~~、`行内代码`、[行内链接](https://example.com "示例站点")，以及自动链接 <https://example.com> 和邮箱 <hello@example.com>。

也可以使用引用式链接：[清读项目主页][qingdu]，以及带格式的链接 [**加粗链接**](https://example.com)。

这一行结尾有两个空格，  
所以这里是一次**硬换行**。

---

## 二、多级标题

### 2.1 三级标题

#### 2.1.1 四级标题

##### 2.1.1.1 五级标题

###### 2.1.1.1.1 六级标题

各级标题都应出现在左侧大纲中，并在滚动时自动高亮当前章节。

## 三、列表

### 3.1 无序列表

- 第一项：窗口用 tao + wry（WebView2）
- 第二项：渲染用 pulldown-cmark
  - 嵌套项 A
  - 嵌套项 B
    - 更深一层
- 第三项：高亮用 syntect（regex-fancy，不依赖 C 编译器）

### 3.2 有序列表

1. 解析 Markdown
2. 生成 HTML 与大纲
3. 用 syntect 给代码块上色
4. 推送到 WebView 显示

### 3.3 从指定数字开始

5. 第五步
6. 第六步
7. 第七步

### 3.4 任务列表

- [x] 左侧大纲与 scroll-spy
- [x] 浅色 / 深色主题切换
- [x] 代码块复制按钮
- [ ] 导出 PDF（v2 再说）
- [ ] 多标签页（v2 再说）

## 四、引用

> 阅读是把别人的思考，安静地放进自己的脑子里。
>
> —— 某人

> 外层引用
>
> > 嵌套引用：慢一点，读进去。
>
> 回到外层引用。

## 五、代码

### 5.1 Rust

```rust
use std::sync::OnceLock;

/// 计算第 n 个斐波那契数（迭代版）
fn fib(n: u64) -> u64 {
    let (mut a, mut b) = (0u64, 1u64);
    for _ in 0..n {
        let next = a + b;
        a = b;
        b = next;
    }
    a
}

fn main() {
    let cache: OnceLock<u64> = OnceLock::new();
    let v = cache.get_or_init(|| fib(42));
    println!("fib(42) = {v}");
}
```

### 5.2 JavaScript

```js
// 滚动监听：高亮当前章节
function scrollSpy(headings, onActive) {
  const io = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting) onActive(entry.target.id);
    }
  }, { rootMargin: '-10% 0px -80% 0px' });
  headings.forEach((h) => io.observe(h));
  return () => io.disconnect();
}
```

### 5.3 Python

```python
from pathlib import Path

def word_count(path: Path) -> int:
    text = path.read_text(encoding="utf-8")
    return sum(1 for line in text.splitlines() for _ in line.split())

if __name__ == "__main__":
    print(word_count(Path("samples/demo.md")))
```

### 5.4 Bash

```bash
#!/usr/bin/env bash
set -euo pipefail
for f in samples/*.md; do
  echo "render: $f"
  ./target/release/qingdu --bench "$f"
done
```

### 5.5 JSON

```json
{
  "name": "qingdu",
  "window": { "width": 1180, "height": 780, "minWidth": 720, "minHeight": 480 },
  "features": ["outline", "scroll-spy", "dark-theme", "auto-reload"]
}
```

### 5.6 未标注语言的代码块

```
这是没有指定语言的代码块，
应当按纯文本显示，同样带有复制按钮。
```

### 5.7 缩进式代码块

    indented code block
    line two: no syntax highlighting

## 六、表格

| 功能 | 快捷键 | 说明 |
|:---|:---:|---:|
| 打开文件 | `Ctrl+O` | 弹出系统文件对话框 |
| 重新加载 | `Ctrl+R` | 重新读取当前文件 |
| 折叠大纲 | `Ctrl+B` | 显示 / 隐藏左侧栏 |
| 放大字号 | `Ctrl+=` | 正文字号 +1 |
| 缩小字号 | `Ctrl+-` | 正文字号 -1 |
| 重置字号 | `Ctrl+0` | 恢复默认字号 |

| 左对齐 | 居中 | 右对齐 |
|:-------|:----:|-------:|
| apple  | pear | 1.50   |
| banana | plum | 22.10  |
| cherry | fig  | 333.00 |

多列宽表（5 列 × 6 行，含中文与数字）：

| 模块 | 文件 | 语言 | 代码行数 | 说明 |
|:---|:---|---:|---:|:---|
| 窗口壳 | `src/main.rs` | Rust | 620 | 事件循环、IPC、文件监听 |
| 协议层 | `src/protocol.rs` | Rust | 180 | `qingdu://` 路由与本地资源 |
| 渲染器 | `src/render.rs` | Rust | 980 | 解析、大纲、代码高亮 |
| 界面结构 | `assets/index.html` | HTML | 190 | 侧栏、工具栏、正文容器 |
| 界面样式 | `assets/app.css` | CSS | 900 | 深浅双主题排版 |
| 交互逻辑 | `assets/app.js` | JS | 860 | 大纲同步、主题、快捷键 |

## 七、图片

下面是一张相对路径引用的示例图片（应由 `/local?path=...` 正常加载）：

![清读示例图片](demo-image.png "示例图片标题")

网络图片保持原样：

![网络占位图](https://example.com/remote.png)

## 八、脚注与行内 HTML

清读的体积目标是 ≤ 15MB[^size]，渲染 1MB 文档要在 100ms 内完成[^perf]。

按 <kbd>Ctrl</kbd> + <kbd>O</kbd> 可以打开任意 `.md`、`.markdown` 或 `.txt` 文件。

[^size]: release 构建开启了 LTO、strip 与 `opt-level = "s"`。

[^perf]: 实测耗时见返回 JSON 的 `ms` 字段，可用 `qingdu --bench <file>` 复现。

[qingdu]: https://example.com/qingdu "清读项目"

## 九、分隔线与收尾

---

> 轻量，快速，安静地读。
