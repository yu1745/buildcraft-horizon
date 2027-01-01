#!/usr/bin/env python3
"""指南的打开方式、立体图、语言和教程页。使用独立任务目录。

../bc103/bc103 run --task sdk -- python3 -B tests/guide_ingame.py --task sdk
"""

import argparse
import json
import re
from pathlib import Path

import wp17
import wp29

ROOT = Path(__file__).resolve().parents[1]
OUT = wp17.EVIDENCE = ROOT / "evidence/guide"
BOOK = (127, 56)
TOP = wp17.TOP
ENGINE = "buildcraftenergy:block/engine_stone"
check = wp29.check


class Game(wp29.Game):
    def slash(self, text):
        """从聊天栏输入，客户端命令只认这条路。"""
        self.do("key t tap")
        self.raw("type", "/" + text)
        self.do("key enter tap")
        self.wait(6)

    def hold(self, ticks=14):
        self.raw("key g down")
        self.wait(ticks)
        self.raw("key g up")
        self.wait(4)

    def report(self):
        previous = self.raw("chat-log 1").get("chat", [])
        self.do("key f4 tap")
        chat = self.raw("chat-log 1").get("chat", [])
        return str(chat[0]) if chat and chat != previous else ""

    def spreads(self, page):
        """逐个跨页翻完一篇，返回诊断行。"""
        self.slash(f"bcguide {page}")
        lines = []
        for _ in range(12):
            line = self.report()
            lines.append(line)
            shown = re.search(r" (\d+)/(\d+) ", line)
            if not shown or (int(shown[1]) + 1) * 2 >= int(shown[2]):
                break
            self.do("key right tap")
        return lines


def audit(g):
    g.slash("bcguide audit")
    for _ in range(40):
        g.wait(20)
        chat = [str(line) for line in g.raw("chat-log 60").get("chat", [])]
        line = next((c for c in chat if "BCGUIDE audit" in c), None)
        if line:
            break
    (OUT / "audit.log").write_text("\n".join(reversed(chat)) + "\n")
    check("全书审计", line and line.rstrip().endswith("failures=0"), line or chat[:4])


def entries(g):
    at = (2, TOP, 4)
    g.set(at, "buildcraftcore:engine[type=stone,facing=up]")
    g.aim(at)
    g.hold(6)
    check("短按不打开", "WP29" not in g.report(), "")
    g.hold()
    g.page(ENGINE, 0, "Stirling Engine")
    g.shot("hold-block.png")
    g.close_book()
    pipe = (4, TOP, 4)
    g.give("buildcrafttransport:gold_item")
    g.place(pipe, "buildcrafttransport:gold_item")
    g.stand(4, TOP, 2)
    g.aim(pipe)
    g.hold()
    g.page("buildcrafttransport:pipe/gold_item", 0)
    g.close_book()
    g.raw("look 0 -80")
    g.hold()
    g.page("contents", 0)
    g.close_book()
    g.slash("bcguide quarry")
    g.page("buildcraftbuilders:block/quarry", 0, "Quarry")
    g.close_book()
    g.slash("bcguide no_such_page")
    chat = str(g.raw("chat-log 3").get("chat", []))
    check("未知页面有提示", "no_such_page" in chat, chat)


def menus(g):
    """“?”打开对应页面，关闭后回到同一个机器界面，菜单没有关过。"""
    at = (2, TOP, 4)
    g.set(at, "buildcraftcore:engine[type=stone,facing=up]")
    g.stand(2, TOP, 2)
    g.raw("interact", *at, "north", "--hold", "0.3")
    g.wait(6)
    menu = g.raw("ui")
    g.shot("help-button.png")
    g.click(400, 88)
    g.page(ENGINE, 0, "Stirling Engine")
    g.close_book()
    after = g.raw("ui")
    check("回到机器界面", menu["screen"] == after["screen"] == "container" and
          menu["widgets"] == after["widgets"] and "slot-300" in json.dumps(after), after)
    g.do("key escape tap")


def items(g):
    g.command("gamemode survival")
    g.command("clear @s")
    g.give("buildcraftfactory:tank")
    g.raw("open-inventory")
    g.wait(130)
    slot = next(s for s in g.raw("ui")["widgets"]
                if (s.get("stack") or {}).get("item") == "buildcraftfactory:tank")
    a, b, w, h = slot["bounds"]
    x, y = int(a + w / 2), int(b + h / 2)
    g.do(f"scroll-at {x} {y} 0")
    g.shot("item-tooltip.png")
    g.raw("key g down")
    g.wait(5)
    g.shot("item-progress.png")
    g.wait(10)
    g.raw("key g up")
    g.page("buildcraftfactory:block/tank", 0, "Tank")
    g.shot("over-inventory.png")
    g.do("key escape tap")
    status = json.dumps(g.status())
    check("退回物品栏", "inventory" in status, status)
    g.do("key escape tap")


