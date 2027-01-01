#!/usr/bin/env python3
"""WP29 指南书。仅在 bc103 槽位内运行。"""

import argparse
import json
import re
import statistics
import subprocess
from pathlib import Path
import wp17

ROOT = Path(__file__).resolve().parents[1]
OUT = wp17.EVIDENCE = ROOT / "evidence/wp29"
BASE = ROOT.parent / "ui-baseline/bcce/guide"
WOOD = "buildcraftcore:item/gear_wood"
STONE = "buildcraftcore:item/gear_stone"
CHIP = "buildcraftsilicon:item/chipset_red"
GATE = "buildcraftsilicon:item/plug_gate"
BOOK = "buildcraftlib:guide"
INDEX = "contents"
checks = []


def check(label, success, detail):
    checks.append(dict(label=label, ok=bool(success), detail=detail))
    print("通过" if success else "失败", label, str(detail)[:130], flush=True)


class Game(wp17.Game):
    lang = "en_us"

    def open_book(self):
        self.raw("look 0 -60")
        self.wait(2)
        self.raw("mouse right click")
        self.wait(3)
        self.raw("state")

    def do(self, command):
        self.raw(command)
        self.wait(2)

    def click(self, x, y):
        self.do(f"click-at {x} {y}")

    def page(self, entry, spread, *contains):
        # F4 只读当前跨页的元素，标题、正文、配方来自同一次排版。
        previous = self.raw("chat-log 1").get("chat", [])
        self.do("key f4 tap")
        chat = self.raw("chat-log 1").get("chat", [])
        line = str(chat[0]) if chat else ""
        expected = f"WP29 {self.lang} {entry} {spread}/"
        check(
            expected,
            chat != previous and expected in line and all(t in line for t in contains),
            line,
        )
        return line

    def close_book(self):
        self.do("key escape tap")

    def compare(self, name, source):
        self.do("scroll-at 4 5 0")
        actual = self.shot(name + ".png")
        if name == "recipe":
            # 先记录未经修改的封面对照，再对同一张截图检验木齿轮页。
            self.measure("recipe-vs-cover", BASE / source, actual)
            source = ROOT / "tests/wp29-wood.png"
        self.measure(name, BASE / source, actual)

    def measure(self, name, reference, actual):
        metrics = OUT / (name + ".json")
        subprocess.run(
            [
                ROOT / "tools/ui-compare",
                reference,
                actual,
                OUT / (name + "-compare.png"),
                "--body",
                "127",
                "56",
                "386",
                "248",
                "--extents",
                "72",
                "0",
                "0",
                "0",
                "--rect",
                "0",
                "0",
                "386",
                "248",
                "--rect",
                "0",
                "0",
                "386",
                "10",
                "--rect",
                "0",
                "10",
                "10",
                "227",
                "--rect",
                "376",
                "10",
                "10",
                "227",
                "--rect",
                "0",
                "237",
                "386",
                "11",
                "--metrics",
                metrics,
                "--diff",
                OUT / (name + "-diff.png"),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        rects = json.loads(metrics.read_text())["rects"]
        score = rects[0]["pixel_match"]
        if name != "recipe-vs-cover":
            check(name + " 整册匹配率", score >= 0.97, score)
        if name.startswith("recipe"):
            weights = [3860, 2270, 2270, 4246]
            score = sum(w * r["pixel_match"] for w, r in zip(weights, rects[1:])) / sum(
                weights
            )
            if name == "recipe":
                check(name + " 四边匹配率", score >= 0.97, score)
            else:
                print("跨内容对照，封面对正文四边匹配率", score, flush=True)


def recipe(line, rid):
    ns, name = rid.split(":")
    data = json.loads((ROOT / f"data/{ns}/recipe/{name}.json").read_text())
    slots = data.get("ingredients")
    if slots is None:
        slots = [data["key"].get(ch) for row in data["pattern"] for ch in row.ljust(3)]
    result = data["result"]
    counts = data.get("ingredient_counts", [1] * len(slots))
    expected = (
        rid
        + "|"
        + "".join((f"{s}*{n}" if s else "") + "," for s, n in zip(slots, counts))
    )
    expected += f"->{result['id']}*{result.get('count', 1)}@{data.get('MJ', 0)}|"
    check("配方 " + rid, expected in line, expected)


def nav(g):
    g.open_book()
    g.compare("cover", "empty-window.png")
    g.page(INDEX, 0)
    # 目录首章是教程，基线里的动作章随之后移一个跨页。
    g.click(484, 276)
    g.page(INDEX, 1, "Start Here", "Survival Path")
    g.click(484, 276)
    g.compare("contents", "active-window.png")
    g.page(INDEX, 2, "Redstone Signal", "Loop", "Filter")
    g.click(115, 126)
    g.page(INDEX, 6, "Wooden Gear", "Redstone Chipset")
    g.click(206, 118)
    g.compare("recipe", "empty-window.png")
    recipe(
        g.page(WOOD, 0, "Wooden Gear", "Every machine starts"),
        "buildcraftcore:gears/gear_wood",
    )
    g.click(113, 126)
    g.page(WOOD, 1, "Uses")
    g.click(279, 187)
    recipe(g.page(STONE, 0, "Stone Gear"), "buildcraftcore:gears/gear_stone")
    g.click(320, 297)
    g.page(WOOD, 1)
    g.do("key backspace tap")
    g.page(INDEX, 6)
    g.click(199, 251)
    g.shot("assembly.png")
    recipe(
        g.page(CHIP, 0, "Redstone Chipset"),
        "buildcraftsilicon:assembly/redstone_chipset",
    )
    g.do("scroll-at 376 198 -1")
    g.page(CHIP, 1, "Assembly Table")
    g.shot("assembly-link.png")
    g.click(370, 118)
    g.page("buildcraftsilicon:block/assembly_table", 0)
    g.do("key backspace tap")
    g.page(CHIP, 1)
    g.click(115, 75)
    g.page(INDEX, 6)
    g.do("scroll-at 355 122 -3")
    g.page(INDEX, 9, "Gate")
    g.click(206, 250)
    g.page(GATE, 0, "Gate")
    g.click(484, 276)
    g.page(GATE, 1)
    g.do("scroll-at 301 203 -2")
    g.page(GATE, 3)
    g.do("key right tap")
    g.page(GATE, 4)
    g.do("scroll-at 302 214 2")
    g.page(GATE, 2)
    g.shot("gate.png")
    g.close_book()
    g.open_book()
    g.page(GATE, 2)
    g.close_book()


def chinese(g):
    g.raw("options-set lang zh_cn")
    g.lang = "zh_cn"
    g.open_book()
    g.shot("zh-cover.png")
    g.click(116, 126)
    g.page(INDEX, 6, "木齿轮")
    g.click(204, 116)
    g.shot("zh-wood.png")
    g.page(WOOD, 0, "木齿轮", "每台机器")
    g.close_book()


def fault(g):
    g.open_book()
    g.click(115, 126)
    g.click(204, 135)
    g.shot("invalid.png")
    g.page(STONE, 0, "Invalid guide page")
    g.click(115, 74)
    g.click(204, 116)
    g.shot("after-invalid.png")
    g.page(WOOD, 0, "Wooden Gear", "Every machine starts")
    g.close_book()


def perf(g):
    g.raw("options-set lang en_us")
    g.lang = "en_us"
    g.raw("options-set enableVsync false")
    g.raw("options-set maxFps 260")
    g.raw("options-set inactivityFpsLimit minimized")
    g.raw("look 0 -60")
    g.wait(20)

    position = g.raw("state")["player"]["position"]

    def profile(holding):
        state = g.raw("state")
        assert state["player"]["position"] == position, state
        assert ((state.get("held") or {}).get("item") == BOOK) == holding, state
        assert g.bc("perf", 200) == "profiling 200 ticks"
        g.wait(210)
        window = wp17.profile_report(g, 200)
        assert window["hooks"].get("level_tick_post"), window
        return {
            "raw": window["line"],
            "ms_per_tick": sum(h["total_ms"] for h in window["hooks"].values())
            / window["ticks"],
        }

    windows = []
    for i in range(3):
        g.command("clear @s")
        g.wait(3)
        # 每个窗口按空场、持书、持书、空场排列，抵消时间漂移。
        before = profile(False)
        g.raw("give", BOOK, 1)
        g.wait(3)
        held = [profile(True), profile(True)]
        g.command("clear @s")
        g.wait(3)
        empty = [before, profile(False)]

        def combined(pair):
            return dict(
                raw=[w["raw"] for w in pair],
                ms_per_tick=sum(w["ms_per_tick"] for w in pair) / 2,
            )

        base, idle = combined(empty), combined(held)
        g.raw("give", BOOK, 1)
        g.wait(3)
        # 在 60 tick 自动结束的 profiler 会话里取分段追踪。
        # 只有 tick_end（回调外）会真正释放最后一个计时租约。
        assert g.bc("perf", 60) == "profiling 60 ticks"
        assert g.bc("guidetrace") == "trace started"
        trace = []
        g.raw("look 0 -60")
        g.wait(2)
        trace.append(g.bc("guidedrain"))
        g.raw("mouse right click")
        g.wait(3)
        trace.append(g.bc("guidedrain"))
        g.click(116, 126)
        trace.append(g.bc("guidedrain"))
        g.click(204, 116)
        trace.append(g.bc("guidedrain"))
        g.do("scroll-at 310 120 -1")
        trace.append(g.bc("guidepeak"))
        if i == 0:
            g.shot("perf.png")
        peaks = [int(n) / 1e6 for n in re.findall(r'": (\d+)', " ".join(trace))]
        samples = [re.search(r"samples=(\d+)", row) for row in trace]
        check(
            "回调峰值与完整窗口",
            all(m and 0 < int(m[1]) < 4096 for m in samples)
            and all(
                hook in " ".join(trace)
                for hook in (
                    "use_item",
                    "screen_render_post",
                    "screen_mouse_button_pressed_pre",
                    "screen_mouse_scrolled_pre",
                )
            )
            and peaks
            and max(peaks) < 50,
            trace,
        )
        g.wait(60)
        wp17.profile_report(g, 60)
        frame = g.raw("bench 3 raw", timeout=60)
        g.page(WOOD, 1, "Uses")
        g.close_book()
        windows.append(
            dict(
                base=base,
                idle=idle,
                delta=idle["ms_per_tick"] - base["ms_per_tick"],
                trace=trace,
                frames=frame,
            )
        )
        (OUT / "perf.json").write_text(json.dumps(windows, indent=2) + "\n")
    delta = [w["delta"] for w in windows]
    p95 = [w["frames"]["p95_ms"] for w in windows]
    check("关闭增量 ms/tick", statistics.median(delta) <= 0.05, delta)
    check("打开帧 p95 ms", statistics.median(p95) <= 5, p95)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp29")
    parser.add_argument("--only", default="nav,persist,zh,perf")
    opt = parser.parse_args()
    parts = opt.only.split(",")
    assert set(parts) <= set("nav persist zh perf fault".split())
    OUT.mkdir(exist_ok=True, parents=True)
    tag = opt.only.replace(",", "-")
    log = OUT / "client.log"
    log.write_text("")
    with (OUT / f"run-{tag}.log").open("w") as stream:
        g = Game(opt.task, stream)
        g.window = (1280, 720)
        g.scale = 2
        try:
            g.start()
            for part in parts:
                world = g.new_world("wp29-" + part)
                g.raw("time 6000")
                if part != "perf":
                    g.raw("give", BOOK, 1)
                    g.wait(3)
                if part == "nav":
                    nav(g)
                if part == "zh":
                    chinese(g)
                if part == "fault":
                    fault(g)
                if part == "persist":
                    g.open_book()
                    g.click(115, 126)
                    g.click(204, 116)
                    g.click(484, 276)
                    g.page(WOOD, 1)
                    g.close_book()
                    g.quit()
                    g.start()
                    g.open_world(world)
                    g.open_book()
                    g.shot("restored.png")
                    g.page(WOOD, 1, "Uses")
                    g.close_book()
                if part == "perf":
                    perf(g)
        finally:
            g.quit()
            raw = log.read_text(errors="replace")
            check(
                "无停组",
                "stopped its group" not in raw,
                [l for l in raw.splitlines() if "stopped its group" in l],
            )
            (OUT / f"{tag}-client.log").write_text(raw)
            (OUT / f"{tag}-checks.json").write_text(
                json.dumps(checks, ensure_ascii=False, indent=2) + "\n"
            )
    assert all(c["ok"] for c in checks)


if __name__ == "__main__":
    main()
