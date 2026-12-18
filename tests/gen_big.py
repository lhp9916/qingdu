#!/usr/bin/env python3
"""Generate qingdu/samples/big.md (~1MB) for render stress testing (PRD §4.8).

Composition target: ~60% paragraphs, ~20% code blocks (incl. one >2000-line block),
~10% lists, ~10% tables, >=300 headings, Chinese-dominant with mixed English/numbers.
"""
import os, random

random.seed(42)
TARGET = 1_040_000  # bytes

TOPICS = ["架构设计", "性能优化", "内存管理", "并发模型", "渲染管线", "事件循环",
          "错误处理", "测试策略", "版本控制", "持续集成", "日志与监控", "安全边界",
          "布局排版", "主题配色", "交互反馈", "滚动定位", "缓存策略", "文件监听"]
WORDS = ("轻量 快速 阅读 排版 文档 渲染 缓存 异步 同步 线程 通道 状态 事件 回调 解析 语法 高亮 "
         "主题 大纲 滚动 定位 文件 监听 刷新 窗口 协议 资源 路径 编码 字节 字符 段落 标题 列表 "
         "表格 引用 代码 图片 链接 脚注 任务 完成 进度 质量 体验 设计 实现 约束 契约 验收 指标 "
         "延迟 吞吐 体积 构建 发布 测试 样本 边界 异常 恢复 重试 超时 幂等 隔离 抽象 接口 模块 "
         "组件 布局 交互 反馈 响应 动画 过渡 字体 行高 配色 对比 留白 圆角 阴影 层级 节奏 呼吸 沉浸 专注 "
         "WebView2 Rust TypeScript Markdown HTTP 2026 v1 42ms 15MB").split()
LANGS = ["rust", "js", "python", "bash", "json", "ts"]


def para(n=52):
    out = []
    for i in range(n):
        out.append(random.choice(WORDS))
        if i % 13 == 12:
            out.append("。")
        elif i % 5 == 4:
            out.append("，")
    return "".join(out) + "。"


def code_sample(lang, i, lines=None):
    if lang == "rust":
        base = (f"fn render_section_{i}(input: &str) -> Result<String, Error> {{\n"
                f"    let mut out = String::with_capacity(input.len() * 2);\n"
                f"    for (idx, line) in input.lines().enumerate() {{\n"
                f"        // 处理第 {{idx}} 行，第 {i} 段\n"
                f"        out.push_str(&highlight(line, idx % 7 == 0)?);\n"
                f"        out.push('\n');\n"
                f"    }}\n"
                f"    Ok(out)\n"
                f"}}\n")
    elif lang == "js":
        base = (f"function scrollSpy_{i}(el, list) {{\n"
                f"  const top = el.getBoundingClientRect().top;\n"
                f"  let active = list[0];\n"
                f"  for (const item of list) {{\n"
                f"    if (item.getBoundingClientRect().top <= top + 80) active = item;\n"
                f"  }}\n"
                f"  return active ? active.dataset.id : null;\n"
                f"}}\n")
    elif lang == "python":
        base = (f"def collect_{i}(items):\n"
                f"    total = 0\n"
                f"    for it in items:\n"
                f"        total += len(it.get('text', ''))\n"
                f"    return total\n")
    elif lang == "bash":
        base = (f"for f in samples/*.md; do\n"
                f"  echo \"checking $f\"\n"
                f"  wc -c \"$f\"\n"
                f"done\n")
    elif lang == "json":
        base = ('{\n  "title": "清读 QA",\n  "ok": true,\n  "counts": [1, 2, 3],\n  "note": "sample"\n}\n')
    else:
        base = (f"export function section_{i}(items: string[]): number {{\n"
                f"  return items.filter((s) => s.length > 0).length;\n"
                f"}}\n")
    if lines:
        chunk = []
        k = 0
        while len(chunk) < lines:
            for ln in base.splitlines(True):
                chunk.append(ln if k == 0 else ln.replace(str(i), f"{i}_{k}", 1))
                k += 1
                if len(chunk) >= lines:
                    break
        base = "".join(chunk[:lines])
    return base