def scene(g):
    g.slash("bcguide energy")
    for _ in range(8):
        line = g.report()
        found = re.search(r"stirling_line\|@(\d+),(\d+) (\S+)\|", line)
        if found:
            break
        g.do("key right tap")
    check("找到立体图", found, line)
    x, y = BOOK[0] + int(found[1]), BOOK[1] + int(found[2])

    def pose():
        m = re.search(r"stirling_line\|@\d+,\d+ (\S+)\|", g.report())
        return m and m[1]

    home = pose()
    check("立体图已建好", home and home != "none", home)
    g.shot("scene.png")
    g.do(f"drag-at {x} {y} {x + 15} {y} {x + 30} {y + 10}")
    turned = pose()
    check("拖动旋转", turned != home, turned)
    g.do(f"scroll-at {x} {y} 2")
    zoomed = pose()
    check("滚轮缩放", zoomed.split("/")[2] != turned.split("/")[2], zoomed)
    g.shot("scene-turned.png")
    # 复位按钮在图的右上角。
    g.click(x + 76, y - 48)
    check("复位", pose() == home, pose())
    g.close_book()


def languages(g):
    for lang, shown, title in (("zh_cn", "zh_cn", "能量与引擎"), ("zh_tw", "zh_cn", "能量与引擎"), ("de_de", "en_us", "Energy and Engines"), ("en_us", "en_us", "Energy and Engines")):
        g.raw("options-set lang", lang)
        g.wait(60)
        g.lang = shown
        g.slash("bcguide energy")
        g.page("buildcraftlib:guide/energy", 0, title)
        g.close_book()


def pages(g):
    """两种语言把每篇教程翻完并截图，供目视检查排版和场景。"""
    source = (ROOT / "src/guide/en_us.tsv").read_text().splitlines()
    tutorials = [row.split("\t")[0] for row in source if "\tguide\ttutorial\t" in row]
    for lang in ("zh_cn", "en_us"):
        g.raw("options-set lang", lang)
        g.wait(60)
        for page in tutorials:
            name = page.split("/")[1]
            g.slash(f"bcguide {name}")
            lines = []
            for spread in range(12):
                line = g.report()
                lines.append(line)
                g.shot(f"page-{lang}-{name}-{spread}.png")
                shown = re.search(r" (\d+)/(\d+) ", line)
                if not shown or (int(shown[1]) + 1) * 2 >= int(shown[2]):
                    break
                g.do("key right tap")
            good = all(f"WP29 {lang} {page} {i}/" in line for i, line in enumerate(lines))
            check(f"{lang} {name}", good and "none|" not in "".join(lines), lines[-1])
            g.close_book()


def perf(g):
    """有立体图的页面：打开、首画和拖动的回调峰值，以及打开时的帧时间。"""
    g.raw("look 0 -60")
    g.wait(20)
    assert g.bc("perf", 100) == "profiling 100 ticks"
    assert g.bc("guidetrace") == "trace started"
    trace = [g.bc("guidedrain")]
    g.slash("bcguide mining")
    for _ in range(3):
        g.do("key right tap")
    g.do("drag-at 234 190 260 200")
    g.close_book()
    trace.append(g.bc("guidepeak"))
    peaks = [int(n) / 1e6 for n in re.findall(r'": (\d+)', " ".join(trace))]
    check("回调峰值 ms", "screen_render_post" in " ".join(trace) and peaks and max(peaks) < 50, trace[-1])
    g.slash("bcguide mining")
    g.do("key right tap")
    frame = g.raw("bench 3 raw", timeout=60)
    (OUT / "perf.json").write_text(json.dumps(dict(trace=trace, frames=frame), indent=2) + "\n")
    check("打开帧 p95 ms", frame["p95_ms"] <= 5, frame["p95_ms"])
    g.close_book()


PARTS = dict(audit=audit, entries=entries, menus=menus, items=items, scene=scene, lang=languages, pages=pages, perf=perf)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--task", default="sdk")
    parser.add_argument("--only", default=",".join(PARTS))
    opt = parser.parse_args()
    parts = opt.only.split(",")
    assert set(parts) <= set(PARTS)
    OUT.mkdir(exist_ok=True, parents=True)
    log = OUT / "client.log"
    log.write_text("")
    with (OUT / "run.log").open("w") as stream:
        g = Game(opt.task, stream)
        g.window = (1280, 720)
        g.scale = 2
        try:
            g.start()
            g.new_world("guide")
            g.raw("options-set chatVisibility 0")
            for part in parts:
                g.raw("options-set lang en_us")
                g.lang = "en_us"
                PARTS[part](g)
        finally:
            g.quit()
            raw = log.read_text(errors="replace")
            check("无停组", "stopped its group" not in raw, [l for l in raw.splitlines() if "stopped its group" in l])
            (OUT / "checks.json").write_text(json.dumps(wp29.checks, ensure_ascii=False, indent=2) + "\n")
    assert all(c["ok"] for c in wp29.checks)


if __name__ == "__main__":
    main()
