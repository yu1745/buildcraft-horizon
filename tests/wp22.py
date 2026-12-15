#!/usr/bin/env python3
"""WP22 采石场实机验收。只通过 bc103 执行。"""

import argparse, json, re, statistics, traceback
from wp19 import area_of, PROBE
import wp21 as base

E = base.EVIDENCE = base.ROOT / "evidence/wp22"
Y = base.TOP
Q = "buildcraftbuilders:quarry"
F = "buildcraftbuilders:frame"
AT = (0, Y, -1)
BOX = (-1, Y, -1)
ENGINE = (1, Y, -1)


class Game(base.Game):
    def raw(self, *words, timeout=90):
        if words[0] != "quit" and self.stopped_groups():
            raise RuntimeError("模组停组")
        return super().raw(*words, timeout=timeout)


def world(g, tag):
    name = g.new_world("wp22-" + tag)
    g.command("time set noon")
    g.command("gamerule minecraft:advance_time false")
    return name


def mark(g, c, width=8, depth=8):
    a, b, d = (0, Y, 0), (width - 1, Y, 0), (width - 1, Y, depth - 1)
    for p in (a, b, d):
        g.set(*p, base.VOLUME)
    g.empty_hand()
    for p in (a, d):
        g.stand(p[0] + 0.5, Y, p[2] + 2.5)
        g.look_at([x + 0.5 for x in p])
        g.wait(2)
        hit = (g.status().get("looking_at") or {}).get("block") or {}
        c.that(f"标记准星 {p}", hit.get("pos") == list(p), hit)
        g.click()
        g.wait(5)
    line = g.bc("marker", *b)
    area = area_of(line)
    c.that(
        "体积标记连接",
        area is not None
        and area[:2] == (list(a), list(d))
        and sorted(area[2]) == sorted(map(list, (a, b, d))),
        line,
    )


def machine(g, c, enchant=None):
    g.stand(0.5, Y, -3.5)
    if enchant:
        g.command(
            "give @p " + Q + "[minecraft:enchantments=" + json.dumps(enchant, separators=(",", ":")) + "]"
        )
        g.wait(3)
        g.raw("select", Q)
        g.wait(2)
    else:
        g.give(Q)
    hit = g.aim((0, Y - 1, -1), "up")
    c.that("看准机器地基", hit.get("pos") == [0, Y - 1, -1], hit)
    g.click()
    g.wait(5)
    block = g.block(*AT)
    c.that("放置采石场朝北", block.startswith(Q) and "facing=north" in block, block)
    g.empty_hand()


def power(g, index=8):
    g.set(*ENGINE, "buildcraftcore:engine[type=creative,facing=west]")
    g.command(f"data merge block 1 {Y} -1 {{CurrentOutputIndex:{index}}}")
    g.set(1, Y, -2, "minecraft:redstone_block")


def data(g):
    return " ".join(g.command(f"data get block 0 {Y} -1"))


def probe(g, c):
    world(g, "probe")
    mark(g, c)
    g.set(3, Y - 1, 4, "minecraft:diamond_ore")
    machine(g, c)
    n = state(g)
    c.that(
        "采石场接管 8×8，标记已收回",
        n.get("lo") == [0, Y, 0] and n.get("hi") == [7, Y + 4, 7] and g.block(0, Y, 0) == "minecraft:air",
        n,
    )
    g.set(*BOX, "minecraft:chest")
    power(g, 5)
    first = wait_state(g, lambda v: v.get("mined", 0) > 0)
    view(g, "drill-first", (-3, Y + 6, -4))
    for _ in range(50):
        g.wait(10)
        slots = g.slots(BOX)
        if any(v and v["item"] == "minecraft:diamond" for v in slots):
            break
    g.shot("probe.png")
    second = state(g)
    c.that(
        "两次取景时钻头位置不同",
        first["drill"] != second["drill"] and second["mined"] > first["mined"],
        (first, second),
    )
    view(g, "drill-later", (9, Y + 5, 9))
    n = data(g)
    c.that("完成远角框架", g.block(7, Y + 4, 7).startswith(F), n)
    c.that("钻头挖掉第一层钻石矿", air(g, (3, Y - 1, 4)), n)
    c.that("相邻箱子收到钻石", counts(g).get("minecraft:diamond") == 1, slots)


