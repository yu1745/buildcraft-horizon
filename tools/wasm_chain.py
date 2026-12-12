#!/usr/bin/env python3
"""Name the functions in the backtrace the client prints when it stops a mod's group.

  tools/wasm_chain.py <buildcraft.hmod | mod.wasm> <函数编号>...
  tools/wasm_chain.py --calls <buildcraft.hmod | mod.wasm> <函数编号>...

`client.log` 里 `stopped its group` 后面的回溯只有 `<wasm function 3257>` 这样的编号：模块的内部函数没有
名字，导入的和导出的有。这里把每个编号换成名（原样，或它调用的宿主接口），编号从 0 数、导入的排在前面。

不带 `--calls`：读模块的头（1 秒），给每一帧名字。
带 `--calls`：把整个模块反汇编（约 1 到 2 分钟，需要 wabt 的 `wasm-objdump`），再给出每一帧调了哪些宿主
接口、有多少函数调它（被很多函数调的是通用函数，例如一次表查找）。

用法：把回溯里的编号按从 0 开始的顺序抄在命令后面，最里面的一帧在前。
"""
import argparse
import re
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from pathlib import Path
from zipfile import ZipFile


def objdump(binary, *flags):
    """`wasm-objdump` 的输出，一行行给。"""
    process = subprocess.Popen(["wasm-objdump", *flags, str(binary)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, errors="replace")
    try:
        for line in process.stdout:
            yield line
    finally:
        process.stdout.close()
        process.wait()


def heads(binary):
    """函数编号 → 名字：导入的和导出的。"""
    names, section = {}, None
    row = re.compile(r" - func\[(\d+)\] sig=\d+(?: <([^>]+)>)?")
    for line in objdump(binary, "-x"):
        if re.match(r"^[A-Z][A-Za-z]+\[\d+\]:", line):
            section = line.split("[", 1)[0]
        elif section in ("Import", "Function"):
            found = row.match(line)
            if found and found[2]:
                names[int(found[1])] = found[2]
    return names


def calls(binary):
    """每个函数调了谁（计数），和谁调了每个函数。"""
    calls, callers, sizes = {}, defaultdict(list), {}
    current, body, count = None, Counter(), 0
    head = re.compile(r"^[0-9a-f]+ func\[(\d+)\]")
    # `call`, `call_indirect` and their tail-call forms: a hook's last call is often a tail call.
    call = re.compile(r"\| (?:return_)?call(?:_indirect)? (\d+)")
    for line in objdump(binary, "-d"):
        if " func[" in line:
            if current is not None:
                calls[current], sizes[current] = body, count
            found = head.match(line)
            current = int(found[1]) if found else None
            body, count = Counter(), 0
            continue
        count += 1
        found = call.search(line)
        if found and current is not None:
            callee = int(found[1])
            body[callee] += 1
            callers[callee].append(current)
    if current is not None:
        calls[current], sizes[current] = body, count
    return calls, callers, sizes


MARKS = re.compile(r"C[a-zA-Z][A-Za-z0-9]+_|N[a-z]|B\d+_")


def short(name):
    """v0 名字里的标识符，用 `::` 连起来；别的名字原样。标识符前面是它的长度，哈希和路径
    标记（`C…_`、`Nt`、`B4_`）先去掉。"""
    name = name.removeprefix("env.")
    if not name.startswith("_R"):
        return name
    text, words, at = MARKS.sub("", name), [], 0
    while at < len(text):
        if not text[at].isdigit():
            at += 1
            continue
        end = at
        while end < len(text) and text[end].isdigit():
            end += 1
        length = int(text[at:end])
        word = text[end:end + length]
        # A word is as long as its number says, starts with a letter, and is followed by the
        # next word's number (or by nothing).
        after = text[end + length:end + length + 1]
        if len(word) == length and re.match(r"[A-Za-z_]", word) and (after == "" or after.isdigit()):
            words.append(word)
            at = end + length
        else:
            at += 1
    return "::".join(words) if words else name


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("module", type=Path, help="buildcraft.hmod（取里面的 mod.wasm）或 mod.wasm")
    parser.add_argument("index", nargs="+", type=int, help="回溯里的函数编号，最里面的一帧在前")
    parser.add_argument("--calls", action="store_true", help="再反汇编，给出每帧调用的接口")
    args = parser.parse_args()
    if args.module.suffix == ".hmod":
        with tempfile.TemporaryDirectory(prefix="wasm-chain-") as folder, ZipFile(args.module) as archive, open(Path(folder) / "mod.wasm", "wb") as out:
            out.write(archive.read("mod.wasm"))
            return show(Path(folder) / "mod.wasm", args.index, args.calls)
    return show(args.module, args.index, args.calls)


def show(binary, wanted, with_calls):
    names = heads(binary)
    made, callers, sizes = calls(binary) if with_calls else ({}, defaultdict(list), {})
    for depth, index in enumerate(wanted):
        name = names.get(index, "<无名：模块自己的函数>")
        line = f"#{depth} func {index} {short(name)}"
        if with_calls:
            line += f"：{sizes.get(index, 0)} 条指令，{len(callers[index])} 个函数调它"
        print(line)
        if not with_calls:
            continue
        for callee, times in made.get(index, Counter()).most_common():
            if callee in names:
                print(f"      {times}× 宿主接口 {short(names[callee])}")
        inner = [(callee, times) for callee, times in made.get(index, Counter()).most_common() if callee not in names]
        print("      调用的无名函数：" + " ".join(f"{callee}×{times}" for callee, times in inner[:16]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
