#!/usr/bin/env python3
"""WP18 实机验收，使用独立任务目录。"""

import argparse
import gzip
import json
import re
import shutil
import statistics
import subprocess
import time
import zipfile
from pathlib import Path

import wp05
from wp18_save import Save, census

OUT = Path(__file__).resolve().parents[1] / "evidence/wp18"
wp05.EVIDENCE = OUT
OIL = "buildcraftenergy:oil"
SOURCE = OIL + "[level=0]"
SPOUT = "buildcraftenergy:spout_oil"
SPOUT_SOURCE = SPOUT + "[level=0]"
SEED = 25890
X, Z = 368, 287


class Game(wp05.Game):
    def start(self):
        assert not self.running()
        self.output = open(OUT / "client.log", "a")
        self.process = subprocess.Popen(
            [str(wp05.ROOT / "scripts/run.sh"), self.task, "--no-pause", "--pregen"],
            stdout=self.output,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        self.hdb.ready(120)
        for k, v in (
            ("tutorialStep", "none"),
            ("chatVisibility", "2"),
            ("lang", "en_us"),
            ("enableVsync", "false"),
            ("maxFps", "260"),
        ):
            self.raw("options-set", k, v)

    def raw(self, *words, **kwargs):
        if (OUT / "client.log").exists() and "stopped its group" in (OUT / "client.log").read_text(
            errors="replace"
        ):
            raise AssertionError("模组停组")
        return super().raw(*words, **kwargs)

    def world(self, name, seed=SEED):
        if self.in_world():
            self.title()
        self.raw("open", name, seed, "creative", timeout=120)
        self.hdb.loaded(300)
        self.command("time set noon")
        self.command("weather clear")
        self.command("gamerule minecraft:advance_time false")

    def visit(self, x, z):
        self.command(f"tp @s {x + 0.5} 180 {z + 0.5}")
        self.hdb.loaded(120)
        # A long teleport can finish before the server starts simulating
        # this column. The bottom of these stock overworlds is bedrock.
        for _ in range(120):
            self.wait(5)
            if self.scan(x, -64, z, x, -64, z):
                break
        else:
            raise AssertionError(f"unloaded column {x},{z}")
        self.wait(10)

    def scan(self, x, y, z, a, b, c):
        result = {}
        step = 32768 // ((a - x + 1) * (c - z + 1))
        for low in range(y, b + 1, step):
            box = (x, low, z, a, min(low + step - 1, b), c)
            for i, j, k, state in self.raw("simulation blocks", *box)["blocks"]:
                result[i, j, k] = state
        return result

    def hold(self, item, count=1):
        self.command("clear")
        self.raw("give", item, count)
        self.wait(4)
        self.raw("select", item)
        self.wait(4)

    def held(self):
        return (self.raw("inventory").get("held") or {}).get("item")


def chain(g):
    g.world("Wp18Chain")
    g.visit(X, Z)
    column = g.scan(X, -64, Z, X, 200, Z)
    g.say(str([(pos, state) for pos, state in column.items() if state not in (SOURCE, SPOUT_SOURCE)][:12]))
    assert column.get((X, -41, Z)) == SPOUT_SOURCE, column.get((X, -41, Z))
    top = max(y for (_, y, _), state in column.items() if state in (SOURCE, SPOUT_SOURCE))
    assert top >= 62 + 32
    g.put((X + 1, top, Z), "minecraft:glass")
    g.stand(X + 1, top + 1, Z)
    g.wait(20)
    g.command("gamemode survival")
    g.hold("minecraft:bucket")
    g.look(90, 60)
    g.wait(3)
    g.shot("取油.png")
    assert g.held() == "minecraft:bucket"
    g.raw("use-item")
    g.wait(6)
    assert g.held() == OIL + "_bucket" and g.block_at((X, top, Z)) not in (SOURCE, SPOUT_SOURCE)
    tank = X + 1, top + 1, Z - 2
    g.put(tank, "buildcraftfactory:tank")
    g.raw("interact", *tank, "south")
    g.wait(8)
    info = g.command("bc tank info %d %d %d" % tank)[-1]
    assert "local=buildcraftenergy:oil:1000/" in info and g.held() == "minecraft:bucket", info
    g.shot("装罐.png")
    g.say("自然油井取桶装罐通过")


def dump(name, obj):
    (OUT / (name + ".json")).write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n")


def pregen(g, radius=528):
    g.raw("options-set", "chatVisibility", "0")
    reply = g.raw("command", f"pregen start {radius} square 0 0")
    g.say(str(reply))
    assert "chunk" in str(reply).lower(), reply
    end = time.monotonic() + 500
    while time.monotonic() < end:
        time.sleep(2)
        for line in g.raw("messages", 8)["chat"]:
            match = re.search(r"Done.*?(\d+) of (\d+) chunks .*?([\d.]+) chunks/s", line)
            if match:
                assert int(match[1]) == int(match[2]) == (2 * (radius // 16) + 1) ** 2
                g.say(line)
                g.raw("options-set", "chatVisibility", "2")
                return 1000 / float(match[3])
    raise AssertionError("预生成未完成")


def survey(g):
    g.world("Wp18Survey")
    ms = pregen(g)
    g.title()
    report = census(Save(g, "Wp18Survey"))
    dump("普查", dict(report, 每区块毫秒=ms))


def persist(g):
    g.world("Wp18Persist")
    g.visit(X, Z)
    blocks = g.scan(X, -64, Z, X, -48, Z)
    (spring,) = [p for p, v in blocks.items() if v.startswith("buildcraftcore:spring[type=oil")]
    command = "bc spring %d %d %d" % spring

    def read():
        info = g.command(command)[-1]
        match = re.search(r"loaded=true total=(\d+) next=(\d+) time=(\d+)", info)
        assert match, info
        total, due, now = map(int, match.groups())
        # 井心地表 71，纯几何总量等于海面基准加 9 层十字截面。
        assert total == 4584 + 9 * 5 and 0 < due - now <= 6000, info
        return total, due

    initial = read()
    g.visit(X + 1536, Z - 912)
    for _ in range(60):
        info = g.command(command)[-1]
        if "loaded=false" in info:
            break
        g.wait(10)
    assert "loaded=false" in info, info
    g.visit(X, Z)
    assert read() == initial
    g.raw("save")
    g.quit()
    g.start()
    g.world("Wp18Persist")
    g.visit(X, Z)
    assert read() == initial


def picture(g, name, x, z, y):
    g.raw("camera pose", x + 22, y + 17, z + 31, 145, 27)
    g.wait(10)
    g.shot(name + ".png")
    g.raw("camera off")


def snapshot(g, name):
    g.visit(X, Z)
    blocks = g.scan(X - 12, -64, Z - 11, X + 11, 159, Z + 13)
    # 只比较生成的源和泉，流动等级取决于实际经过的流体刻。
    assert SOURCE not in blocks.values(), "井下出现普通油源"
    sources = {p for p, v in blocks.items() if v == SPOUT_SOURCE}
    springs = {p for p, v in blocks.items() if v.startswith("buildcraftcore:spring[type=oil")}
    assert len(springs) == 1, springs
    sphere = {
        (X + i, -41 + j, Z + k)
        for i in range(-9, 10)
        for j in range(-9, 10)
        for k in range(-9, 10)
        if i * i + j * j + k * k <= 81
    }
    assert sphere <= sources, sorted(sphere - sources)[:15]
    top = max(y for x, y, z in sources if (x, z) == (X, Z))
    assert all((X, y, Z) in sources for y in range(-41, top + 1))
    # 覆盖最远地表枝条，用非对称边界检查各区块。
    surface = g.scan(X - 45, 40, Z - 46, X + 46, top + 2, Z + 45)
    assert SOURCE not in surface.values(), "地表出现普通油源"
    sources.update(p for p, v in surface.items() if v == SPOUT_SOURCE)
    g.say(str({(x, z): [surface.get((x, y, z)) for y in range(69, 75)] for x, z in [(372, 273), (370, 286)]}))
    g.say(f"{name} 油源 {len(sources)}，泉 {springs}，柱顶 {top}")
    with gzip.GzipFile(OUT / (name + ".json.gz"), "wb", mtime=0) as f:
        f.write(json.dumps(sorted(sources | springs)).encode())
    return sources, springs, top


def order(g):
    g.world("Wp18Spiral")
    for x, z in [(X - 152, Z - 110), (X - 124, Z + 97), (X + 85, Z + 88), (X + 76, Z - 48)]:
        g.visit(x, z)
    reference = snapshot(g, "螺旋")
    picture(g, "自然喷泉", X, Z, reference[2] - 16)
    g.world("Wp18Other", SEED + 1)
    g.visit(X, Z)
    assert g.block_at((X, -41, Z)) not in (SOURCE, SPOUT_SOURCE)
    g.world("Wp18Jump")
    g.visit(X + 192, Z + 135)
    assert snapshot(g, "远跳") == reference
    g.world("Wp18Resume")
    g.visit(X - 128, Z - 10)
    g.raw("save")
    g.title()
    save = Save(g, "Wp18Resume")
    chunks = {(x >> 4, z >> 4) for x, y, z in reference[0]}
    before = {c for c in chunks if save.chunk(*c)}
    g.say(f"存盘前油田区块 {sorted(before)}，重进需补 {sorted(chunks - before)}")
    assert before and chunks - before
    g.quit()
    g.start()
    g.world("Wp18Resume")
    assert snapshot(g, "重进") == reference


def variant(g, mode):
    # 仅修改独立任务中的副本。停客户端后切换结构定义，保留其余所有模组内容。
    g.quit()
    hmod = g.dir / "horizon-mods/buildcraft.hmod"
    original = g.dir / "wp18-original.hmod"
    if not original.exists():
        shutil.copyfile(hmod, original)
    if mode == "stock":
        shutil.copyfile(original, hmod)
    else:
        with zipfile.ZipFile(original) as src, zipfile.ZipFile(hmod, "w") as out:
            for info in src.infolist():
                path = info.filename
                if mode == "off" and path.startswith("data/buildcraftenergy/worldgen/structure_set/oil_v1_"):
                    continue
                data = src.read(info)
                if (
                    mode == "lake"
                    and path.startswith("data/buildcraftenergy/worldgen/structure/oil_v1_")
                    and "buildcraft:excessive" in json.loads(data)
                ):
                    obj = json.loads(data)
                    obj.update({"buildcraft:lakes": True, "buildcraft:biome_bonus": 3})
                    data = json.dumps(obj).encode()
                out.writestr(info, data)
    shutil.rmtree(g.dir / ".horizon-cache", ignore_errors=True)
    g.start()


def lake(g):
    variant(g, "lake")
    try:
        g.world("Wp18Lake")
        pregen(g)
        g.title()
        report = census(Save(g, "Wp18Lake"), True)
        dump("沉积配置", report)
        _, x, z, _ = next(row for row in report["起点"].values() if row[0] == "P")
        g.world("Wp18Lake")
        g.visit(x, z)
        blocks = g.scan(x - 6, 40, z - 6, x + 6, 150, z + 6)
        assert sum(v == SPOUT_SOURCE for v in blocks.values()) > 50
        picture(g, "沉积油湖", x, z, max(j for (_, j, _), v in blocks.items() if v == SPOUT_SOURCE))
    finally:
        variant(g, "stock")


def performance(g):
    data = {"stock": [], "off": []}
    try:
        for i in range(3):
            for mode in ["stock", "off"] if i % 2 == 0 else ["off", "stock"]:
                variant(g, mode)
                g.world("Wp18" + mode + str(i))
                data[mode].append(pregen(g))
                g.title()
                dump("生成耗时", data)
    finally:
        variant(g, "stock")
    assert statistics.median(data["stock"]) <= statistics.median(data["off"]) * 1.10, data


def trace(g, stop=True):
    line = g.command("bc oiltrace stop" if stop else "bc oiltrace take")[-1]
    calls = int(re.search(r"calls=(\d+)", line)[1])
    peaks = json.loads(line.split("peaks_ns=")[1])
    if stop:
        g.say(str(peaks))
    assert 0 < calls < 4096 and 0 < max(peaks.values()) < 50_000_000, line
    return peaks


def arena(g, name):
    g.world("Wp18" + name)
    g.visit(8, 8)
    g.raw("fill", 0, 179, 0, 31, 179, 31, "minecraft:stone")
    g.stand(8, 180, 8)
    g.raw("options-set", "inactivityFpsLimit", "minimized")


def sprint(g, ticks):
    start = int(re.search(r"\d+", g.command("time query gametime")[-1])[0])
    g.command(f"tick sprint {ticks}")
    deadline = time.monotonic() + 240
    while time.monotonic() < deadline:
        time.sleep(0.5)
        now = int(re.search(r"\d+", g.command("time query gametime")[-1])[0])
        if now >= start + ticks:
            return
    raise AssertionError("加速刻未完成")


def springs(g):
    arena(g, "Spring")
    pos = (8, 180, 6)
    g.hold("buildcraftcore:spring_water")
    g.raw("interact", 8, 179, 6, "up")
    g.wait(8)
    assert g.block_at(pos).startswith("buildcraftcore:spring[type=water")
    assert g.block_at((8, 181, 6)).startswith("minecraft:water[level=0")
    g.put(pos, "minecraft:air")
    g.raw("fill", 0, 180, 0, 31, 188, 31, "minecraft:air")
    g.hold("buildcraftcore:spring_oil")
    g.raw("interact", 8, 179, 6, "up")
    g.wait(4)
    assert g.block_at(pos).startswith("buildcraftcore:spring[type=oil")
    # 每口泉上方单格井壁隔开，防止一次命中挡住邻居的下一次抽样。
    g.raw("fill", 1, 180, 10, 26, 181, 27, "minecraft:stone")
    wells = [(x, 180, z) for x in range(2, 26, 2) for z in range(11, 27, 2)]
    for x, y, z in wells:
        g.raw("setblock", x, y, z, "buildcraftcore:spring[type=oil]")
        g.raw("setblock", x, y + 1, z, "minecraft:air")

    def filled():
        rows = g.scan(1, 181, 10, 26, 181, 27)
        return [(x, z) for x, y, z in wells if rows.get((x, y + 1, z)) == SOURCE]

    assert g.command("bc oiltrace start")[-1] == "started"
    for i in range(3):
        g.wait(2)
        assert "block_entity_tick" in trace(g, stop=i == 2)
    assert not filled()
    g.put((8, 181, 6), "minecraft:stone")
    samples = []
    for turn in range(2):
        sprint(g, 6010)
        sample = filled()
        samples.append(sample)
        dump("泉产量", samples)
        assert 0 < len(sample) < len(wells) and g.block_at((8, 181, 6)) == "minecraft:stone"
        for x, z in sample:
            g.raw("setblock", x, 181, z, "minecraft:air")
    assert abs(sum(map(len, samples)) - 24) <= 4 * (24 * 7 / 8) ** 0.5
    g.shot("泉.png")


def idle(g):
    arena(g, "Idle")
    pos = (8, 180, 6)

    def window():
        assert "profiling 120 ticks" in g.command("bc perf 120")[-1]
        g.wait(130)
        line = g.command("bc perf")[-1]
        assert "ticks=120 running=false" in line, line
        hooks = {key: float(v) for key, v in re.findall(r"([a-z_]+) calls=\d+ total_ms=([\d.]+)", line)}
        assert "level_tick_post" in hooks
        return {
            "总量": sum(
                v
                for k, v in hooks.items()
                if not k.startswith(
                    ("client_", "render_", "draw_", "screen_", "gui_", "submit_", "block_highlight")
                )
            )
            / 120,
            "钩子": hooks,
        }

    pairs = []
    for i in range(3):
        g.put(pos, "minecraft:air")
        empty = window()
        g.put(pos, "buildcraftcore:spring[type=oil]")
        assert g.block_at(pos).startswith("buildcraftcore:spring[type=oil")
        spring = window()
        assert "block_entity_tick" in spring["钩子"], spring
        pairs.append([empty, spring, spring["总量"] - empty["总量"]])
        dump("空闲", pairs)
    assert statistics.median(row[2] for row in pairs) <= 0.1


def gel(g):
    arena(g, "Gel")
    g.command("gamerule minecraft:random_tick_speed 0")
    g.raw("fill", 5, 179, 2, 11, 180, 7, "minecraft:stone")
    g.raw("fill", 7, 180, 4, 9, 180, 6, "minecraft:water")
    g.stand(8, 181, 7)
    g.command("gamemode survival")
    g.hold("buildcraftfactory:water_gel", 2)
    g.look(180, 60)
    g.wait(3)
    g.raw("use-item")
    g.wait(4)
    assert g.block_at((8, 180, 6)).startswith("buildcraftfactory:water_gel[stage=spread_0")
    assert g.raw("inventory")["counts"]["buildcraftfactory:water_gel"] == 1
    g.shot("凝胶初态.png")
    assert g.command("bc oiltrace start")[-1] == "started"
    g.command("gamerule minecraft:random_tick_speed 512")
    # 首次随机刻没有固定相位。连续读取并清空缓冲区，逐窗检查上限，覆盖原有的 200 刻。
    peaks = {}
    for i in range(100):
        g.wait(2)
        for hook, value in trace(g, stop=i == 99).items():
            peaks[hook] = max(peaks.get(hook, 0), value)
    dump("凝胶峰值纳秒", peaks)
    g.say(str(peaks))
    assert "random_tick" in peaks
    g.command("gamerule minecraft:random_tick_speed 0")
    cells = g.scan(7, 180, 4, 9, 180, 6)
    g.say(str(cells))
    assert len(cells) == 9 and all(
        v.startswith("buildcraftfactory:water_gel[stage=gel") and "gelling" not in v for v in cells.values()
    )
    g.shot("凝胶终态.png")
    g.put((7, 180, 6), "buildcraftfactory:water_gel[stage=gelling_0]")
    g.put((7, 180, 5), "minecraft:water")
    g.command("gamerule minecraft:random_tick_speed 512")
    g.wait(90)
    assert "gelling_0" in g.block_at((7, 180, 6))
    g.command("gamerule minecraft:random_tick_speed 0")
    # 凝固阻塞已测完。移除测试水源，防止第二格挖开后水流冲走掉落物。
    g.put((7, 180, 5), "minecraft:air")
    g.hold("minecraft:diamond_pickaxe")
    g.look(180, 60)
    g.wait(4)
    assert g.raw("state")["looking_at"]["block"]["pos"] == [8, 180, 6]
    # 用玩家的真实挖掘结果分开核对掉落与拾取。掉落物有随机初速度，可能留在坑里。
    mined = g.raw("break", 8, 180, 6)
    assert mined["drops"].get("buildcraftfactory:gel") == 1, mined
    assert g.block_at((8, 180, 6)) == "minecraft:air", mined
    g.look(135, 50)
    g.wait(4)
    assert g.raw("state")["looking_at"]["block"]["pos"] == [7, 180, 6]
    unready = g.raw("break", 7, 180, 6)
    assert not unready["drops"].get("buildcraftfactory:gel"), unready
    assert "water_gel" not in g.block_at((7, 180, 6))
    g.look(180, 60)
    # 玩家从池沿落到坑底才能拾取。按落地位置同步，不用固定延时推断碰撞。
    position = g.raw("move forward 0.40")["position"]
    while position[1] > 180.01:
        assert 6 < position[2] < 6.7 and position[1] < 181, position
        g.wait(1)
        new = g.status()["player"]["position"]
        assert new[1] < position[1], (position, new)
        position = new
    assert 179.99 <= position[1] <= 180.01, position
    assert g.raw("inventory")["counts"].get("buildcraftfactory:gel") == 1


def fire(g):
    arena(g, "Fire")
    result = {}
    for name in ("oil", "fuel_light"):
        fluid = "buildcraftenergy:" + name
        # 16×16 同时点火。只计源方块，回流的非源不会计为幸存。
        g.raw("fill", 9, 180, 9, 26, 180, 26, "minecraft:stone")
        g.raw("fill", 10, 180, 10, 25, 180, 25, fluid)
        g.raw("fill", 10, 181, 10, 25, 181, 25, "minecraft:fire")
        samples = []
        for t in (0, 40, 80, 120, 160, 240, 360):
            if samples:
                g.wait(t - samples[-1][0])
            cells = g.scan(10, 180, 10, 25, 181, 25)
            samples.append(
                [
                    t,
                    sum(v == fluid + "[level=0]" for v in cells.values()),
                    sum(v.startswith("minecraft:fire") for v in cells.values()),
                ]
            )
            g.say(f"{name} {samples[-1]}")
            if t == 40:
                picture(g, name + "燃烧", 18, 18, 180)
        # 第一次火刻在 30–39 刻，第二次最早在 60 刻。每轮点火前清场。
        lost = [256 - samples[1][1]]
        for _ in range(3):
            g.raw("fill", 10, 180, 10, 25, 181, 25, "minecraft:air")
            g.raw("fill", 10, 180, 10, 25, 180, 25, fluid)
            g.raw("fill", 10, 181, 10, 25, 181, 25, "minecraft:fire")
            g.wait(40)
            cells = g.scan(10, 180, 10, 25, 180, 25)
            lost.append(256 - sum(v == fluid + "[level=0]" for v in cells.values()))
        target = (10 if name == "oil" else 60) / 250
        g.say(f"{name} 首刻烧掉 {lost} 比例 {sum(lost) / 1024} 目标 {target}")
        result[name] = {"过程": samples, "首刻烧掉": lost, "目标": target}
        dump("燃烧", result)
        assert abs(sum(lost) - 1024 * target) <= 4 * (1024 * target * (1 - target)) ** 0.5, lost
        assert samples[0][1:] == [256, 256] and samples[-1][1] < 256
        g.raw("fill", 10, 180, 10, 25, 181, 25, "minecraft:air")
        g.raw("fill", 10, 180, 10, 25, 180, 25, fluid)
        g.raw("fill", 10, 181, 10, 10, 181, 25, "minecraft:fire")
        spread = False
        for _ in range(10):
            g.wait(40)
            cells = g.scan(11, 181, 10, 25, 181, 25)
            if any(v.startswith("minecraft:fire") for v in cells.values()):
                spread = True
                break
        assert spread, name
        g.raw("fill", 10, 180, 10, 25, 180, 25, "minecraft:air")
        g.wait(80)
        assert not any(v.startswith("minecraft:fire") for v in g.scan(10, 181, 10, 25, 181, 25).values())


def fluids(g):
    arena(g, "Liquid")
    g.command("gamemode survival")
    for name in ("oil", "fuel_light"):
        fluid = "buildcraftenergy:" + name
        g.hold(fluid + "_bucket")
        g.raw("interact", 8, 179, 6, "up")
        g.wait(6)
        assert g.block_at((8, 180, 6)) == fluid + "[level=0]" and g.held() == "minecraft:bucket"
        assert g.block_at((9, 180, 6)) == "minecraft:air"
        g.wait(30)
        assert fluid in g.block_at((9, 180, 6))
        g.look(180, 22.5)
        g.wait(3)
        g.raw("use-item")
        g.wait(6)
        assert g.held() == fluid + "_bucket" and g.block_at((8, 180, 6)) != fluid + "[level=0]"
        g.raw("fill", 1, 180, 1, 16, 180, 16, "minecraft:air")


def spout(g):
    g.world("Wp18Spout")
    g.visit(7, 1)
    g.raw("fill", 0, 179, 0, 14, 179, 2, "minecraft:stone")
    for z in (0, 2):
        g.raw("fill", 0, 180, z, 14, 180, z, "minecraft:stone")
    g.raw("fill", 1, 180, 1, 13, 184, 1, "minecraft:air")
    g.raw("setblock", 3, 180, 1, SPOUT_SOURCE)
    g.wait(360)
    channel = [g.block_at((x, 180, 1)) for x in range(3, 12)]
    assert channel[0] == SPOUT_SOURCE, channel
    assert all(v.startswith(SPOUT) for v in channel[1:6]), channel
    assert channel[6:] == ["minecraft:air"] * 3, channel
    g.say("喷柱油水平方向流到第五格，第六格保持空气")


PARTS = {
    "persist": persist,
    "fire": fire,
    "spout": spout,
    "fluids": fluids,
    "gel": gel,
    "spring": springs,
    "idle": idle,
    "chain": chain,
    "survey": survey,
    "order": order,
    "lake": lake,
    "perf": performance,
}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp18")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "client.log").write_text("")
    with (OUT / ("run-" + args.only + ".log")).open("w") as log:
        game = Game(args.task, log)
        try:
            game.start()
            failures = []
            for name in args.only.split(","):
                game.say(name)
                try:
                    # 在命令回调内停止 trace 后，宿主仍持有全局 profiler。隔离各测量进程。
                    if name in ("gel", "spring", "idle"):
                        game.quit()
                        game.start()
                    PARTS[name](game)
                    game.say(f"{name} 通过")
                except (Exception, SystemExit):
                    import traceback

                    traceback.print_exc()
                    game.shot(name + "失败.png")
                    failures.append(name)
            assert not failures, failures
        except BaseException:
            if game.running():
                try:
                    game.shot("失败.png")
                except Exception:
                    pass
            raise
        finally:
            try:
                game.quit()
            finally:
                game.stop()
                assert "stopped its group" not in (OUT / "client.log").read_text(errors="replace")


if __name__ == "__main__":
    main()