def state(g, pos=AT, dimension=None):
    text = (
        " ".join(g.command(f"execute in {dimension} run bc quarry " + " ".join(map(str, pos))))
        if dimension
        else g.bc("quarry", *pos)
    )
    return {k: json.loads(v) for k, v in re.findall(r"(\w+)=(\[[^]]*\]|-?\d+)", text)}


def counts(g, pos=BOX):
    out = {}
    for slot in g.slots(pos):
        if slot:
            out[slot["item"]] = out.get(slot["item"], 0) + slot["count"]
    return out


def air(g, p):
    return g.block(*p).split("[")[0] in ("minecraft:air", "buildcraftbuilders:quarry_drill_collision")


def wait_state(g, pred, limit=400):
    for _ in range(limit):
        v = state(g)
        if pred(v):
            return v
        g.wait(3)
    raise AssertionError(f"机器状态未达到预期 {v}")


def view(g, tag, eye=(-7, Y + 8, -10), target=(3, Y + 1, 3)):
    base.camera_pose(g, eye, target)
    g.wait(4)
    g.shot(tag + ".png")
    g.raw("camera", "off")


def bounds(g, c):
    world(g, "bounds")
    machine(g, c)
    v = state(g)
    c.that(
        "无标记时背后 11×11，矿区下限取世界底",
        v.get("lo") == [-5, Y, 0] and v.get("hi") == [5, Y + 4, 10] and v.get("floor") == -64,
        v,
    )
    view(g, "default")
    g.set(*AT, "minecraft:air")
    mark(g, c, 2, 6)
    machine(g, c)
    v = state(g)
    g.stand(0.5, Y, 2.5)
    g.look_at([0.5, Y + 0.5, 0.5])
    g.wait(2)
    hit = (g.status().get("looking_at") or {}).get("block") or {}
    c.that(
        "非法窄区域未被接管，标记还在且使用默认框",
        hit.get("pos") == [0, Y, 0]
        and g.block(0, Y, 0).startswith(base.VOLUME)
        and v.get("lo") == [-5, Y, 0]
        and v.get("hi") == [5, Y + 4, 10],
        (hit, v),
    )


def order_for(w, d):
    # 按 Java Random 的 48 位线性同余生成器独立计算，逐步走 BoxIterator。
    x, y, z = AT
    seed = (((x & 0x3FFFFFF) << 38) | ((z & 0x3FFFFFF) << 12) | (y & 4095)) ^ 0x5DEECE66D

    def coin():
        nonlocal seed
        seed = (seed * 25214903917 + 11) & ((1 << 48) - 1)
        return bool(seed >> 47)

    a, b = (0, 2) if coin() else (2, 0)
    steps = {a: 1 if coin() else -1, b: 1 if coin() else -1}
    high = [w - 2, 0, d - 2]
    p = [1, Y - 1, 1]
    # 框内自顶到底跳过四层空气，折返方向恢复初值。
    for i in [a, b]:
        if steps[i] < 0:
            p[i] = high[i]
    for _ in range(2):
        for row in range(high[b]):
            for col in range(high[a]):
                yield tuple(p)
                if col + 1 < high[a]:
                    p[a] += steps[a]
            steps[a] *= -1
            if row + 1 < high[b]:
                p[b] += steps[b]
        steps[b] *= -1
        p[1] -= 1


