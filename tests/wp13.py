#!/usr/bin/env python3
"""WP13 管道插件。只在 bc103 的隔离槽位运行。"""
import argparse
import ast
import json
import traceback
from pathlib import Path
import wp08 as pipes
from wp08 import TOP, face_point
import wp12

E = pipes.EVIDENCE = wp12.E = Path(__file__).resolve().parents[1] / "evidence/wp13"
P = (1, TOP, 4)
WOOD = pipes.PIPE + "[kind=wood_item]"
PULSAR = "buildcraftsilicon:plug/pulsar"
GATE = "buildcraftsilicon:gate"


def count(g, pos, item):
    return sum(s["count"] for s in g.raw("container", *pos)["slots"] if s and s["item"] == item)


def pulse(g, c):
    g.new_world("wp13-pulse")
    source, sink = (0, TOP, 4), (3, TOP, 4)
    signal = (1, TOP, 3)
    item = "minecraft:cobblestone"
    for pos, block in [(source, "minecraft:chest"), (sink, "minecraft:chest"),
                       (P, WOOD), ((2, TOP, 4), pipes.STONE_PIPE)]:
        g.raw("setblock", *pos, block)
    g.raw("container", *source, item, 6)
    g.stand(1.5, TOP, 6.5)
    g.raw("give", PULSAR, 2)
    g.mode("survival")
    g.raw("select", PULSAR)
    g.look_at(face_point(P, "south"))
    g.click()
    parts = g.parts(P)
    c.that("木管南面真实装入一个脉冲器", parts["plugs"] == {"south": "buildcraftsilicon:pulsar"}
           and g.inventory().get(PULSAR) == 1, parts)
    g.bc("plug", *P, "up", GATE)
    g.bc("gate", *P, "up", "0/buildcraft:redstone.input.active=buildcraft:pulsar.constant@south")
    g.wait(25)
    g.look_at(face_point(P, "south", .375))
    g.wait(2)
    aim = g.bc("aim", *P)
    c.that("门无信号时停机", "lit=0" in g.bc("gate", *P, "up")
           and count(g, source, item) == 6 and "Plug(3)" in aim, aim)
    c.that("插件重连后仍朝西侧箱子", "dir=4 " in g.bc("pipe", *P))
    g.bc("pulse_trace", *P)
    g.raw("setblock", *signal, "minecraft:redstone_block")
    g.wait(44)
    gate = g.bc("gate", *P, "up")
    left = count(g, source, item)
    c.that("门持续动作使木管实际抽取两件", "lit=1" in gate and left == 4, (gate, left))
    g.raw("setblock", *signal, "minecraft:air")
    g.bc("stats")
    g.bc("pipe", *P)
    g.command(f"data get block {P[0]} {P[1]} {P[2]}")
    g.shot("pulse.png")
    g.wait(24)
    rows = ast.literal_eval(g.bc("pulse_trace", *P))
    start = next(i for i, row in enumerate(rows) if row[2])
    end = next(i for i in range(start, len(rows)) if rows[i][2] == 8)
    c.that("逐刻相位、连续动作刷新与撤信号后的十刻倒计时",
           end-start >= 40 and len(rows) > end+10 and
           all(t == rows[0][0]+i and singles == 0 and
               stage == ((i-start+1) % 20 if start <= i <= end+8 else 0) and
               ticks == (0 if i < start else min(9, max(0, 8+end-i)))
               for i, (t, stage, ticks, singles) in enumerate(rows)), {"逐刻": rows})
    g.wait(76)
    actual = [count(g, p, item) for p in (source, sink)]
    c.that("撤销门信号后停止抽取且货物到达", actual == [4, 2]
           and "lit=0" in g.bc("gate", *P, "up"), actual)


