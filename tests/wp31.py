#!/usr/bin/env python3
"""WP31 实机验收。只在 bc103 槽位内运行。"""

import argparse
import re
import json
from pathlib import Path
import wp09 as w

ROOT = w.ROOT
OUT = w.EVIDENCE = ROOT / "evidence/wp31"
P = (0, 200, 8)
KIND = "forestry_propolis"
PIPE = "buildcraftcompat:pipe_item_propolis"


def check(label, actual, expected):
    print(label, actual, flush=True)
    assert actual == expected, (label, actual, expected)


def craft(g):
    g.command("clear")
    g.setblock((3, 200, 0), "minecraft:crafting_table")
    ingredients = [
        "buildcraftcompat:propolis",
        "minecraft:cyan_stained_glass",
        "minecraft:diamond",
    ]
    for item in ingredients:
        g.raw("give", item, 1)
    g.stand(3.5, 200, 2.5)
    g.look_at((3.5, 200.5, 0.5))
    g.click()
    check("工作台", g.raw("screen").get("craft_size"), 3)
    for i, item in enumerate(ingredients):
        inv = g.raw("inventory")
        slot = next(
            s["slot"] for s in inv["hotbar"] + inv["main"] if s.get("item") == item
        )
        g.raw("click-slot", slot)
        g.wait(2)
        g.raw("click-slot", 100 + i)
        g.wait(2)
    result = next(s for s in g.raw("screen")["slots"] if s["slot"] == 200)
    check("合成", (result["item"], result["count"]), (PIPE, 8))
    g.raw("click-slot", 200)
    g.wait(2)
    g.raw("click-slot", 0)
    g.wait(2)
    g.raw("close")
    g.wait(3)
    check("取出", g.raw("inventory")["counts"].get(PIPE), 8)


def open_pipe(g):
    g.stand(0.5, 200, 5.5)
    g.look_at((0.5, 200.5, 8.5))
    check("开窗准星", g.raw("state")["looking_at"]["block"]["pos"], list(P))
    g.click()
    g.wait(3)
    check("打开管道菜单", g.status()["screen"] in ("inventory", "container"), True)