def order(g, c):
    world(g, "order")
    mark(g, c, 7, 5)
    g.command(f"fill 1 {Y-3} 1 5 {Y-1} 3 minecraft:bedrock")
    # 每格的产物、硬度彼此独立于机器报告。
    cells = {
        (1, Y - 1, 2): ("stone", "cobblestone", 80),
        (4, Y - 1, 1): ("diamond_ore", "diamond", 128),
        (5, Y - 1, 3): ("dirt", "dirt", 48),
        (2, Y - 1, 3): ("gold_block", "gold_block", 128),
        (4, Y - 2, 1): ("iron_block", "iron_block", 192),
        (1, Y - 2, 2): ("cobblestone", "cobblestone", 96),
    }
    for p, (block, _, _) in cells.items():
        g.set(*p, "minecraft:" + block)
    machine(g, c)
    g.set(*BOX, "minecraft:chest")
    power(g, 3)
    order = [p for p in order_for(7, 5) if p in cells]
    expected = {}
    for i, p in enumerate(order):
        _, item, mj = cells[p]
        v = wait_state(g, lambda a: a.get("phase") == 2 and a["kind"] == 1)
        c.that(f"第 {i+1} 格坐标和能耗", v["dest"] == list(p) and v["target"] == mj * 1000000, v)
        before = v["spent"]
        v = wait_state(g, lambda a: a.get("mined", 0) > i)
        c.that(f"第 {i+1} 格实扣", v["spent"] - before == mj * 1000000, (before, v))
        expected["minecraft:" + item] = expected.get("minecraft:" + item, 0) + 1
        actual = counts(g)
        c.that(
            f"第 {i+1} 格原方块和箱内产物",
            air(g, p) and actual == expected and v["mined"] == i + 1,
            (actual, v),
        )
    end = wait_state(g, lambda v: v.get("phase") == 3)
    # 07 的运行表是实时值，存盘副本在停机或 WRITE_EVERY 刻时写回。
    live = g.bc("engine", *ENGINE)
    c.that("运行中的引擎输出等于机器收下", f"pushed={end['received']} " in live and end["received"] > 0, live)
    g.set(1, Y, -2, "minecraft:air")
    view(g, "complete")
    paid = base.engine_pushed(g, ENGINE)
    c.that(
        "引擎输出等于机器收下，电池与实扣守恒",
        paid == end["received"] == end["battery"] + end["spent"]
        and end["reserved"] == 0
        and end["refund"] == 0,
        (paid, end),
    )
    c.that("完工释放区块", "chunks=[]" in g.bc("chunk", "list"))
    # 在已经处理过的列重新放置障碍，并在预扣时由外部移除。
    backfill = (4, Y - 1, 1)
    g.set(*backfill, "minecraft:obsidian")
    partial = wait_state(g, lambda v: v.get("kind") == 1 and v["reserved"] > 0)
    c.that(
        "已挖列重新开工并申请区块",
        partial["dest"] == list(backfill)
        and partial["target"] == 1632000000
        and "owners=1" in g.bc("chunk", "list"),
        partial,
    )
    g.set(*backfill, "minecraft:air")
    cancelled = wait_state(g, lambda v: v.get("phase") == 3)
    c.that(
        "外部移除目标退回预扣，没有额外掉落",
        cancelled["spent"] == partial["spent"]
        and cancelled["received"] == cancelled["spent"] + cancelled["battery"]
        and cancelled["reserved"] == cancelled["refund"] == 0
        and cancelled["mined"] == 6
        and counts(g) == expected,
        cancelled,
    )
    g.set(*backfill, "minecraft:diamond_ore")
    g.set(1, Y, -2, "minecraft:redstone_block")
    again = wait_state(g, lambda v: v.get("phase") == 3 and v["mined"] == 7)
    expected["minecraft:diamond"] += 1
    c.that(
        "回扫只补挖新矿石",
        air(g, backfill) and counts(g) == expected and "chunks=[]" in g.bc("chunk", "list"),
        again,
    )


def hold(g, c):
    name = world(g, "hold")
    mark(g, c, 19, 6)
    machine(g, c)
    g.set(*BOX, "minecraft:chest")
    power(g, 5)
    wait_state(g, lambda v: v.get("mined", 0) >= 1)
    g.set(1, Y, -2, "minecraft:air")
    wait_state(g, lambda v: v.get("battery") == 0 and v["kind"] != 0)
    hit = g.aim(AT, "north")
    c.that("断电检查准星", hit.get("pos") == list(AT), hit)
    frozen = state(g)
    g.wait(12)
    c.that("断电后预扣和游标不变", frozen == state(g) and frozen["mined"] > 0, frozen)
    query = " ".join(g.command("forceload query"))
    c.that(
        "两块矿区均强制且有所有者",
        "0, 0" in query and "1, 0" in query and "owners=1" in g.bc("chunk", "list"),
        query,
    )
    # 强制区块会连带驻留相邻主机区块。先确认申请，再由管理员撤销模拟失载。
    g.command("forceload remove 0 0 18 0")
    g.raw("tp", 4000, Y + 30, 4000)
    gone = base.wait_for(g, lambda: base.chunk_unloaded(g, AT), limit=60, step=5)
    c.that("框外主机区块真实卸载", gone and g.bc("quarry", *AT) == "unloaded")
    g.stand(0.5, Y, -3.5)
    base.wait_for(g, lambda: not base.chunk_unloaded(g, AT), limit=60)
    c.that("回到相同观察位置", g.aim(AT, "north").get("pos") == list(AT))
    c.that("回到矿区游标任务与能量一致", state(g) == frozen and g.block(18, Y + 4, 5).startswith(F), state(g))
    g.bc("chunk", "orphan", 7, 7)
    g.wait(5)
    c.that("孤儿强制已经建立", "7, 7" in " ".join(g.command("forceload query")))
    g.quit()
    g.stop()
    g.start()
    g.open_world(name)
    g.stand(0.5, Y, -3.5)
    g.wait(50)
    query = " ".join(g.command("forceload query"))
    c.that(
        "新进程读回相同进度，孤儿强制已回收",
        state(g) == frozen and "7, 7" not in query and "1, 0" in query,
        (state(g), query),
    )
    g.set(1, Y, -2, "minecraft:redstone_block")
    v = wait_state(g, lambda a: a.get("mined", 0) > frozen["mined"])
    c.that("续挖原目标", air(g, frozen["dest"]) and v["cursor"] >= frozen["cursor"], v)
    g.set(18, Y + 4, 2, "minecraft:air")
    rebuilt = base.wait_for(g, lambda: g.block(18, Y + 4, 2).startswith(F), limit=100)
    c.that("缺失框架自动补建", rebuilt)
    g.set(*AT, "minecraft:air")
    g.wait(20)
    c.that(
        "移除后完整清理框架与强制",
        g.block(18, Y + 4, 2) == "minecraft:air"
        and g.block(0, Y, 0) == "minecraft:air"
        and "chunks=[]" in g.bc("chunk", "list"),
    )