def sensors(g, c):
    g.new_world("wp13-sensors")
    g.raw("setblock", *P, WOOD)
    g.raw("setblock", 0, TOP, 4, "minecraft:chest")
    g.raw("container", 0, TOP, 4, "minecraft:stone", 5)
    g.wait(5)
    for face, kind in [("up", "daylight_sensor"), ("north", "timer"), ("south", "pulsar"), ("down", "gate")]:
        g.bc("plug", *P, face, "buildcraftsilicon:" + kind)
    g.bc("gate", *P, "down", "0/buildcraft:light_bright@up=buildcraft:redstone.output")
    g.wait(5)
    c.that("正午光感读取上方天空光", g.parts(P)["signal"] == [15]*6)
    g.raw("setblock", 1, TOP+1, 4, "minecraft:stone")
    g.wait(5)
    c.that("遮光后关闭输出", g.parts(P)["signal"] == [0]*6)
    g.bc("gate", *P, "down", "0/buildcraft:light_dark@up=buildcraft:redstone.output")
    g.wait(4)
    c.that("遮光后暗触发器成立", g.parts(P)["signal"] == [15]*6)
    g.raw("setblock", 1, TOP+1, 4, "minecraft:glowstone")
    g.wait(5)
    c.that("方块光使暗触发器失效", g.parts(P)["signal"] == [0]*6)
    g.bc("gate", *P, "down", "0/buildcraft:timer_short=buildcraft:pulsar.single@south")
    g.bc("pulse_trace", *P)
    g.wait(121)
    rows = ast.literal_eval(g.bc("pulse_trace", *P))
    g.wait(20)
    remaining = count(g, (0, TOP, 4), "minecraft:stone")
    c.that("计时器经门单发抽取，每百刻一次", len(rows) >= 121 and
           all((single == 1) == (t % 100 < 19) for t, _, _, single in rows[20:]) and
           remaining == 5 - ((rows[-1][0]+2)//100 - (rows[0][0]-2)//100), (remaining, rows))



def stripes(g,c):
    g.new_world("wp13-stripes")
    q=(2,TOP,4)
    chest=(0,TOP,4)
    g.raw("setblock", *chest, "minecraft:chest")
    g.raw("setblock", *P, pipes.PIPE+"[kind=stripes_item]")
    g.wait(4)
    c.that("条纹管自动朝东", "dir=5 " in g.bc("pipe", *P))
    def feed(item):
        g.bc("inject", *P, "west", 1, item, 500)
        g.wait(4)
        return g.block(*q)
    def target(block):
        g.raw("setblock", *q, "minecraft:"+block)
    b=feed("minecraft:cobblestone")
    c.that("管内方块物品在工作面放置", b=="minecraft:cobblestone",b)
    g.shot("stripes.png")
    target("stone")
    paid=g.bc("pipe","power",*P,80000000)
    g.wait(10)
    c.that("石头消耗80 MJ后破除",paid=="power 80000000 left 0" and g.block(*q)=="minecraft:air",paid)
    g.wait(28)
    c.that("钻石镐掉落物返回箱子",count(g,chest,"minecraft:cobblestone")==1)
    target("air")
    b=feed("minecraft:water_bucket")
    c.that("水桶放水",b.startswith("minecraft:water"),b)
    b=feed("minecraft:bucket")
    c.that("桶取源水",b=="minecraft:air",b)
    g.wait(30)
    c.that("返回空桶和装水的桶",all(count(g,chest,"minecraft:"+i)==1 for i in ("bucket","water_bucket")))
    target("dirt")
    b=feed("minecraft:iron_hoe")
    c.that("锄土",b.startswith("minecraft:farmland"),b)
    target("air")
    g.raw("setblock",2,TOP-1,4,"minecraft:farmland")
    b=feed("minecraft:wheat_seeds")
    c.that("播种",b.startswith("minecraft:wheat["),b)
    target("oak_leaves")
    b=feed("minecraft:shears")
    c.that("剪叶",b=="minecraft:air",b)
    g.wait(34)
    c.that("剪刀锄头和树叶回箱",all(count(g,chest,"minecraft:"+i)==1 for i in ("shears","iron_hoe","oak_leaves")))
    target("air")
    g.bc("plug", *P, "north", "buildcraftsilicon:timer")
    b=feed("buildcrafttransport:stone_item")
    c.that("延伸一格，插件随头移动", "kind=stripes_item" in b and "kind=stone_item" in g.block(*P)
           and not g.parts(P)["plugs"] and g.parts(q)["plugs"]=={"north":"buildcraftsilicon:timer"},b)
    g.shot("extension.png")


PARTS = {"pulse": pulse, "sensors": sensors, "stripes": stripes}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp13")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    E.mkdir(parents=True, exist_ok=True)
    name = args.only
    log = E / "client.log"
    log.unlink(missing_ok=True)
    with (E / f"run-{name}.log").open("w") as stream:
        g = wp12.Game(args.task, stream)
        c = pipes.Checks(g)
        try:
            g.start()
            for part in name.split(","):
                try:
                    PARTS[part](g, c)
                except (Exception, SystemExit):
                    c.that(part + " 执行", False, {"异常": traceback.format_exc()})
                    if "stopped its group" in log.read_text(errors="replace"):
                        break
                    g.shot(part + "-error.png")
        finally:
            g.stop()
            (E / "client.pid").unlink(missing_ok=True)
            if log.exists():
                c.that("模组未停组", "stopped its group" not in log.read_text(errors="replace"))
                log.replace(E / f"client-{name}.log")
            (E / f"summary-{name}.json").write_text(json.dumps(c.results, ensure_ascii=False, indent=2)+"\n")
        return int(bool(c.failed()))


if __name__ == "__main__":
    raise SystemExit(main())