def route(g):
    craft(g)
    g.stand(0.5, 200, 5.5)
    g.raw("key", "1", "tap")
    g.look_at((0.5, 200.0, 8.5))
    g.click()
    check("放置", "kind=" + KIND in g.block(*P), True)
    g.command("clear")
    east = (2, 200, 8)
    south = (0, 200, 9)
    g.setblock((1, 200, 8), w.pipe("stone_item"))
    for pos in (east, south):
        g.setblock(pos, "minecraft:chest")
    open_pipe(g)
    g.raw("scroll-at", 410, 79, 0)
    g.wait(2)

    def compare(state, shot):
        tag = "pipe_propolis"
        rect = w.ui_compare(
            tag,
            w.BASELINE / tag / (state + "-window.png"),
            shot,
            (214, 69, 212, 222),
            ROOT / "assets/buildcraftcompat/textures/gui/filter.png",
            [(0, 0, 212, 222)],
        )[0]
        if state == "active":
            for suffix in (".json", "-compare.png", "-diff.png"):
                (OUT / (tag + suffix)).replace(OUT / (tag + "-active" + suffix))
        print(state, rect, flush=True)
        return rect

    empty = g.shot("pipe.png")
    g.raw("click-at 266 95")
    g.wait(3)
    g.raw("scroll-at 410 79 0")
    g.wait(2)
    active = compare("active", g.shot("selector.png"))
    rect = compare("empty", empty)
    # 在下方第一行检索，点选唯一结果，再用右键恢复。
    g.raw("click-at 347 211")
    g.raw("type drone")
    g.wait(3)
    g.shot("filter-search.png")
    g.raw("click-at 234 227")
    g.wait(3)
    assert re.search(r"\[B;\s*6b", str(g.command("data get block 0 200 8 rules")), re.I)
    g.raw("click-at 266 95 right")
    g.wait(3)
    assert re.search(r"\[B;\s*0b", str(g.command("data get block 0 200 8 rules")), re.I)
    g.raw("close")
    g.wait(3)
    open_pipe(g)
    select(g, 3, 1)
    select(g, 5, 2)
    g.shot("rules.png")
    g.raw("close")
    g.wait(3)
    print(g.command("data get block 0 200 8"), flush=True)
    g.bc("inject", *P, "west", 7, "minecraft:gold_ingot", 500)
    g.wait(40)
    check(
        "优先出口",
        (g.chest(east, "minecraft:gold_ingot"), g.chest(south, "minecraft:gold_ingot")),
        (7, 0),
    )
    # 两堆同一种物品只改变个体阶段。检验物品组件确实进入真实管道路由。
    open_pipe(g)
    select(g, 5, 6)
    g.raw("close")
    g.wait(3)
    for stage, count, expected in [("queen", 4, (0, 4)), ("drone", 9, (9, 4))]:
        stack = (
            'minecraft:paper[minecraft:custom_data={"buildcraftcompat:individual":'
            '{stage:"' + stage + '",active:"A",inactive:"B"}}]'
        )
        assert f"injected {count} " in g.bc("inject", *P, "west", count, stack, 500)
        g.wait(18)
        check(
            "个体分流 " + stage,
            (g.chest(east, "minecraft:paper"), g.chest(south, "minecraft:paper")),
            expected,
        )
    g.raw("give minecraft:apple 1")
    g.wait(3)
    open_pipe(g)
    select(g, 5, 3)
    g.raw("click-slot 0")
    g.wait(3)
    g.raw("click-at", 214 + 88, 69 + 26 + 18 * 5)
    g.wait(4)
    g.raw("click-slot 0")
    g.wait(3)
    g.shot("sample.png")
    g.raw("close")
    g.wait(3)
    check("样本不消耗", g.raw("inventory")["counts"]["minecraft:apple"], 1)
    totals = {}
    for item, n in [
        ("apple", 3),
        ("clay_ball", 1),
        ("iron_ingot", 6),
        ("apple", 2),
        ("clay_ball", 4),
    ]:
        item = "minecraft:" + item
        totals[item] = totals.get(item, 0) + n
        g.bc("inject", *P, "west", n, item, 500)
        g.wait(18)
        expected = (totals[item], 0) if item == "minecraft:apple" else (0, totals[item])
        check("样本分流 " + item, (g.chest(east, item), g.chest(south, item)), expected)
    assert rect["pixel_match"] >= 0.97, rect
    assert active["pixel_match"] >= 0.97, active