def drops(g, c):
    for silk in (True, False):
        world(g, "silk" if silk else "fortune")
        mark(g, c, 8, 7)
        g.command(f"fill 1 {Y-2} 1 6 {Y-2} 5 minecraft:bedrock")
        g.command(f"fill 1 {Y-1} 1 6 {Y-1} 5 minecraft:diamond_ore")
        g.set(3, Y - 1, 4, "minecraft:bedrock")
        g.set(3, Y - 2, 4, "minecraft:gold_block")
        # 基岩围住岩浆，避免水在采掘中将它转化为黑曜石。四块矿石下移一层。
        for x, z in [(4, 2), (6, 2), (5, 1), (5, 3)]:
            g.set(x, Y - 1, z, "minecraft:bedrock")
        for x, z in [(1, 3), (3, 2), (4, 5), (6, 4)]:
            g.set(x, Y - 2, z, "minecraft:diamond_ore")
            g.set(x, Y - 3, z, "minecraft:bedrock")
        g.set(5, Y - 1, 2, "minecraft:lava")
        g.set(5, Y - 2, 2, "minecraft:iron_block")
        g.set(2, Y - 1, 1, "minecraft:water")
        g.set(2, Y - 2, 1, "minecraft:diamond_ore")
        g.set(2, Y - 3, 1, "minecraft:bedrock")
        enchant = {
            "minecraft:efficiency": 5,
            ("minecraft:silk_touch" if silk else "minecraft:fortune"): 1 if silk else 3,
        }
        machine(g, c, enchant)
        g.set(-2, Y, -1, "minecraft:chest")
        g.set(*BOX, "buildcrafttransport:pipe_holder[kind=stone_item]")
        power(g, 6)
        start = wait_state(g, lambda v: v.get("phase") == 2 and v["kind"] == 1)
        c.that(
            "效率 V 将钻石矿能耗降至 32 MJ", start["efficiency"] == 5 and start["target"] == 32000000, start
        )
        end = wait_state(g, lambda v: v.get("phase") == 3)
        c.that(
            "基岩与岩浆挡住下方，水下矿石可采",
            g.block(3, Y - 2, 4) == "minecraft:gold_block"
            and g.block(5, Y - 2, 2) == "minecraft:iron_block"
            and g.block(5, Y - 1, 2).startswith("minecraft:lava")
            and g.block(2, Y - 1, 1) == "buildcraftbuilders:quarry_drill_collision[mask=4,waterlogged=true]"
            and g.block(2, Y - 2, 1) == "buildcraftbuilders:quarry_drill_collision[mask=4,waterlogged=false]"
            and end["mined"] == 28,
            end,
        )
        g.wait(30)
        got = counts(g, (-2, Y, -1))
        if silk:
            c.that("精准采集矿石经石管全数入箱", got == {"minecraft:diamond_ore": 28}, got)
        else:
            c.that(
                "时运 III 经石管输出额外钻石",
                set(got) == {"minecraft:diamond"} and 28 < got["minecraft:diamond"] <= 112,
                got,
            )


