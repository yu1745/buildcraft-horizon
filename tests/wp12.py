#!/usr/bin/env python3
"""WP12 门的实机验收。只通过 bc103 运行。"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path
import wp08 as pipes
from wp08 import TOP, STONE_PIPE, face_point, plug_face_point, gained
from PIL import Image, ImageChops

E = pipes.EVIDENCE = Path(__file__).resolve().parents[1] / "evidence/wp12"
ITEM = "buildcraftsilicon:plug/gate"
ID = "buildcraftsilicon:gate"
P = (0, TOP, 0)
LEVER = (-1, TOP, 0)
LAMP = (1, TOP, 0)


class Game(pipes.Game):
    def start(self):
        opts = self.dir / "options.txt"
        lines = opts.read_text().splitlines() if opts.exists() else []
        opts.write_text("\n".join([s for s in lines if not s.startswith("guiScale:")] + ["guiScale:2"])+"\n")
        os.environ.update(BC_WIDTH="1280", BC_HEIGHT="720")
        super().start()

    def drag(self, x, y, a, b):
        self.raw("drag-at", x, y, a, b)
        self.wait(4)

    def toggle(self):
        self.raw("interact", *LEVER, "south")
        self.wait(8)

    def view(self, name):
        self.look_at(plug_face_point(P, "south"))
        self.wait(4)
        return self.shot(name+".png")


def compare(c, tag):
    base = pipes.ROOT.parent / "ui-baseline/bcce/gate"
    metrics = E / f"{tag}.json"
    subprocess.run([sys.executable,pipes.ROOT / "tools/ui-compare",base / f"{tag}-window.png",
                    E / f"{tag}.png", E / f"{tag}-compare.png", "--baseline-screen",base,
                    "--current-body","232","112","176","135","--metrics",metrics,
                    "--rect","0","0","176","135","--rect","61","16","54","18"],
                   check=True)
    for rect in json.loads(metrics.read_text())["rects"]:
        c.that(f"门界面 {tag} 与基线一致",rect["within_8"] >= 0.97,rect)


def basic(g, c):
    g.new_world("gate")
    g.raw("setblock", *P, STONE_PIPE)
    g.raw("setblock", *LAMP, "minecraft:redstone_lamp")
    g.raw("setblock", *LEVER, "minecraft:lever[face=floor,facing=north,powered=false]")
    g.raw("give", ITEM, 3)
    g.raw("select", ITEM)
    g.stand(0.5, TOP, 2.5)
    g.mode("survival")
    before = g.holdings()
    g.look_at(face_point(P, "south"))
    g.click()
    g.wait(4)
    state = g.parts(P)
    c.that("生存右键放门并仅消耗一件", state["plugs"] == {"south": ID}
           and before.get(ITEM,0)-g.holdings().get(ITEM,0)==1, state)
    g.command("clear @s")
    g.look_at(plug_face_point(P, "south"))
    g.click()
    g.wait(4)
    g.shot("empty.png")
    g.raw("menu")
    g.drag(201,125,302,137)
    g.drag(439,125,338,137)
    g.raw("scroll-at", 120,80,0)
    g.shot("active.png")
    g.raw("close")
    compare(c,"empty")
    compare(c,"active")
    g.wait(4)
    g.command("data get block 0 %d 0"%TOP)
    dark=g.view("dark")
    c.that("初始熄灭", "lit=false" in g.block(*LAMP) and g.parts(P)["signal"]==[0]*6)
    g.toggle()
    lit=g.view("lit")
    state=g.parts(P)
    c.that("拉杆开启门向六面输出并点亮灯", "powered=true" in g.block(*LEVER)
           and "lit=true" in g.block(*LAMP) and state["signal"]==[15]*6,state)
    g.toggle()
    c.that("复位后灯灭且无输出", "powered=false" in g.block(*LEVER)
           and "lit=false" in g.block(*LAMP) and g.parts(P)["signal"]==[0]*6)
    g.look_at(plug_face_point(P,"south"))
    before=g.holdings()
    broke=g.mine(lambda: not g.parts(P)["plugs"])
    c.that("只拆门，掉一件门",broke and "plug=false" in g.block(*P)
           and gained(before,g.holdings())=={ITEM:1},g.holdings())


PARTS={"basic":basic}

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--task",default="wp12")
    parser.add_argument("--only",default=",".join(PARTS))
    args=parser.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    log=E/"client.log"
    log.unlink(missing_ok=True)
    g=Game(args.task,open(E/("run-"+args.only+".log"),"w"))
    c=pipes.Checks(g)
    try:
        g.start()
        for part in args.only.split(","):
            PARTS[part](g,c)
    finally:
        g.stop()
        (E/"client.pid").unlink(missing_ok=True)
        if log.exists():
            c.that("模组未停组","stopped its group" not in log.read_text(errors="replace"))
        (E/"summary.json").write_text(json.dumps(c.results,ensure_ascii=False,indent=2)+"\n")
    return int(bool(c.failed()))

if __name__=="__main__":
    raise SystemExit(main())