def gen_pools():
    target = TARGET - 30_000  # chapter headings consume some bytes
    pool = {"para": [], "code": [], "list": [], "table": [], "head": []}
    sizes = {"para": 0, "code": 0, "list": 0, "table": 0}
    goal = {"para": target * 0.60, "code": target * 0.20, "list": target * 0.10, "table": target * 0.10}
    i = 0
    # code pool: one giant block first (AC-P11)
    giant = "## 超大代码块（>2000 行，AC-P11 降级样本）\n\n```rust\n" + code_sample("rust", 0, 2050) + "```\n\n"
    pool["code"].append(giant); sizes["code"] += len(giant.encode()); i += 1
    while sizes["code"] < goal["code"]:
        lang = LANGS[i % len(LANGS)]
        s = f"```{lang}\n" + code_sample(lang, i) + "```\n\n"
        pool["code"].append(s); sizes["code"] += len(s.encode()); i += 1
    i = 0
    while sizes["para"] < goal["para"]:
        s = para() + "\n\n"
        if i % 6 == 5:
            s += f"这是 **加粗**、*斜体*、`行内代码` 与 [链接](https://example.com) 的混合段落，" + para(16) + "\n\n"
        pool["para"].append(s); sizes["para"] += len(s.encode()); i += 1
    i = 0
    while sizes["list"] < goal["list"]:
        s = ("- 要点一：保持段落节奏稳定\n- 要点二：控制渲染耗时在预算内\n"
             "- 要点三：避免不必要的重排\n  - 子项 A\n  - 子项 B\n    - 更深一层\n"
             "- [x] 已完成项\n- [ ] 待办项\n\n")
        pool["list"].append(s); sizes["list"] += len(s.encode()); i += 1
    i = 0
    while sizes["table"] < goal["table"]:
        s = ("| 指标 | 目标 | 实测 | 备注 |\n|---|---:|---:|---|\n"
             "| 渲染耗时 | <100ms | 12.4ms | 中位数 |\n"
             "| 二进制体积 | <=15MB | 9.8MB | release |\n"
             "| 首屏时间 | <300ms | 180ms | 冷启动 |\n"
             "| 内存占用 | <=50MB | 22MB | 工作集 |\n\n")
        pool["table"].append(s); sizes["table"] += len(s.encode()); i += 1
    # headings: ~380 total
    blocks_total = len(pool["para"]) + len(pool["code"]) + len(pool["list"]) + len(pool["table"])
    step = max(1, blocks_total // 380)
    for k in range(380):
        t = TOPICS[k % len(TOPICS)]
        level = "#" if k % 12 == 0 else ("##" if k % 3 == 0 else "###")
        pool["head"].append(f"{level} 第 {k+1} 节 {t}\n\n")
    return pool, sizes, step


def build():
    pool, sizes, step = gen_pools()
    idx = {k: 0 for k in pool}
    parts = ["# 清读 QingDu 压测文档\n\n"]
    counts = {"para": 0, "code": 0, "list": 0, "table": 0}
    heads = 1
    # weighted interleaving: consume each pool in proportion to its size
    total = sum(sizes.values())
    acc = {k: 0.0 for k in sizes}
    hi = 0
    n = 0
    while any(idx[k] < len(pool[k]) for k in ("para", "code", "list", "table")):
        for k in ("para", "code", "list", "table"):
            if idx[k] < len(pool[k]):
                acc[k] += sizes[k] / total
                while acc[k] >= 1.0 and idx[k] < len(pool[k]):
                    acc[k] -= 1.0
                    s = pool[k][idx[k]]; idx[k] += 1
                    parts.append(s); counts[k] += len(s.encode())
                    if (n % step == step - 1) and hi < len(pool["head"]):
                        h = pool["head"][hi]; hi += 1
                        parts.append(h); heads += 1
                    n += 1
    return "".join(parts), counts, heads


if __name__ == "__main__":
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "samples", "big.md")
    text, counts, heads = build()
    data = text.encode("utf-8")
    with open(out, "wb") as f:
        f.write(data)
    total = sum(counts.values())
    pct = {k: round(v * 100 / total, 1) for k, v in counts.items()}
    print(f"wrote {os.path.normpath(out)}: {len(data)} bytes, {heads} headings, {text.count(chr(10))} lines")
    print("byte mix:", pct)