def dimensions(g, c):
    world(g, "dimensions")
    machine(g, c)
    original = state(g)
    g.command("execute in minecraft:the_nether run tp @p 0.5 100 -1.5")
    base.wait_for(g, lambda: g.status().get("dimension") == "minecraft:the_nether")
    ready = base.wait_for(
        g,
        lambda: not any(
            "not loaded" in line
            for line in g.command(f"execute in minecraft:the_nether run data get block 0 {Y} -1")
        ),
    )
    c.that("下界区块已加载", ready)
    g.command(f"execute in minecraft:the_nether run setblock 0 {Y} -1 {Q}[facing=east]")
    g.wait(10)
    other = state(g, dimension="minecraft:the_nether")
    c.that("下界同坐标使用独立边界", other.get("lo") == [-11, Y, -6] and other.get("floor") == 0, other)
    g.command(f"execute in minecraft:overworld run tp @p 0.5 {Y} -3.5")
    base.wait_for(g, lambda: g.status().get("dimension") == "minecraft:overworld")
    c.that(
        "主世界未被同坐标覆盖",
        state(g) == original and original.get("lo") == [-5, Y, 0],
        (original, state(g)),
    )


def window(g, name):
    start = g.bc("perf", 80)
    if start != "profiling 80 ticks":
        raise AssertionError(start)
    g.wait(84)
    report = g.bc("perf")
    (E / (name + ".txt")).write_text(report + "\n")
    cost = base.server_tick_cost(report)
    if cost["running"] or cost["ticks"] != 80 or not cost["hooks"]:
        raise AssertionError(cost)
    return cost["ms_per_tick"]


def perf(g, c):
    world(g, "perf")
    g.raw("options-set", "inactivityFpsLimit", "minimized")
    g.raw("options-set", "maxFps", "60")
    g.command("gamerule minecraft:random_tick_speed 0")
    g.command("gamerule minecraft:mob_drops false")
    g.command("gamerule minecraft:advance_weather false")
    g.command("weather clear")
    g.raw("options-set", "renderDistance", 8)
    # 测试世界初次生成时带有自然生物，统一在第一对空场前清场。
    g.command("kill @e[type=!minecraft:player]")
    g.command("kill @e[type=minecraft:item]")
    g.command(f"fill 0 {Y-1} 0 63 {Y-1} 66 minecraft:stone")
    g.command(f"fill 0 {Y-5} 0 63 {Y-2} 63 minecraft:stone")
    for y in [Y, Y + 5]:
        g.command(f"fill 0 {y} 0 63 {y+4} 63 minecraft:air")
    g.stand(0.5, Y, -3.5)
    eye = (-14, Y + 35, -18)
    target = (30, Y, 30)
    base.camera_pose(g, eye, target)
    g.steady()
    empty = []
    idle = []
    for i in range(3):
        c.that(f"第 {i+1} 组空场", g.block(*AT) == "minecraft:air" and "chunks=[]" in g.bc("chunk", "list"))
        empty.append(window(g, f"empty-{i+1}"))
        g.raw("camera", "off")
        mark(g, c, 64, 64)
        machine(g, c)
        if state(g)["hi"] != [63, Y + 4, 63]:
            raise AssertionError(state(g))
        c.that(f"第 {i+1} 组围成 64×64", state(g)["hi"] == [63, Y + 4, 63], state(g))
        start = wait_state(g, lambda v: v.get("kind") == 2)
        base.camera_pose(g, eye, target)
        idle.append(window(g, f"idle-{i+1}"))
        c.that(
            f"第 {i+1} 组断电未施工",
            start["battery"] == 0 and start["spent"] == 0 and start == state(g),
            start,
        )
        if i < 2:
            g.set(*AT, "minecraft:air")
            base.wait_for(g, lambda: "chunks=[]" in g.bc("chunk", "list"))
    g.set(*BOX, "minecraft:chest")
    power(g)
    g.set(0, Y, -2, "buildcraftcore:engine[type=creative,facing=south]")
    g.command(f"data merge block 0 {Y} -2 {{CurrentOutputIndex:8}}")
    g.set(-1, Y, -2, "minecraft:redstone_block")
    v = wait_state(
        g, lambda a: a.get("phase") == 2 and a["mined"] > 4 and a["battery"] >= 12000000000, limit=900
    )
    g.shot("gantry.png")
    g.steady()
    profiles = []
    full = []
    frames = []
    for i in range(3):
        start = state(g)
        full.append(window(g, f"full-{i+1}"))
        g.raw("options-set", "maxFps", "260")
        frames.append(g.bench(4)["frame_p95_ms"])
        g.raw("options-set", "maxFps", "60")
        end = state(g)
        c.that(
            f"满速窗口 {i+1} 实际挖掘",
            min(start["battery"], end["battery"]) >= 12000000000
            and end["mined"] > start["mined"]
            and end["phase"] == 2,
            (start, end),
        )
        # 两种计时共用宿主 profiler，按窗口串行启停。短窗防止采样环覆盖。
        # 每线程只有 4096 个记录。连续五段合计仍覆盖至少 30 刻。
        for j in range(5):
            before = base.profile_start(g)
            g.wait(6)
            profiles.append(base.profile_stop(g, f"profile-{i+1}-{j+1}.json", before))
    peak = max(v["peak_ms"] for profile in profiles for v in profile["hooks"].values())
    dropped = sum(profile["dropped"] for profile in profiles)
    delta = [a - b for a, b in zip(idle, empty)]
    summary = dict(empty=empty, idle=idle, delta=delta, full=full, p95=frames, peak=peak, dropped=dropped)
    (E / "perf.json").write_text(json.dumps(summary, indent=2))
    c.that("满速总量 ≤2 ms/tick", statistics.median(full) <= 2, summary)
    c.that("断电增量 ≤0.1 ms/tick", statistics.median(delta) <= 0.1, summary)
    c.that("龙门帧 p95 ≤5 ms", statistics.median(frames) <= 5, summary)
    c.that("单回调峰值 <50 ms", peak < 50 and dropped == 0, summary)
    g.raw("camera", "off")