def select(g, face, rule):
    g.raw("click-at", 214 + 52, 69 + 26 + 18 * face)
    g.wait(2)
    index = {0: 4, 1: 2, 2: 6, 3: 17, 6: 5}[rule]
    g.raw("click-at", 214 + 20 + 16 * (index % 11), 69 + 158 + 16 * (index // 11))
    g.wait(3)


def aim(g, pos, here):
    g.stand(*here)
    g.look_at(tuple(v + 0.5 for v in pos))
    g.wait(3)
    target = g.raw("state")["looking_at"]["block"]
    check("准星", target["pos"], list(pos))


def report(g, pos, here, name, *expected):
    aim(g, pos, here)
    g.wait(6)
    line = g.bc("sight")
    g.shot(name + ".png")
    check(name + " 提示", all(t in line for t in (str(list(pos)), *expected)), True)
    from PIL import Image

    image = Image.open(OUT / (name + ".png")).convert("RGB")
    # HUD 顶框与白色标题在同一截屏中出现。
    check(name + " 面板", image.getpixel((640, 10)), (172, 131, 220))
    assert (255, 255, 255) in set(image.crop((160, 20, 1120, 39)).getdata())
    return line


def hud(g):
    g.command("clear")
    g.setblock(P, w.pipe(KIND))
    g.setblock((1, 200, 8), w.pipe("stone_item"))
    g.setblock((0, 200, 9), "minecraft:chest")
    g.wait(5)
    g.bc("inject", *P, "west", 13, "minecraft:apple", 1)
    report(
        g,
        P,
        (0.5, 200, 5.5),
        "pipe-hud",
        "Pipe: buildcraftcompat:forestry_propolis",
        "Connections: 2",
        "Items in transit: 13",
        "Mass: 0.20 kpg",
    )
    g.raw("key shift down")
    try:
        g.wait(4)
        g.look_at((0.5, 200.5, 8.5))
        g.wait(6)
        check("潜行准星", g.raw("state")["looking_at"]["block"]["pos"], list(P))
        detail = g.bc("sight")
        g.shot("details.png")
        assert (
            "east: pipe" in detail and "south: tile" in detail and "fragile=" in detail
        ), detail
    finally:
        g.raw("key shift up")
    engine = (4, 200, 7)
    g.setblock(engine, "buildcraftcore:engine[type=stone]")
    engine_line = report(
        g,
        engine,
        (4.5, 200, 4.5),
        "engine",
        "Engine: Stirling",
        "Stage: Blue",
        "Heat: ",
        "Redstone: No",
        "MJ",
        "Mass: 1.50 kpg",
    )
    assert "mB" not in engine_line, engine_line
    tank = (-3, 200, 6)
    g.setblock(tank, "buildcraftfactory:tank")
    report(g, tank, (-2.5, 200, 3.5), "tank", "0 / 16000 mB", "Mass: 0.50 kpg")
    assert "put=16000" in g.bc("fluid", "put", *tank, "water", 16000)
    g.wait(6)
    report(
        g,
        tank,
        (-2.5, 200, 3.5),
        "tank-full",
        "minecraft:water 16000 / 16000 mB",
        "Mass: 1.00 kpg",
    )
    g.raw("look", 0, -80)
    g.wait(4)
    check("移开准星", g.bc("sight"), "none")


def guide(g):
    g.command("clear")
    g.raw("give", "buildcraftlib:guide", 1)
    g.raw("key 1 tap")
    g.raw("look 0 -60")
    g.click()
    g.wait(3)
    for action in ("click-at 167 66", "type propolis", "key f4 tap"):
        g.raw(action)
        g.wait(3)
    g.shot("search.png")
    assert "Apiarist's Pipe" in str(g.raw("chat-log 1"))
    g.raw("click-at 206 118")
    g.wait(3)
    g.raw("key f4 tap")
    g.wait(3)
    g.shot("guide.png")
    line = str(g.raw("chat-log 1"))
    assert (
        "buildcraftcompat:pipe/forestry_propolis" in line
        and "buildcraftcompat:pipe_item_propolis" in line
    ), line
    g.raw("key escape tap")
    g.wait(3)


def persist(g):
    g.command("clear")
    g.setblock(P, w.pipe(KIND))
    # forget 会保留有货的记录，空管才会在卸载时移除。
    g.setblock((6, 200, 11), w.pipe("stone_item"))
    east = (1, 200, 8)
    g.setblock(east, "minecraft:chest")
    open_pipe(g)
    select(g, 5, 2)
    g.raw("close")
    g.wait(3)
    g.bc("inject", *P, "west", 11, "minecraft:emerald", 1)
    g.wait(24)

    def saved():
        line = " ".join(g.command("data get block 0 200 8 rules"))
        assert re.search(r"0[Bb]?,\s*2[Bb]?\]", line), line
        check("同区块空管已加载", g.stats()["pipes"], 2)
        check("管内物品", g.stats()["items"], 11)
        assert "Items in transit: 11" in g.bc("sight")

    aim(g, P, (0.5, 200, 5.5))
    g.wait(6)
    saved()
    g.raw("tp 1000 220 1000")
    for _ in range(40):
        g.wait(10)
        if g.stats()["pipes"] == 1:
            break
    check("确已卸载", g.stats()["pipes"], 1)
    check("卸载保留货物", g.stats()["items"], 11)
    g.raw("tp 0.5 200 5.5")
    g.wait(20)
    aim(g, P, (0.5, 200, 5.5))
    g.wait(6)
    saved()
    g.quit()
    g.start()
    g.open_world(g.worlds[-1])
    aim(g, P, (0.5, 200, 5.5))
    g.wait(6)
    saved()
    for _ in range(55):
        if g.chest(east, "minecraft:emerald") == 11:
            break
        g.wait(10)
    check("重进后抵达", g.chest(east, "minecraft:emerald"), 11)
    check("送达后管内清空", g.stats()["items"], 0)
    assert "Items in transit" not in g.bc("sight")
    g.command("gamemode survival")
    g.raw("give", "minecraft:diamond_pickaxe", 1)
    g.wait(4)
    aim(g, P, (0.5, 200, 5.5))
    g.raw("mouse left down")
    try:
        for _ in range(15):
            g.wait(2)
            if g.block(*P) == "minecraft:air":
                break
    finally:
        g.raw("mouse left up")
    check("拆除", g.block(*P), "minecraft:air")
    g.stand(0.5, 200, 8.5)
    g.wait(14)
    check("拾取", g.raw("inventory")["counts"].get(PIPE), 1)
    g.command("gamemode creative")


def perf(g, mode="perf"):
    import statistics
    import wp17

    g.command("clear")
    # 计时池每线程 4096 条、十刻轮转。保持相同渲染负载并检查计时没有漏记。
    g.raw("options-set maxFps 120")
    g.stand(0.5, 200, 4.5)
    g.raw("look 0 -60")
    position = g.player()["position"]
    points = [
        (x * 3 + dx, 200, z * 3 + dz)
        for x in range(-2, 2)
        for z in range(3, 7)
        for dx, dz in ((0, 0), (1, 0), (1, 1), (0, 1))
    ]

    def setup(kind, full):
        g.raw("fill -6 200 9 4 200 19 minecraft:air")
        g.wait(5)
        g.raw("command kill @e[type=item]")
        check("清场", g.stats()["pipes"], 0)
        if not kind:
            return
        for p in points:
            g.setblock(p, w.pipe(kind))
        g.wait(10)
        check("管数", g.stats()["pipes"], 64)
        if full:
            # 先完成所有配置。两种管都连续注入，不在注入期间额外穿插命令。
            if kind == KIND:
                for p in points:
                    assert g.bc("pipe", "unfiltered", *p) == "open"
            for p in points:
                assert "injected 64" in g.bc(
                    "inject", *p, "up", 64, "minecraft:gold_ingot", 100
                )
        g.wait(25)

    def window(kind, full):
        n = 4096 if full else 0
        check("窗口管数", g.stats()["pipes"], 64 if kind else 0)
        check("窗口前", g.stats()["items"], n)
        check("窗口位置", g.player()["position"], position)
        ticks = 240
        assert g.bc("perf", ticks) == f"profiling {ticks} ticks"
        g.wait(ticks + 5)
        r = wp17.profile_report(g, ticks)
        assert "level_tick_post" in r["hooks"]
        r["dropped"] = int(g.bc("profiledrops"))
        check("计时漏记", r["dropped"], 0)
        check("钩子解析", len(r["hooks"]), r["line"].count("total_ms="))
        check("窗口后", g.stats()["items"], n)
        check("结束位置", g.player()["position"], position)
        check("结束管数", g.stats()["pipes"], 64 if kind else 0)
        # 该钩子每维度调用一次。按服务端刻数归一，保留其余钩子供排查。
        r["ms"], hook = wp17.tick_ms(r)
        assert hook and hook["calls"] >= ticks and hook["total_ms"] > 0
        return r

    def paired(base, full):
        # 同 WP29 的 ABBA 窗口，两端基线包围被测样本。各场景累计 480 刻。
        setup(base, full)
        first = window(base, full)
        setup(KIND, full)
        tested = [window(KIND, full), window(KIND, full)]
        setup(base, full)
        reference = [first, window(base, full)]

        def combine(parts):
            return {"ms": statistics.mean(p["ms"] for p in parts), "parts": parts}

        return combine(reference), combine(tested)

    rows = []
    if mode != "peak":
        for i in range(3):
            data = {}
            data["empty"], data["idle"] = paired(None, False)
            data["idle_delta"] = data["idle"]["ms"] - data["empty"]["ms"]
            if mode == "perf":
                data["stone"], data["full"] = paired("stone_item", True)
                data["full_delta"] = data["full"]["ms"] - data["stone"]["ms"]
            rows.append(data)
            print("空闲配对", i + 1, data["empty"]["ms"], data["idle"]["ms"],
                  data["idle_delta"], flush=True)
            (OUT / f"{mode}.json").write_text(json.dumps(rows, indent=2))

        # 服务端计时全部结束后，独立测同一视角下实际可见的 64 根管。
        g.raw("options-set maxFps 260")
        g.look_at((0.5, 200.5, 14.5))
        frames = []
        for i in range(3):
            pair = {}
            for label, kind in (("empty", None), ("idle", KIND)):
                setup(kind, False)
                check("帧测位置", g.player()["position"], position)
                pair[label] = g.bench(3)
                assert pair[label]["frames"] > 0 and pair[label]["frame_p95_ms"] > 0
            frames.append(pair)
            (OUT / "frames.json").write_text(json.dumps(frames, indent=2))
        g.raw("options-set maxFps 120")
        median = statistics.median(d["idle_delta"] for d in rows)
        print("空闲差值中位数 ms/tick", median, flush=True)
        if mode == "idle":
            assert median <= 0.05, rows
            return
    setup(KIND, True)
    check("峰值场景", g.stats()["items"], 4096)
    assert g.bc("perf", 60) == "profiling 60 ticks"
    assert g.bc("guidetrace") == "trace started"
    trace = []
    # 高帧率时五刻即可填满 4096 条缓冲，每刻排空，覆盖至少同样的 25 刻。
    for i in range(25):
        g.wait(1)
        trace.append(g.bc("guidepeak" if i == 24 else "guidedrain"))
    (OUT / "trace.json").write_text(json.dumps(trace, indent=2))
    assert all(0 < int(re.search(r"samples=(\d+)", s)[1]) < 4096 for s in trace)
    assert "level_tick_post" in " ".join(trace)
    assert max(map(int, re.findall(r'": (\d+)', " ".join(trace)))) < 50000000
    if mode == "peak":
        return
    assert median <= 0.05
    assert statistics.median(d["full_delta"] for d in rows) <= 0.2


def main():
    global OUT
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp31")
    parser.add_argument("--only", default="route,hud,guide,persist,perf")
    args = parser.parse_args()
    if args.only == "idle":
        OUT = w.EVIDENCE = OUT / "idle"
    OUT.mkdir(exist_ok=True, parents=True)
    for old in OUT.glob("failure*.png"):
        old.unlink()
    for name in ("client.log", "commands.log"):
        (OUT / name).unlink(missing_ok=True)
    g = w.Game(args.task)
    try:
        g.start()
        failures = []
        for part in args.only.split(","):
            g.new_world("wp31-" + part)
            try:
                {
                    "route": route,
                    "hud": hud,
                    "guide": guide,
                    "persist": persist,
                    "perf": perf,
                    "peak": lambda g: perf(g, "peak"),
                    "idle": lambda g: perf(g, "idle"),
                }[part](g)
            except Exception:
                import traceback

                traceback.print_exc()
                g.shot("failure-" + part + ".png")
                failures.append(part)
                assert "stopped its group" not in (OUT / "client.log").read_text(
                    errors="replace"
                )
        g.quit()
        assert not failures, failures
    except BaseException:
        if g.running():
            g.shot("failure.png")
        raise
    finally:
        g.stop()
        assert "stopped its group" not in (OUT / "client.log").read_text(
            errors="replace"
        )


if __name__ == "__main__":
    main()
