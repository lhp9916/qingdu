#!/usr/bin/env python3
"""Generate abnormal-input fixtures for AC-R39 and stats tests (QA-owned)."""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
FX = os.path.join(HERE, "fixtures")
os.makedirs(FX, exist_ok=True)

def w(name, data):
    p = os.path.join(FX, name)
    with open(p, "wb") as f:
        f.write(data)
    return p

# 1. missing file: fixture path only, file does not exist (do not create)
missing = os.path.join(FX, "missing-file.md")
if os.path.exists(missing):
    os.remove(missing)

# 2. no-permission file: created here; lock via icacls in test runbook
w("no-permission.md", "# 无权限样本\n\n不应被读到。\n".encode("utf-8"))

# 3. zero bytes
w("empty.md", b"")

# 4. BOM only
w("bom-only.md", b"\xef\xbb\xbf")

# 5. unclosed code fence
w("unclosed-fence.md", ("# 未闭合代码块\n\n```rust\nfn main() {\n    println!(\"no closing fence\");\n" * 1).encode("utf-8"))

# 6. 1MB single line, no newline
w("one-line-1mb.md", ("# " + "很长的单行文本" * 45000 + "\n").encode("utf-8"))

# 7. deep nesting (>32) of blockquote + list
deep = ">" * 40 + " 深层引用\n\n" + "".join("  " * i + "- 第%d层\n" % i for i in range(40))
w("deep-nesting.md", ("# 深层嵌套\n\n" + deep).encode("utf-8"))

# 8. binary file with NUL bytes
w("binary.bin", b"\x00\x01\x02\xff\xfe\x00PNG\x89\x00\x00binary\x00data" * 64)

# 9. non-UTF-8 (GBK) file
w("gbk.md", "# GBK 编码文档\n\n这是用 GBK 编码写的中文内容。\n".encode("gbk"))

# stats fixture: exactly 400 CJK chars, one paragraph, and mixed sample
w("stats-400.md", ("汉" * 400 + "\n").encode("utf-8"))
w("stats-mixed.md", ("# 标题\n\nHello world 123 你好世界\n").encode("utf-8"))

# unicode / escaped characters for rendering checks
w("escaping.md", r"""# 转义与特殊字符

\*不是斜体\*，\<tag\>，&amp; &lt; &gt;，`code < & >`，反斜杠 \，行内 <span>raw html</span>。
""".encode("utf-8"))

# drag-drop test file (txt)
w("drag.txt", "# 拖入的文本\n\n这是拖放测试用的 txt 文件。\n".encode("utf-8"))

print("fixtures written to", FX)
for n in sorted(os.listdir(FX)):
    print(" ", n, os.path.getsize(os.path.join(FX, n)))