def interact(g, c, p, point, label):
    g.look_at(point)
    g.wait(3)
    hit = (g.status().get("looking_at") or {}).get("block") or {}
    c.that(label + " 准星", hit.get("pos") == list(p), hit)
    if hit.get("pos") == list(p):
        g.click()


def marker(g, c):
    world(g, "marker")
    p = (0, Y, 2)
    g.give("buildcraftbuilders:marker_construction")
    g.stand(0.5, Y, -0.5)
    interact(g, c, (0, Y - 1, 2), (0.5, Y, 2.5), "放施工标记")
    g.empty_hand()
    name = "buildcraftbuilders:marker_construction"
    c.that("施工标记放在地面", g.block(*p).startswith(name), g.block(*p))
    key = base.simple_stone_blueprint(g, size=(3, 2, 1))
    c.that("真实建筑师台生成蓝图", bool(key), key)
    g.raw("select", base.BLUEPRINT)
    g.stand(0.5, Y, -0.5)
    interact(g, c, p, (0.5, Y + 0.3, 2.5), "插入蓝图")
    line = " ".join(g.command(f"data get block 0 {Y} 2"))
    c.that("标记有蓝图及范围", "Blueprint" in line and "Box" in line and "Rotation" in line, line)
    view(g, "construction", (4, Y + 3, -2), (0, Y, 3))
    g.empty_hand()
    g.raw("key", "shift", "down")
    g.wait(3)
    try:
        interact(g, c, p, (0.5, Y + 0.3, 2.5), "潜行弹出蓝图")
    finally:
        g.raw("key", "shift", "up")
    line = " ".join(g.command(f"data get block 0 {Y} 2"))
    c.that("标记清空蓝图", "Blueprint" not in line and "Box" in line, line)


def control(g, c):
    world(g, "control")
    mark(g, c)
    g.set(5, Y + 2, 1, "minecraft:obsidian")
    machine(g, c)
    g.give(base.MODULE)
    interact(g, c, AT, (0.5, Y + 0.5, -0.5), "安装红石模块")
    c.that("机壳切换到红石模块", "redstone_module=true" in g.block(*AT), g.block(*AT))
    power(g, 6)
    g.wait(20)
    g.look_at((0.5, Y + 0.5, -0.5))
    g.wait(3)
    hit = (g.status().get("looking_at") or {}).get("block") or {}
    v = state(g)
    c.that(
        "无信号只充电不工作",
        hit.get("pos") == list(AT) and v.get("battery", 0) > 0 and v["spent"] == v["power"] == 0,
        (hit, v),
    )
    g.set(*BOX, "minecraft:redstone_block")
    v = wait_state(g, lambda a: a.get("kind") == 1 and a["power"] > 0)
    c.that(
        "清障时钻头未下放且按黑曜石硬度计费",
        v["phase"] == 0 and v["dest"] == [5, Y + 2, 1] and v["target"] == 1632000000,
        v,
    )
    view(g, "laser")
    wait_state(g, lambda a: a.get("phase") == 2)
    view(g, "frame")
    g.set(*BOX, "minecraft:air")
    g.give(base.WRENCH)
    interact(g, c, AT, (0.5, Y + 0.5, -0.5), "拆下红石模块")
    c.that("扳手拆下红石模块", "redstone_module=false" in g.block(*AT), g.block(*AT))


def dismantle(g, c):
    world(g, "dismantle")
    mark(g, c, 7, 5)
    g.command(f"fill 1 {Y-1} 1 5 {Y-1} 3 minecraft:bedrock")
    machine(g, c, {"minecraft:efficiency": 4, "minecraft:silk_touch": 1})
    power(g)
    v = wait_state(g, lambda a: a.get("phase") == 3)
    corner = g.block(0, Y, 0)
    faces = set(re.findall(r"connected_(\w+)=true", corner))
    c.that("底角连接机器、两条底边和立柱", faces == {"north", "east", "south", "up"}, corner)
    x, _, z = v["drill"]
    cross = (x, Y + 4, z)
    state_at_cross = g.block(*cross)
    c.that(
        "交叉横梁与竖臂掩码为 7",
        state_at_cross.startswith("buildcraftbuilders:quarry_drill_collision")
        and "mask=7" in state_at_cross
        and v["collision"] > 0,
        (state_at_cross, v),
    )
    g.give("minecraft:diamond_pickaxe")
    g.mode("survival")
    hit = g.aim(AT, "north")
    c.that("生存拆机准星", hit.get("pos") == list(AT), hit)
    if hit.get("pos") != list(AT):
        return
    g.raw("mouse", "left", "down")
    try:
        gone = base.wait_for(g, lambda: g.block(*AT) == "minecraft:air", limit=30, step=2)
    finally:
        g.raw("mouse", "left", "up")
    c.that("钻石镐挖掉采石场", gone)
    g.stand(0.5, Y, -0.5)
    g.wait(15)
    inv = g.raw("inventory")
    c.that("捡回唯一机器", inv["counts"].get(Q) == 1, inv)
    g.raw("select", Q)
    g.wait(3)
    held = g.raw("inventory")["held"]
    patch = held.get("components", "")
    c.that(
        "机器保留效率和精准采集",
        held["item"] == Q
        and re.search(r'efficiency"?:\s*4', patch)
        and re.search(r'silk_touch"?:\s*1', patch) is not None,
        held,
    )
    c.that(
        "碰撞与框架清除",
        g.block(*cross) == "minecraft:air"
        and g.block(0, Y, 0) == "minecraft:air"
        and g.block(6, Y + 4, 4) == "minecraft:air",
    )


def missing(g, c):
    world(g, "missing")
    distances = g.raw("options-get", "renderDistance", "simulationDistance")["options"]
    try:
        # 临时由管理员取消强制，制造主机仍有电、远端区块真实卸载的状态。
        g.command(f"fill -78 {Y-1} -3 63 {Y-1} 6 minecraft:stone")
        g.command(f"fill -66 {Y-1} -84 -65 {Y-1} -4 minecraft:stone")
        g.command(f"fill 1 {Y-1} 1 62 {Y-1} 3 minecraft:bedrock")
        g.command(f"fill 1 {Y-2} 1 62 {Y-2} 3 minecraft:bedrock")
        ore = (61, Y - 1, 2)
        g.set(*ore, "minecraft:diamond_ore")
        mark(g, c, 64, 5)
        machine(g, c)
        g.set(*BOX, "minecraft:chest")
        wait_state(g, lambda v: v.get("kind") == 2)
        held = g.bc("chunk", "list")
        c.that("四个矿区区块各有一个所有者", held.count("owners=1") == 4 and "[3,0]" in held, held)
        probe = (5, Y, -4)
        g.set(*probe, PROBE)
        g.command("forceload remove 0 -16 63 0")
        c.that(
            "探针和矿场强制均由管理员暂时撤销",
            " ".join(g.command("forceload query"))
            == "No force loaded chunks were found in minecraft:overworld",
        )
        # 方块实体同时受视距与模拟距离限制。主机距离 5 区块，矿石距离 8。
        g.raw("options-set", "renderDistance", 2)
        g.raw("options-set", "simulationDistance", 5)
        power(g)
        g.stand(-65.5, Y, -1.5)
        gone = base.wait_for(g, lambda: base.chunk_unloaded(g, ore), limit=60)
        c.that("远端卸载，主机留在模拟距离内", gone and not base.chunk_unloaded(g, AT))
        # 即使尚未走到远端，矿区缺块也应冻结目标、预扣和游标，电池仍可充电。
        g.say("缺块初始探针 " + g.bc("chunk", *probe))
        paused = wait_state(g, lambda v: v.get("battery") == 24000000000)
        g.say("满电探针 " + g.bc("chunk", *probe))
        g.wait(20)
        g.say("停机探针 " + g.bc("chunk", *probe))
        c.that(
            "矿区缺块时满电保持原任务",
            gone
            and bool(paused["missing"])
            and paused == state(g)
            and paused["phase"] == 1
            and paused["mined"] == 0
            and base.chunk_unloaded(g, ore),
            paused,
        )
        # 已加载的区块在视距外还有驻留环。先退出该环，再恢复主机所需的方块刻视距。
        # 方块刻按切比雪夫距离传播，驻留范围还受视距圆影响。沿同一条 X 线
        # 走到模拟正方形的角，机器距玩家仍为 5，矿石与主机坐标保持不变。
        g.stand(-65.5, Y, -81.5)
        g.raw("options-set", "renderDistance", 4)
        g.say("回到方块刻视距 " + g.bc("chunk", "list"))
        ticks = lambda: int(re.search(r"ticks=(\d+)", g.bc("chunk", *probe))[1])
        initial = ticks()
        active = base.wait_for(g, lambda: ticks() > initial, limit=4)
        c.that("主机区块的探针确实在工作", active, initial)
        g.say("实际强制 " + str(g.command("forceload query")))
        independent = active and gone and base.chunk_unloaded(g, ore)
        c.that("主机工作时远端仍然卸载", independent, state(g))
        if not independent:
            g.shot("fail-missing.png")
            c.that("有电仍在未加载棱位暂停", False, "主机与远端未同时满足前置条件")
        else:
            paused = wait_state(
                g, lambda v: v.get("battery") == 24000000000 and v["phase"] == 1 and v["kind"] == 0
            )
            g.wait(20)
            c.that(
                "有电仍在未加载棱位暂停",
                ticks() > initial
                and paused["cursor"] > 3
                and paused == state(g)
                and paused["kind"] == 0
                and paused["mined"] == 0
                and base.chunk_unloaded(g, ore),
                paused,
            )
        g.stand(0.5, Y, -3.5)
        for key, option in distances.items():
            g.raw("options-set", key, option["value"])
        end = wait_state(g, lambda v: v.get("phase") == 3)
        c.that(
            "回来后远端补架，矿石只挖一次",
            end["mined"] == 1
            and g.block(63, Y + 4, 4).startswith(F)
            and air(g, ore)
            and counts(g) == {"minecraft:diamond": 1},
            end,
        )
    finally:
        for key, option in distances.items():
            g.raw("options-set", key, option["value"])


PARTS = {
    "probe": probe,
    "missing": missing,
    "dismantle": dismantle,
    "bounds": bounds,
    "order": order,
    "hold": hold,
    "drops": drops,
    "dimensions": dimensions,
    "marker": marker,
    "control": control,
    "perf": perf,
}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp22")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    E.mkdir(exist_ok=True, parents=True)
    (E / "client.log").unlink(missing_ok=True)
    with (E / "run.log").open("w") as log:
        game = Game(args.task, log)
        checks = base.Checks(game)
        try:
            game.start()
            checks.that("客户端启动", game.running())
            for part in args.only.split(","):
                game.say("开始 " + part)
                try:
                    PARTS[part](game, checks)
                except (AssertionError, base.ControlError, KeyError, ValueError, SystemExit) as err:
                    game.say(traceback.format_exc())
                    checks.that(part + " 异常", False, str(err))
                    if game.in_world():
                        game.shot("fail-" + part + ".png")
                if game.stopped_groups():
                    raise RuntimeError("模组停组")
            game.delete_worlds()
        finally:
            game.quit()
            game.stop()
            (E / "client.pid").unlink(missing_ok=True)
            checks.that("无停组", game.stopped_groups() == 0)
            (E / "summary.json").write_text(json.dumps(checks.results, ensure_ascii=False, indent=2) + "\n")
        if checks.failed():
            raise SystemExit(1)


if __name__ == "__main__":
    main()
